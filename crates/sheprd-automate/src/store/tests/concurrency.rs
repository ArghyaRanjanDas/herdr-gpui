use super::*;
use std::{
    sync::{
        Arc, Barrier,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

#[test]
fn open_read_only_returns_none_without_creating_files_when_missing() {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("nested/state.sqlite");
    assert!(Store::open_read_only(&db_path).unwrap().is_none());
    assert!(!db_path.exists());
    assert!(!db_path.parent().unwrap().exists());

    // open_for_read returns an empty in-memory store without creating disk files.
    let store = Store::open_for_read(&db_path).unwrap();
    assert!(store.repos().unwrap().is_empty());
    assert!(store.scripts().unwrap().is_empty());
    assert!(store.runs(None, 10).unwrap().is_empty());
    assert!(store.daemon().unwrap().is_none());
    assert!(!db_path.exists());
}

#[test]
fn open_read_only_enforces_query_only_and_checks_schema_version() {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("state.sqlite");
    {
        let rw = Store::open(&db_path).unwrap();
        rw.add_repo("/work/repo", 100).unwrap();
    }

    let ro = Store::open_read_only(&db_path).unwrap().unwrap();
    assert_eq!(ro.repos().unwrap(), vec!["/work/repo"]);
    // Writes must be refused by SQLITE_OPEN_READ_ONLY + PRAGMA query_only = ON.
    assert!(ro.add_repo("/work/other", 101).is_err());
    drop(ro);

    // Newer schema is refused with Error::Schema.
    let conn = Connection::open(&db_path).unwrap();
    conn.execute("UPDATE meta SET value = '99' WHERE key = 'schema'", [])
        .unwrap();
    drop(conn);
    assert!(matches!(
        Store::open_read_only(&db_path),
        Err(crate::Error::Schema { found: 99 })
    ));

    // Older schema returns Ok(None) without mutating the database.
    let conn = Connection::open(&db_path).unwrap();
    conn.execute("UPDATE meta SET value = '1' WHERE key = 'schema'", [])
        .unwrap();
    drop(conn);
    assert!(Store::open_read_only(&db_path).unwrap().is_none());
}

#[test]
fn read_write_open_sets_wal_and_synchronous_normal() {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("state.sqlite");
    let store = Store::open(&db_path).unwrap();
    let mode: String = store
        .connection
        .pragma_query_value(None, "journal_mode", |row| row.get(0))
        .unwrap();
    let sync: i64 = store
        .connection
        .pragma_query_value(None, "synchronous", |row| row.get(0))
        .unwrap();
    assert!(mode.eq_ignore_ascii_case("wal"), "journal_mode={mode}");
    // SQLite synchronous=NORMAL is 1.
    assert_eq!(sync, 1);
}

#[test]
fn read_only_queries_do_not_block_during_active_write_transaction() {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("state.sqlite");
    {
        let rw = Store::open(&db_path).unwrap();
        rw.beat(100, "0.1.0", 10, 20).unwrap();
        rw.add_repo("/work/repo", 20).unwrap();
        let run = rw.start_run(&new_run("/a.luau", Some(1))).unwrap().unwrap();
        rw.start_step(run, 1, "sh", "just ci", 21).unwrap();
    }

    let hold = Duration::from_millis(200);
    let writer_locked = Arc::new(Barrier::new(2));
    let reader_done = Arc::new(AtomicBool::new(false));

    let read_elapsed = std::thread::scope(|scope| {
        let writer_db = db_path.clone();
        let barrier_w = writer_locked.clone();
        let reader_done_w = reader_done.clone();
        let writer = scope.spawn(move || {
            let conn = Connection::open(&writer_db).unwrap();
            conn.execute_batch("BEGIN IMMEDIATE;").unwrap();
            conn.execute("UPDATE daemon SET beat_at = 999 WHERE id = 1", [])
                .unwrap();
            barrier_w.wait();
            let start = Instant::now();
            while start.elapsed() < hold && !reader_done_w.load(Ordering::Acquire) {
                std::thread::sleep(Duration::from_millis(5));
            }
            // Keep the lock briefly even after the reader signals so the reader
            // provably finished before COMMIT.
            let reader_finished_while_locked = reader_done_w.load(Ordering::Acquire);
            conn.execute_batch("COMMIT;").unwrap();
            reader_finished_while_locked
        });

        writer_locked.wait();
        let t0 = Instant::now();
        let ro = Store::open_read_only(&db_path).unwrap().unwrap();
        // Reader sees the last committed snapshot (beat_at = 20), not the uncommitted 999.
        assert_eq!(ro.daemon().unwrap().unwrap().beat_at, Some(20));
        assert_eq!(ro.repos().unwrap(), vec!["/work/repo"]);
        assert_eq!(ro.runs(None, 10).unwrap().len(), 1);
        let elapsed = t0.elapsed();
        reader_done.store(true, Ordering::Release);

        let finished_while_locked = writer.join().unwrap();
        assert!(
            finished_while_locked,
            "read-only query waited for writer COMMIT instead of reading WAL snapshot"
        );
        elapsed
    });

    assert!(
        read_elapsed < hold,
        "read-only query took {read_elapsed:?}, expected well below write hold {hold:?}"
    );
    // After commit, a fresh read sees the new beat_at.
    let ro = Store::open_read_only(&db_path).unwrap().unwrap();
    assert_eq!(ro.daemon().unwrap().unwrap().beat_at, Some(999));
}

#[test]
fn simultaneous_cold_opens_succeed_without_sqlite_busy_or_schema_race() {
    for round in 0..8 {
        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join(format!("cold-{round}.sqlite"));
        let threads = 8;
        let barrier = Arc::new(Barrier::new(threads));

        std::thread::scope(|scope| {
            let mut handles = Vec::with_capacity(threads);
            for idx in 0..threads {
                let path = db_path.clone();
                let ready = barrier.clone();
                handles.push(scope.spawn(move || {
                    ready.wait();
                    let store = Store::open(&path)?;
                    store.add_repo(&format!("/repo/{idx}"), i64::try_from(idx).unwrap_or(0))?;
                    Ok::<(), crate::Error>(())
                }));
            }
            for handle in handles {
                handle.join().unwrap().unwrap();
            }
        });

        let ro = Store::open_read_only(&db_path).unwrap().unwrap();
        assert_eq!(ro.repos().unwrap().len(), threads);
    }
}

#[test]
fn wal_checkpoint_helpers_checkpoint_and_nowait_never_stalls_on_reader() {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("state.sqlite");
    let writer = Store::open(&db_path).unwrap();
    for i in 0..50 {
        writer.beat(100, "0.1.0", 10, i64::from(i)).unwrap();
        writer
            .add_repo(&format!("/work/repo-{i}"), i64::from(i))
            .unwrap();
    }
    assert!(writer.wal_size() > 0, "writes should populate the WAL file");

    let passive = writer.wal_checkpoint_passive().unwrap();
    assert_eq!(passive.busy, 0);
    assert_eq!(passive.checkpointed_frames, passive.log_frames);

    // Hold a read snapshot on another connection and verify truncate_nowait
    // returns immediately rather than waiting for BUSY_TIMEOUT (5s).
    let reader = Store::open_read_only(&db_path).unwrap().unwrap();
    let read_tx =
        Transaction::new_unchecked(&reader.connection, TransactionBehavior::Deferred).unwrap();
    let _: i64 = read_tx
        .query_row("SELECT COUNT(*) FROM repos", [], |row| row.get(0))
        .unwrap();
    writer.beat(100, "0.1.0", 10, 999).unwrap();

    let t0 = Instant::now();
    let _ = writer.wal_checkpoint_truncate_nowait().unwrap();
    assert!(
        t0.elapsed() < Duration::from_secs(1),
        "wal_checkpoint_truncate_nowait stalled for {:?}",
        t0.elapsed()
    );

    drop(read_tx);
    drop(reader);

    let truncated = writer.wal_checkpoint_truncate().unwrap();
    assert_eq!(truncated.busy, 0);
    assert_eq!(writer.wal_size(), 0);
}

#[test]
fn read_snapshot_provides_consistent_wal_view_across_concurrent_writes() {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("state.sqlite");
    let writer = Store::open(&db_path).unwrap();
    writer.beat(1, "0.1.0", 1, 10).unwrap();
    writer.add_repo("/work/a", 10).unwrap();

    let reader = Store::open_read_only(&db_path).unwrap().unwrap();
    reader
        .read_snapshot(|| {
            assert_eq!(reader.daemon()?.unwrap().beat_at, Some(10));
            // Commit a concurrent write from another connection while the
            // reader's DEFERRED snapshot is open.
            writer.beat(1, "0.1.0", 1, 99)?;
            writer.add_repo("/work/b", 99)?;
            // Inside the same snapshot, the reader still sees the consistent prior state.
            assert_eq!(reader.daemon()?.unwrap().beat_at, Some(10));
            assert_eq!(reader.repos()?, vec!["/work/a"]);
            Ok(())
        })
        .unwrap();

    // Outside the snapshot, the reader immediately observes the committed writes.
    assert_eq!(reader.daemon().unwrap().unwrap().beat_at, Some(99));
    assert_eq!(reader.repos().unwrap(), vec!["/work/a", "/work/b"]);
}

#[test]
fn concurrent_writer_and_read_only_readers_complete_cleanly() {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("state.sqlite");
    {
        let rw = Store::open(&db_path).unwrap();
        rw.beat(1, "0.1.0", 1, 1).unwrap();
        rw.add_repo("/work/repo", 1).unwrap();
    }

    let done = Arc::new(AtomicBool::new(false));
    std::thread::scope(|scope| {
        let writer_db = db_path.clone();
        let done_w = done.clone();
        scope.spawn(move || {
            let store = Store::open(&writer_db).unwrap();
            for i in 0..80i64 {
                store.beat(1, "0.1.0", 1, i + 10).unwrap();
                let run = store.start_run(&new_run("/a.luau", None)).unwrap().unwrap();
                store.start_step(run, 1, "sh", "echo ok", i + 10).unwrap();
                store
                    .finish_run(run, RunState::Completed, None, i + 11)
                    .unwrap();
                if i % 20 == 0 {
                    let _ = store.wal_checkpoint_passive().unwrap();
                }
            }
            done_w.store(true, Ordering::Release);
        });

        for _ in 0..4 {
            let reader_db = db_path.clone();
            let done_r = done.clone();
            scope.spawn(move || {
                let mut reads = 0usize;
                while !done_r.load(Ordering::Acquire) || reads < 20 {
                    let store = Store::open_for_read(&reader_db).unwrap();
                    assert!(store.daemon().unwrap().is_some());
                    assert_eq!(store.repos().unwrap().len(), 1);
                    let _ = store.runs(None, 20).unwrap();
                    reads += 1;
                }
            });
        }
    });
}
