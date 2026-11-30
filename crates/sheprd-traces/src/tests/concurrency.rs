use super::*;
use crate::{StoreReadPool, StoreWriter, index_with_writer, sync};
use rusqlite::TransactionBehavior;
use sheprd_client::device_tags::ComputerTags;
use std::{
    sync::{
        Arc, Barrier, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

struct SetOnDrop<'a>(&'a AtomicBool);

impl Drop for SetOnDrop<'_> {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Release);
    }
}

#[test]
fn writer_thread_and_multiple_read_only_readers_run_concurrently() {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("traces/traces.sqlite3");
    let home = tempfile::tempdir().unwrap();
    let file = claude_file(home.path());
    write(&file, fixtures::CLAUDE);

    let mut store = Store::open(&db_path).unwrap();
    index(&mut store, &host(), &roots(home.path()), &redactor(), NOW).unwrap();
    drop(store);

    // Read-only open returns Some on an initialized index and refuses writes.
    let ro = Store::open_read_only(&db_path).unwrap().unwrap();
    assert_eq!(ro.sessions(None, 10).unwrap().len(), 1);
    drop(ro);

    let done = AtomicBool::new(false);
    let start = Instant::now();
    std::thread::scope(|scope| {
        let writer_db = db_path.clone();
        let writer_home = home.path().to_path_buf();
        let writer_file = file.clone();
        let done_ref = &done;
        scope.spawn(move || {
            let _finish = SetOnDrop(done_ref);
            let mut store = Store::open(&writer_db).unwrap();
            let h = host();
            let r = roots(&writer_home);
            let red = redactor();
            for i in 0..40 {
                let line = format!(
                    "{{\"type\":\"user\",\"timestamp\":\"2026-11-29T10:{:02}:{:02}.000Z\",\"message\":{{\"content\":\"msg {i}\"}}}}\n",
                    i / 60,
                    i % 60
                );
                append(&writer_file, &line);
                index(&mut store, &h, &r, &red, NOW + i as i64 * 1000).unwrap();
            }
        });

        for _ in 0..6 {
            let reader_db = db_path.clone();
            let done_ref = &done;
            scope.spawn(move || {
                let mut cache = crate::OverlapCache::default();
                let mut reads = 0usize;
                let deadline = Instant::now() + Duration::from_secs(30);
                while !done_ref.load(Ordering::Acquire) || reads < 15 {
                    assert!(
                        Instant::now() < deadline,
                        "concurrent trace reader timed out after {reads} reads"
                    );
                    let store = Store::open_for_read(&reader_db).unwrap();
                    let sessions = store.sessions(None, 50).unwrap();
                    assert!(!sessions.is_empty());
                    let _ = store.activity_for(0, i64::MAX, None).unwrap();
                    let _ = store
                        .cached_overlap(&mut cache, NOW + 60_000, 7, None, None)
                        .unwrap();
                    let _ = store.events(&sessions[0].id, 0, 100).unwrap();
                    reads += 1;
                }
            });
        }
    });
    assert!(
        start.elapsed() < Duration::from_secs(10),
        "concurrent write + 6 readers took {:?}",
        start.elapsed()
    );
}

