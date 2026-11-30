use super::*;
use std::sync::atomic::{AtomicBool, Ordering};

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
    let start = std::time::Instant::now();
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
                let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
                while !done_ref.load(Ordering::Acquire) || reads < 15 {
                    assert!(
                        std::time::Instant::now() < deadline,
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
        start.elapsed() < std::time::Duration::from_secs(10),
        "concurrent write + 6 readers took {:?}",
        start.elapsed()
    );
}
