//! SQLite WAL concurrency, cold-open retry, lock-free warm open, read-only
//! compatibility, and explicit WAL checkpointing tests.

use super::*;
use crate::cache::{Cache, Kind, path_in};
use rusqlite::Connection;
use std::{
    path::Path,
    sync::{
        Arc, Barrier,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

fn pragma_text(path: &Path, name: &str) -> String {
    Connection::open(path)
        .unwrap()
        .pragma_query_value::<String, _>(None, name, |row| row.get(0))
        .unwrap()
}

#[test]
fn cold_open_wal_race_succeeds_across_many_threads() {
    for round in 0..10 {
        let dir = tempfile::tempdir().unwrap();
        let path = dir
            .path()
            .join(format!("cold-{round}"))
            .join("state.sqlite3");
        let barrier = Arc::new(Barrier::new(8));
        std::thread::scope(|scope| {
            for _ in 0..8 {
                let path = path.clone();
                let barrier = barrier.clone();
                scope.spawn(move || {
                    barrier.wait();
                    let store = Store::open(&path).unwrap();
                    assert_eq!(store.access(), Access::ReadWrite);
                    let _ = store.data_version().unwrap();
                    let _ = store.items().unwrap();
                });
            }
        });
        assert_eq!(
            pragma_text(&path, "journal_mode").to_ascii_lowercase(),
            "wal"
        );
    }
}

#[test]
fn cache_cold_open_wal_race_succeeds_across_many_threads() {
    for round in 0..10 {
        let dir = tempfile::tempdir().unwrap();
        let path = path_in(&dir.path().join(format!("cache-{round}")));
        let barrier = Arc::new(Barrier::new(8));
        std::thread::scope(|scope| {
            for idx in 0..8usize {
                let path = path.clone();
                let barrier = barrier.clone();
                scope.spawn(move || {
                    barrier.wait();
                    let cache = Cache::open_at(&path).unwrap();
                    cache
                        .put(Kind::Security, &format!("k-{idx}"), &idx)
                        .unwrap();
                });
            }
        });
        assert_eq!(
            pragma_text(&path, "journal_mode").to_ascii_lowercase(),
            "wal"
        );
    }
}

#[test]
fn imported_database_upgrades_to_wal_on_open() {
    let dir = tempfile::tempdir().unwrap();
    let legacy = dir.path().join("legacy").join("state.sqlite3");
    let imported = dir.path().join("imported").join("state.sqlite3");

    let mut old = Store::open(&legacy).unwrap();
    old.replace_items(
        &github(),
        &[item(&github(), "42", "Imported issue")],
        &Checkpoint::default(),
    )
    .unwrap();
    old.save_run(&run("r-import", Owner::Sheprd), Some(&session("r-import")))
        .unwrap();
    drop(old);

    Store::import(&legacy, &imported).unwrap();
    // `VACUUM INTO` produces a rollback-journal database even when the source was WAL.
    assert_eq!(
        pragma_text(&imported, "journal_mode").to_ascii_lowercase(),
        "delete"
    );

    let store = Store::open(&imported).unwrap();
    assert_eq!(store.access(), Access::ReadWrite);
    assert_eq!(store.items().unwrap().len(), 1);
    assert_eq!(store.runs().unwrap().len(), 1);
    assert_eq!(store.sessions().unwrap().len(), 1);
    assert_eq!(
        pragma_text(&imported, "journal_mode").to_ascii_lowercase(),
        "wal"
    );
}

#[test]
fn warm_open_and_read_only_open_do_not_take_a_write_lock() {
    let dir = tempfile::tempdir().unwrap();
    let path = store::database(&dir);
    let mut initial = Store::open(&path).unwrap();
    initial
        .replace_items(
            &github(),
            &[item(&github(), "1", "Visible while writer locked")],
            &Checkpoint::default(),
        )
        .unwrap();
    initial
        .save_run(&run("r1", Owner::Sheprd), Some(&session("r1")))
        .unwrap();
    drop(initial);

    // Hold the SQLite write lock on a separate connection.
    let writer = Connection::open(&path).unwrap();
    writer.execute_batch("BEGIN IMMEDIATE;").unwrap();

    let start = Instant::now();
    let rw = Store::open(&path).unwrap();
    assert_eq!(rw.access(), Access::ReadWrite);
    let snapshot = rw.read_snapshot().unwrap();
    assert_eq!(snapshot.items.len(), 1);
    assert_eq!(snapshot.runs.len(), 1);
    assert_eq!(snapshot.sessions.len(), 1);

    let ro = Store::open_read_only(&path).unwrap().unwrap();
    assert_eq!(ro.pragma_i64("query_only").unwrap(), 1);
    assert_eq!(
        ro.access(),
        Access::ReadOnly {
            found: SCHEMA_VERSION
        }
    );
    let ro_snapshot = ro.read_snapshot().unwrap();
    assert_eq!(ro_snapshot.items.len(), 1);
    assert_eq!(ro_snapshot.runs.len(), 1);
    assert_eq!(ro_snapshot.sessions.len(), 1);
    assert!(
        start.elapsed() < Duration::from_secs(2),
        "warm open or read_snapshot blocked on active writer"
    );

    writer.execute_batch("ROLLBACK;").unwrap();
}

#[test]
fn newer_schema_opens_read_only_without_mutating_journal_mode() {
    let dir = tempfile::tempdir().unwrap();
    let path = store::database(&dir);
    let mut initial = Store::open(&path).unwrap();
    initial
        .replace_items(
            &github(),
            &[item(&github(), "9", "Future schema item")],
            &Checkpoint::default(),
        )
        .unwrap();
    drop(initial);

    let future = SCHEMA_VERSION + 2;
    let conn = Connection::open(&path).unwrap();
    conn.execute_batch(&format!(
        "PRAGMA journal_mode = DELETE; PRAGMA user_version = {future};"
    ))
    .unwrap();
    drop(conn);

    // `Store::open` must downgrade to ReadOnly without switching journal_mode.
    let mut store = Store::open(&path).unwrap();
    assert_eq!(store.access(), Access::ReadOnly { found: future });
    assert_eq!(store.pragma_i64("query_only").unwrap(), 1);
    assert_eq!(
        pragma_text(&path, "journal_mode").to_ascii_lowercase(),
        "delete"
    );
    assert_eq!(store.items().unwrap().len(), 1);
    assert_eq!(store.read_snapshot().unwrap().items.len(), 1);
    assert!(matches!(
        store.save_run(&run("x", Owner::Sheprd), None),
        Err(Error::NewerSchema { found, known }) if found == future && known == SCHEMA_VERSION
    ));
    assert!(matches!(
        store.wal_checkpoint_passive(),
        Err(Error::NewerSchema { found, known }) if found == future && known == SCHEMA_VERSION
    ));
    assert!(matches!(
        store.set_wal_autocheckpoint(0),
        Err(Error::NewerSchema { found, known }) if found == future && known == SCHEMA_VERSION
    ));

    // `Store::open_read_only` also opens newer schemas and preserves Access::ReadOnly.
    let mut ro = Store::open_read_only(&path).unwrap().unwrap();
    assert_eq!(ro.access(), Access::ReadOnly { found: future });
    assert_eq!(ro.items().unwrap().len(), 1);
    assert!(matches!(
        ro.replace_items(&github(), &[], &Checkpoint::default()),
        Err(Error::NewerSchema { found, known }) if found == future && known == SCHEMA_VERSION
    ));
}

#[test]
fn explicit_wal_checkpoints_and_nowait_fallback_during_active_reader() {
    let dir = tempfile::tempdir().unwrap();
    let path = store::database(&dir);
    let mut writer = Store::open(&path).unwrap();
    assert_eq!(writer.pragma_i64("synchronous").unwrap(), 1); // NORMAL
    writer.set_wal_autocheckpoint(0).unwrap();
    assert_eq!(writer.pragma_i64("wal_autocheckpoint").unwrap(), 0);
    assert_eq!(
        pragma_text(&path, "journal_mode").to_ascii_lowercase(),
        "wal"
    );

    let source = github();
    for round in 0..10 {
        let items: Vec<Item> = (0..25)
            .map(|i| item(&source, &format!("{i}"), &format!("Round {round} item {i}")))
            .collect();
        writer
            .replace_items(&source, &items, &Checkpoint::default())
            .unwrap();
    }

    let passive = writer.wal_checkpoint_passive().unwrap();
    assert_eq!(passive.busy, 0);
    assert!(passive.log_frames > 0);
    assert_eq!(passive.checkpointed_frames, passive.log_frames);

    let truncated = writer.wal_checkpoint_truncate().unwrap();
    assert_eq!(truncated.busy, 0);
    assert_eq!(truncated.log_frames, 0);

    // Hold an active read snapshot on a separate read-only connection, then write
    // new frames so `TRUNCATE` cannot complete without blocking.
    let reader = Connection::open_with_flags(
        &path,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .unwrap();
    reader
        .execute_batch("BEGIN DEFERRED; SELECT COUNT(*) FROM issues;")
        .unwrap();

    for round in 10..15 {
        let items: Vec<Item> = (0..25)
            .map(|i| item(&source, &format!("{i}"), &format!("Round {round} item {i}")))
            .collect();
        writer
            .replace_items(&source, &items, &Checkpoint::default())
            .unwrap();
    }

    // `wal_checkpoint_truncate_nowait` must not stall for the 5-second busy_timeout.
    let started = Instant::now();
    let _fallback = writer.wal_checkpoint_truncate_nowait().unwrap();
    assert!(
        started.elapsed() < Duration::from_secs(1),
        "wal_checkpoint_truncate_nowait stalled while reader held snapshot"
    );

    // Once the reader releases its snapshot, truncate_nowait completes cleanly.
    reader.execute_batch("COMMIT;").unwrap();
    drop(reader);
    let clean = writer.wal_checkpoint_truncate_nowait().unwrap();
    assert_eq!(clean.busy, 0);
    assert_eq!(clean.log_frames, 0);
}

#[test]
fn concurrent_read_only_snapshots_stay_consistent_during_writes_and_checkpoints() {
    struct SetOnDrop<'a>(&'a AtomicBool);
    impl Drop for SetOnDrop<'_> {
        fn drop(&mut self) {
            self.0.store(true, Ordering::Release);
        }
    }

    let dir = tempfile::tempdir().unwrap();
    let path = store::database(&dir);
    let mut seed = Store::open(&path).unwrap();
    let source = github();
    seed.replace_items(
        &source,
        &[item(&source, "0", "Seed")],
        &Checkpoint::default(),
    )
    .unwrap();
    seed.save_run(&run("r-0", Owner::Sheprd), Some(&session("r-0")))
        .unwrap();
    drop(seed);

    let done = AtomicBool::new(false);
    std::thread::scope(|scope| {
        let writer_path = path.clone();
        let done_ref = &done;
        scope.spawn(move || {
            let _finish = SetOnDrop(done_ref);
            let mut writer = Store::open(&writer_path).unwrap();
            writer.set_wal_autocheckpoint(0).unwrap();
            let source = github();
            for i in 1..=40 {
                let id = format!("r-{i}");
                writer
                    .save_run(&run(&id, Owner::Sheprd), Some(&session(&id)))
                    .unwrap();
                let items: Vec<Item> = (0..15)
                    .map(|n| item(&source, &format!("{n}"), &format!("Sync {i}-{n}")))
                    .collect();
                writer
                    .replace_items(&source, &items, &Checkpoint::default())
                    .unwrap();
                if i % 8 == 0 {
                    let _ = writer.wal_checkpoint_passive().unwrap();
                }
            }
            let _ = writer.wal_checkpoint_truncate_nowait().unwrap();
        });

        for _ in 0..4 {
            let reader_path = path.clone();
            let done_ref = &done;
            scope.spawn(move || {
                let ro = Store::open_read_only(&reader_path).unwrap().unwrap();
                let mut reads = 0usize;
                let deadline = Instant::now() + Duration::from_secs(30);
                while !done_ref.load(Ordering::Acquire) || reads < 20 {
                    assert!(
                        Instant::now() < deadline,
                        "concurrent reader timed out after {reads} reads"
                    );
                    let snapshot = ro.read_snapshot().unwrap();
                    assert!(!snapshot.items.is_empty());
                    // Every session in the snapshot must have its matching run in the same snapshot.
                    assert_eq!(snapshot.runs.len(), snapshot.sessions.len());
                    for sess in &snapshot.sessions {
                        assert!(
                            snapshot.runs.iter().any(|run| run.id == sess.run_id),
                            "session {} missing from snapshot runs",
                            sess.run_id
                        );
                    }
                    reads += 1;
                }
            });
        }
    });
}