#[test]
fn read_only_store_never_blocks_on_active_write_transaction_and_refuses_writes() {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("traces/traces.sqlite3");
    let home = tempfile::tempdir().unwrap();
    let file = claude_file(home.path());
    write(&file, fixtures::CLAUDE);

    let mut writer = Store::open(&db_path).unwrap();
    index(&mut writer, &host(), &roots(home.path()), &redactor(), NOW).unwrap();

    // Hold an active IMMEDIATE write transaction with an uncommitted insert.
    let tx = writer
        .connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .unwrap();
    tx.execute(
        "INSERT INTO hosts (host_id, label, os, kind, last_seen_at) VALUES ('pending', 'p', 'mac', 'peer', 1)",
        [],
    )
    .unwrap();

    // Open a brand-new read-only Store and run every UI read query while the
    // write transaction is held open — must complete immediately without waiting.
    let start = Instant::now();
    let ro = Store::open_read_only(&db_path).unwrap().unwrap();
    let sessions = ro.sessions(None, 50).unwrap();
    assert_eq!(sessions.len(), 1);
    let events = ro.events(&sessions[0].id, 0, 100).unwrap();
    assert!(!events.is_empty());
    let _ = ro.activity_for(0, i64::MAX, None).unwrap();
    let mut cache = crate::OverlapCache::default();
    let _ = ro.cached_overlap(&mut cache, NOW, 7, None, None).unwrap();
    let _ = ro.hosts().unwrap();
    assert!(
        start.elapsed() < Duration::from_secs(1),
        "read-only queries blocked on active write transaction: {:?}",
        start.elapsed()
    );

    // Strictly read-only handle refuses writes (`query_only = ON`).
    assert!(
        ro.connection
            .execute(
                "INSERT INTO hosts (host_id, label, os, kind) VALUES ('bad', 'b', 'mac', 'peer')",
                []
            )
            .is_err()
    );

    drop(ro);
    tx.rollback().unwrap();
}

#[test]
fn open_read_only_returns_none_before_initialization_without_creating_files() {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("traces/traces.sqlite3");

    assert!(Store::open_read_only(&db_path).unwrap().is_none());
    assert!(!db_path.exists());

    let pool = StoreReadPool::new(&db_path);
    assert!(
        pool.with_read_only(|store| store.sessions(None, 10))
            .unwrap()
            .is_none()
    );
    assert!(!db_path.exists());
}

#[test]
fn cold_open_wal_race_succeeds_without_sqlite_busy() {
    for _ in 0..10 {
        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join("traces/traces.sqlite3");
        let barrier = Arc::new(Barrier::new(8));

        std::thread::scope(|scope| {
            for _ in 0..8 {
                let p = db_path.clone();
                let b = Arc::clone(&barrier);
                scope.spawn(move || {
                    b.wait();
                    let store = Store::open(&p).unwrap();
                    let mode: String = store
                        .connection
                        .pragma_query_value(None, "journal_mode", |row| row.get(0))
                        .unwrap();
                    assert!(mode.eq_ignore_ascii_case("wal"), "journal_mode={mode}");
                    let sync_mode: i64 = store
                        .connection
                        .pragma_query_value(None, "synchronous", |row| row.get(0))
                        .unwrap();
                    // SQLite NORMAL == 1
                    assert_eq!(sync_mode, 1);
                });
            }
        });
    }
}

