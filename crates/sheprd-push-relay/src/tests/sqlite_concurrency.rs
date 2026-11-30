//! Concurrency, visibility, cold-open WAL retry, and clean-shutdown tests for
//! [`crate::store::Sqlite`].

use super::*;
use crate::store::{Revoked, Sqlite, Store};
use rusqlite::{Connection, OpenFlags};
use std::{
    fs,
    sync::{
        Arc, Barrier,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

fn numbered_device(n: u64) -> DeviceId {
    let mut id = [0u8; 16];
    id[..8].copy_from_slice(&n.to_be_bytes());
    id[8..].copy_from_slice(&(!n).to_be_bytes());
    id
}

#[tokio::test]
async fn revocation_is_immediately_visible_across_all_readers_after_revoke_resolves() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("relay.sqlite");
    let store = Sqlite::open_with_readers(&path, 4).unwrap();
    assert_eq!(store.reader_count(), 4);

    let probes = store.reader_count() * 2;
    for i in 0u64..40 {
        let device = numbered_device(i + 1);
        let handle = format!("handle-{i:032x}");

        for _ in 0..probes {
            assert!(!store.is_revoked(device, &handle).await.unwrap());
        }

        if i % 2 == 0 {
            store
                .revoke(&Revoked::Device(device), NOW_S + 100)
                .await
                .unwrap();
        } else {
            store
                .revoke(&Revoked::Handle(handle.clone()), NOW_S + 100)
                .await
                .unwrap();
        }

        // Round-robin through every reader connection twice to verify none
        // observe a stale snapshot after `revoke().await` resolved.
        for _ in 0..probes {
            assert!(store.is_revoked(device, &handle).await.unwrap());
        }
    }

    assert_eq!(store.purge(NOW_S + 99).await.unwrap(), 0);
    assert_eq!(store.purge(NOW_S + 100).await.unwrap(), 40);

    for i in 0u64..40 {
        let device = numbered_device(i + 1);
        let handle = format!("handle-{i:032x}");
        for _ in 0..probes {
            assert!(!store.is_revoked(device, &handle).await.unwrap());
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn concurrent_reads_during_continuous_writes_and_purges() {
    let dir = tempfile::tempdir().unwrap();
    let store = Sqlite::open(dir.path().join("relay.sqlite")).unwrap();
    assert!((2..=8).contains(&store.reader_count()));

    // Seed permanent revocations that must stay visible throughout the run.
    for i in 0u64..32 {
        store
            .revoke(&Revoked::Device(numbered_device(i)), NOW_S + 10_000)
            .await
            .unwrap();
    }

    let published_dynamic = Arc::new(AtomicU64::new(0));
    let done = Arc::new(AtomicBool::new(false));

    let mut readers = Vec::new();
    for reader_id in 0u64..16 {
        let store = store.clone();
        let published = published_dynamic.clone();
        let done = done.clone();
        readers.push(tokio::spawn(async move {
            let mut step = reader_id * 17;
            while !done.load(Ordering::Acquire) {
                step += 1;
                // Permanent revocation must always read true.
                let perm = numbered_device(step % 32);
                assert!(
                    store
                        .is_revoked(perm, "never-revoked-handle")
                        .await
                        .unwrap()
                );

                // Never-revoked pair must always read false.
                let clean = numbered_device(1_000_000 + step);
                assert!(!store.is_revoked(clean, "also-never-revoked").await.unwrap());

                // Most recently committed dynamic revocation must already be visible.
                let latest = published.load(Ordering::Acquire);
                if latest > 0 {
                    let handle = format!("dynamic-{latest:016x}");
                    assert!(
                        store
                            .is_revoked(numbered_device(9_000_000), &handle)
                            .await
                            .unwrap()
                    );
                }
            }
        }));
    }

    let writer_dynamic = {
        let store = store.clone();
        let published = published_dynamic.clone();
        tokio::spawn(async move {
            for seq in 1u64..=120 {
                let handle = format!("dynamic-{seq:016x}");
                store
                    .revoke(&Revoked::Handle(handle), NOW_S + 10_000)
                    .await
                    .unwrap();
                published.store(seq, Ordering::Release);
            }
        })
    };

    let writer_transient = {
        let store = store.clone();
        tokio::spawn(async move {
            let mut purged = 0usize;
            for seq in 1u64..=120 {
                let handle = format!("transient-{seq:016x}");
                store
                    .revoke(&Revoked::Handle(handle), NOW_S + seq)
                    .await
                    .unwrap();
                if seq % 15 == 0 {
                    purged += store.purge(NOW_S + seq - 5).await.unwrap();
                }
            }
            purged += store.purge(NOW_S + 200).await.unwrap();
            assert_eq!(purged, 120);
        })
    };

    writer_dynamic.await.unwrap();
    writer_transient.await.unwrap();
    done.store(true, Ordering::Release);
    for reader in readers {
        reader.await.unwrap();
    }
}

#[tokio::test]
async fn concurrent_cold_open_enables_wal_without_sqlite_busy() {
    let dir = tempfile::tempdir().unwrap();
    let path = Arc::new(dir.path().join("cold-open.sqlite"));
    let threads = 8;
    let barrier = Arc::new(Barrier::new(threads));

    let mut handles = Vec::with_capacity(threads);
    for _ in 0..threads {
        let path = path.clone();
        let barrier = barrier.clone();
        handles.push(thread::spawn(move || {
            barrier.wait();
            Sqlite::open(&*path)
        }));
    }

    let mut stores = Vec::with_capacity(threads);
    for handle in handles {
        stores.push(handle.join().unwrap().unwrap());
    }

    let inspect = Connection::open(&*path).unwrap();
    let mode: String = inspect
        .pragma_query_value(None, "journal_mode", |row| row.get(0))
        .unwrap();
    assert!(mode.eq_ignore_ascii_case("wal"), "journal_mode was {mode}");
    drop(inspect);

    for (idx, store) in stores.iter().enumerate() {
        store
            .revoke(&Revoked::Handle(format!("opener-{idx}")), NOW_S + 500)
            .await
            .unwrap();
    }
    for idx in 0..threads {
        assert!(
            stores[0]
                .is_revoked(OTHER_PHONE, &format!("opener-{idx}"))
                .await
                .unwrap()
        );
    }
}

#[tokio::test]
async fn clean_shutdown_checkpoints_wal_and_persists_queued_writes() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("shutdown.sqlite");
    let store = Sqlite::open(&path).unwrap();

    let mut tasks = Vec::new();
    for i in 0u64..100 {
        let store = store.clone();
        tasks.push(tokio::spawn(async move {
            store
                .revoke(&Revoked::Device(numbered_device(i + 10)), NOW_S + 50 + i)
                .await
                .unwrap();
        }));
    }
    for task in tasks {
        task.await.unwrap();
    }

    drop(store);

    // After clean shutdown with no external readers, the WAL is either
    // removed by SQLite on last close or truncated to 0 bytes.
    let wal_path = path.with_file_name("shutdown.sqlite-wal");
    if let Ok(meta) = fs::metadata(&wal_path) {
        assert_eq!(meta.len(), 0, "WAL should be truncated on clean shutdown");
    }

    let reopened = Sqlite::open(&path).unwrap();
    for i in 0u64..100 {
        assert!(
            reopened
                .is_revoked(numbered_device(i + 10), "unrelated")
                .await
                .unwrap()
        );
    }
    assert_eq!(reopened.purge(NOW_S + 99).await.unwrap(), 50);
    assert_eq!(reopened.purge(NOW_S + 500).await.unwrap(), 50);
}

#[tokio::test]
async fn shutdown_does_not_stall_when_external_reader_holds_snapshot() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("external-reader.sqlite");
    let store = Sqlite::open(&path).unwrap();

    for i in 0u64..20 {
        store
            .revoke(&Revoked::Handle(format!("held-{i}")), NOW_S + 100)
            .await
            .unwrap();
    }

    // Hold an open read transaction on a separate connection so
    // `wal_checkpoint(TRUNCATE)` cannot truncate without waiting.
    let external = Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    external.execute_batch("BEGIN DEFERRED;").unwrap();
    let _: bool = external
        .query_row(
            "SELECT EXISTS (SELECT 1 FROM revoked WHERE id = 'handle:held-0')",
            [],
            |row| row.get(0),
        )
        .unwrap();

    let start = Instant::now();
    drop(store);
    let elapsed = start.elapsed();

    // Must fall back to non-blocking PASSIVE instead of stalling for the
    // 10-second busy_timeout.
    assert!(
        elapsed < Duration::from_secs(2),
        "shutdown stalled for {elapsed:?} while an external reader held a snapshot"
    );

    external.execute_batch("COMMIT;").unwrap();
    drop(external);

    let reopened = Sqlite::open(&path).unwrap();
    for i in 0u64..20 {
        assert!(
            reopened
                .is_revoked(OTHER_PHONE, &format!("held-{i}"))
                .await
                .unwrap()
        );
    }
}

#[test]
fn writer_connection_uses_wal_full_durability_and_manual_checkpoints() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("pragmas.sqlite");
    let connection = crate::store::open_writer_connection(&path).unwrap();

    let journal_mode: String = connection
        .pragma_query_value(None, "journal_mode", |row| row.get(0))
        .unwrap();
    assert!(journal_mode.eq_ignore_ascii_case("wal"));

    // SQLite reports `PRAGMA synchronous = FULL` as 2.
    let synchronous: i64 = connection
        .pragma_query_value(None, "synchronous", |row| row.get(0))
        .unwrap();
    assert_eq!(synchronous, 2);

    let autocheckpoint: i64 = connection
        .pragma_query_value(None, "wal_autocheckpoint", |row| row.get(0))
        .unwrap();
    assert_eq!(autocheckpoint, 0);
}

#[test]
fn checkpoint_tracker_resets_after_completed_checkpoint_and_retries_partial() {
    let mut tracker = crate::store::CheckpointTracker::default();
    assert!(!tracker.has_dirty_writes());
    assert!(!tracker.should_checkpoint());

    for _ in 0..511 {
        tracker.record_commit(1);
        assert!(!tracker.should_checkpoint());
    }
    tracker.record_commit(1);
    assert!(tracker.has_dirty_writes());
    assert!(tracker.should_checkpoint());

    // After a completed PASSIVE checkpoint, small bursts must not keep
    // re-checkpointing even though PASSIVE does not shrink the WAL file.
    tracker.record_checkpoint(Some(crate::store::WalCheckpoint {
        busy: 0,
        log_frames: 120,
        checkpointed_frames: 120,
    }));
    assert!(!tracker.has_dirty_writes());
    assert!(!tracker.should_checkpoint());

    for _ in 0..100 {
        tracker.record_commit(1);
        assert!(!tracker.should_checkpoint());
    }

    // A large purge counts its deleted rows toward the threshold.
    tracker.record_commit(500);
    assert!(tracker.should_checkpoint());

    // A partial PASSIVE checkpoint (blocked by an active reader snapshot)
    // retries after 32 subsequent commits and resets once wrap completes.
    tracker.record_checkpoint(Some(crate::store::WalCheckpoint {
        busy: 0,
        log_frames: 200,
        checkpointed_frames: 150,
    }));
    assert!(!tracker.has_dirty_writes());
    for _ in 0..31 {
        tracker.record_commit(1);
        assert!(!tracker.should_checkpoint());
    }
    tracker.record_commit(1);
    assert!(tracker.should_checkpoint());

    tracker.record_checkpoint(Some(crate::store::WalCheckpoint {
        busy: 0,
        log_frames: 232,
        checkpointed_frames: 232,
    }));
    for _ in 0..32 {
        tracker.record_commit(1);
        assert!(!tracker.should_checkpoint());
    }
}