#[test]
fn store_writer_high_priority_preempts_queued_low_priority_work() {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("traces/traces.sqlite3");
    let writer = StoreWriter::start(&db_path).unwrap();
    let handle = writer.handle();

    let (gate_tx, gate_rx) = mpsc::channel::<()>();
    let (started_tx, started_rx) = mpsc::channel::<()>();
    let order = Arc::new(Mutex::new(Vec::<&'static str>::new()));

    // Occupy the writer thread with one gated low-priority task.
    let h_block = handle.clone();
    let order_block = Arc::clone(&order);
    let blocker = std::thread::spawn(move || {
        h_block
            .write_low(move |_| {
                started_tx.send(()).unwrap();
                gate_rx.recv().unwrap();
                order_block.lock().unwrap().push("blocker");
                Ok(())
            })
            .unwrap();
    });
    started_rx.recv().unwrap();

    // Enqueue several low-priority writes behind the blocker.
    let mut low_threads = Vec::new();
    for _ in 0..4 {
        let h = handle.clone();
        let o = Arc::clone(&order);
        low_threads.push(std::thread::spawn(move || {
            h.write_low(move |_| {
                o.lock().unwrap().push("low");
                Ok(())
            })
            .unwrap();
        }));
    }
    // Let the low tasks reach the writer queue.
    std::thread::sleep(Duration::from_millis(20));

    // Enqueue high-priority writes while the low queue is populated.
    let mut high_threads = Vec::new();
    for _ in 0..2 {
        let h = handle.clone();
        let o = Arc::clone(&order);
        high_threads.push(std::thread::spawn(move || {
            h.write_high(move |_| {
                o.lock().unwrap().push("high");
                Ok(())
            })
            .unwrap();
        }));
    }
    std::thread::sleep(Duration::from_millis(20));

    // Release the blocker and verify both high-priority tasks preempt all queued low tasks.
    gate_tx.send(()).unwrap();
    blocker.join().unwrap();
    for t in high_threads {
        t.join().unwrap();
    }
    for t in low_threads {
        t.join().unwrap();
    }

    let executed = order.lock().unwrap().clone();
    assert_eq!(
        executed,
        vec!["blocker", "high", "high", "low", "low", "low", "low"]
    );
    assert_eq!(writer.generation(), 7);
    writer.shutdown();
}

#[test]
fn store_writer_keeps_wal_bounded_and_truncates_on_shutdown() {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("traces/traces.sqlite3");
    let home = tempfile::tempdir().unwrap();
    let file = claude_file(home.path());
    write(&file, fixtures::CLAUDE);

    let writer = StoreWriter::start(&db_path).unwrap();
    let handle = writer.handle();
    let pool = StoreReadPool::new(&db_path);
    let h = host();
    let r = roots(home.path());
    let red = redactor();

    let notified = Arc::new(AtomicU64::new(0));
    let sub_counter = Arc::clone(&notified);
    let sub = handle.subscribe(move |gen_id| {
        sub_counter.store(gen_id, Ordering::Release);
    });

    // Generate > 4 MiB of WAL traffic via repeated scan batches alongside a pooled reader.
    let wal_path = std::path::PathBuf::from(format!("{}-wal", db_path.display()));
    let mut peak_wal = 0u64;
    let payload_body = "x".repeat(2_000);
    for batch in 0..80usize {
        let mut lines = String::new();
        for j in 0..10usize {
            let seq = batch * 10 + j;
            lines.push_str(&format!(
                "{{\"type\":\"user\",\"timestamp\":\"2026-11-29T10:{:02}:{:02}.000Z\",\"message\":{{\"content\":\"batch {seq} {payload_body}\"}}}}\n",
                (seq / 60) % 60,
                seq % 60
            ));
        }
        append(&file, &lines);
        let reader = Store::open_read_only(&db_path).unwrap().unwrap();
        index_with_writer(&reader, &handle, &h, &r, &red, NOW + batch as i64 * 1000).unwrap();
        drop(reader);

        // Interleave pooled read-only queries and high-priority tag updates.
        let sessions = pool
            .with_read_only(|store| store.sessions(None, 20))
            .unwrap()
            .unwrap();
        assert_eq!(sessions.len(), 1);
        if batch % 10 == 0 {
            let host_id = h.id.clone();
            let tags = ComputerTags::new(["bench"], (batch + 1) as u64);
            handle
                .write_high(move |store| store.set_host_tags(&host_id, tags, (batch + 1) as u64))
                .unwrap();
        }
        if let Ok(meta) = fs::metadata(&wal_path) {
            peak_wal = peak_wal.max(meta.len());
        }
    }

    // Idle pooled read-only connection must NOT block WAL checkpointing or truncation.
    assert!(
        peak_wal < 12 * 1024 * 1024,
        "WAL grew unboundedly: peak={peak_wal} bytes"
    );
    assert!(notified.load(Ordering::Acquire) > 0);
    handle.unsubscribe(sub);

    writer.shutdown();
    let post_shutdown_wal = fs::metadata(&wal_path).map(|m| m.len()).unwrap_or(0);
    assert_eq!(
        post_shutdown_wal, 0,
        "clean shutdown should truncate WAL to 0 bytes even with idle pooled readers"
    );
    pool.clear();
}

#[test]
fn exchange_with_writer_replicates_without_holding_writer_across_transport() {
    let dir = tempfile::tempdir().unwrap();
    let db_a = dir.path().join("a/traces.sqlite3");
    let db_b = dir.path().join("b/traces.sqlite3");
    let home = tempfile::tempdir().unwrap();
    write(&claude_file(home.path()), fixtures::CLAUDE);

    let mut store_a = Store::open(&db_a).unwrap();
    index(&mut store_a, &host(), &roots(home.path()), &redactor(), NOW).unwrap();

    let writer_b = StoreWriter::start(&db_b).unwrap();
    let handle_b = writer_b.handle();
    let reader_b = Store::open_read_only(&db_b).unwrap().unwrap();

    for _ in 0..3 {
        let more = sync::exchange_with_writer(&reader_b, &handle_b, "ssh:a", NOW, |bytes| {
            let mut out = Vec::new();
            sync::serve(&mut store_a, bytes, &mut out).map_err(|_| sync::Error::WorkerStopped)?;
            Ok(out)
        })
        .unwrap();
        if !more {
            break;
        }
    }

    let sessions = reader_b.sessions(None, 10).unwrap();
    assert_eq!(sessions.len(), 1);
    assert_eq!(sessions[0].messages, 3);
    drop(reader_b);
    writer_b.shutdown();
}

#[test]
fn shutdown_fast_detaches_on_timeout_and_drop_does_not_block() {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("traces/traces.sqlite3");
    let mut writer = StoreWriter::start(&db_path).unwrap();
    let handle = writer.handle();

    let (started_tx, started_rx) = mpsc::channel::<()>();
    let (release_tx, release_rx) = mpsc::channel::<()>();
    let blocker = std::thread::spawn(move || {
        let _ = handle.write_low(move |_| {
            let _ = started_tx.send(());
            let _ = release_rx.recv();
            Ok(())
        });
    });
    started_rx.recv().unwrap();

    let start = Instant::now();
    writer.shutdown_fast(Duration::from_millis(30));
    drop(writer);
    let elapsed = start.elapsed();
    assert!(
        elapsed < Duration::from_millis(400),
        "shutdown_fast + drop waited past timeout: {elapsed:?}"
    );

    // Let the detached worker exit cleanly before tempdir drops.
    let _ = release_tx.send(());
    let _ = blocker.join();
}

#[test]
fn writer_panic_marks_stopped_and_unblocks_pending_and_future_writes() {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("traces/traces.sqlite3");
    let writer = StoreWriter::start(&db_path).unwrap();
    let handle = writer.handle();

    let (started_tx, started_rx) = mpsc::channel::<()>();
    let (release_tx, release_rx) = mpsc::channel::<()>();

    let h_panic = handle.clone();
    let panicker = std::thread::spawn(move || {
        h_panic.write_low::<(), _>(move |_| {
            let _ = started_tx.send(());
            let _ = release_rx.recv();
            panic!("simulated writer task panic");
        })
    });
    started_rx.recv().unwrap();

    // Queue both a high- and a low-priority write behind the panicking task.
    let h_high = handle.clone();
    let queued_high = std::thread::spawn(move || h_high.write_high(|_| Ok(())));
    let h_low = handle.clone();
    let queued_low = std::thread::spawn(move || h_low.write_low(|_| Ok(())));
    std::thread::sleep(Duration::from_millis(20));

    release_tx.send(()).unwrap();

    assert!(matches!(
        panicker.join().unwrap(),
        Err(crate::Error::WriterStopped)
    ));
    assert!(matches!(
        queued_high.join().unwrap(),
        Err(crate::Error::WriterStopped)
    ));
    assert!(matches!(
        queued_low.join().unwrap(),
        Err(crate::Error::WriterStopped)
    ));
    assert!(matches!(
        handle.write_high(|_| Ok(())),
        Err(crate::Error::WriterStopped)
    ));
    assert!(matches!(
        handle.write_low(|_| Ok(())),
        Err(crate::Error::WriterStopped)
    ));

    // Dropping the writer after a worker panic completes cleanly.
    drop(writer);
}
