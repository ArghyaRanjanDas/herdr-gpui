use super::*;

#[test]
fn an_entry_reads_back_until_replaced_or_removed() {
    let dir = tempfile::tempdir().unwrap();
    let cache = Cache::open_at(&path_in(dir.path())).unwrap();
    assert_eq!(cache.get::<Vec<u32>>(Kind::Security, "a").unwrap(), None);
    cache.put(Kind::Security, "a", &vec![1, 2]).unwrap();
    let entry = cache.get::<Vec<u32>>(Kind::Security, "a").unwrap().unwrap();
    assert_eq!(entry.value, vec![1, 2]);
    // Kinds keep their own keys.
    assert_eq!(cache.get::<Vec<u32>>(Kind::Repository, "a").unwrap(), None);
    cache.put(Kind::Security, "a", &vec![3]).unwrap();
    // Another connection, as another window opens one, sees the write.
    let other = Cache::open_at(&path_in(dir.path())).unwrap();
    assert_eq!(
        other
            .get::<Vec<u32>>(Kind::Security, "a")
            .unwrap()
            .unwrap()
            .value,
        vec![3]
    );
    cache.remove(Kind::Security, "a").unwrap();
    assert_eq!(other.get::<Vec<u32>>(Kind::Security, "a").unwrap(), None);
}

#[test]
fn a_value_that_no_longer_decodes_is_a_miss() {
    let dir = tempfile::tempdir().unwrap();
    let cache = Cache::open_at(&path_in(dir.path())).unwrap();
    cache.put(Kind::Repository, "k", &"text").unwrap();
    assert_eq!(cache.get::<Vec<u32>>(Kind::Repository, "k").unwrap(), None);
}

#[test]
#[cfg(unix)]
fn the_file_is_private() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let path = path_in(&dir.path().join("state"));
    Cache::open_at(&path).unwrap();
    let mode = std::fs::metadata(&path).unwrap().permissions().mode();
    assert_eq!(mode & 0o077, 0, "{mode:o}");
}

#[test]
fn put_many_and_get_all_support_concurrent_writer_and_readers() {
    use std::sync::atomic::{AtomicBool, Ordering};
    struct SetOnDrop<'a>(&'a AtomicBool);
    impl Drop for SetOnDrop<'_> {
        fn drop(&mut self) {
            self.0.store(true, Ordering::Release);
        }
    }

    let dir = tempfile::tempdir().unwrap();
    let path = path_in(dir.path());
    assert!(Cache::open_read_only(&path).unwrap().is_none());
    let mut cache = Cache::open_at(&path).unwrap();
    let items: Vec<(String, u32)> = (0..200).map(|i| (format!("Local\n/wt/{i}"), i)).collect();
    let refs: Vec<(&str, &u32)> = items.iter().map(|(k, v)| (k.as_str(), v)).collect();
    cache.put_many(Kind::Checkout, &refs).unwrap();

    let all = cache.get_all::<u32>(Kind::Checkout).unwrap();
    assert_eq!(all.len(), 200);

    let done = AtomicBool::new(false);
    std::thread::scope(|scope| {
        let writer_path = path.clone();
        let done_ref = &done;
        scope.spawn(move || {
            let _finish = SetOnDrop(done_ref);
            let mut writer = Cache::open_at(&writer_path).unwrap();
            for round in 0..40u32 {
                let batch: Vec<(String, u32)> = (0..10)
                    .map(|i| (format!("Local\n/wt/{i}"), round * 10 + i))
                    .collect();
                let refs: Vec<(&str, &u32)> = batch.iter().map(|(k, v)| (k.as_str(), v)).collect();
                writer.put_many(Kind::Checkout, &refs).unwrap();
            }
        });
        for _ in 0..6 {
            let reader_path = path.clone();
            let done_ref = &done;
            scope.spawn(move || {
                let mut reads = 0usize;
                let deadline = std::time::Instant::now() + Duration::from_secs(30);
                while !done_ref.load(Ordering::Acquire) || reads < 10 {
                    assert!(
                        std::time::Instant::now() < deadline,
                        "concurrent cache reader timed out after {reads} reads"
                    );
                    let ro = Cache::open_read_only(&reader_path).unwrap().unwrap();
                    let rows = ro.get_all::<u32>(Kind::Checkout).unwrap();
                    assert_eq!(rows.len(), 200);
                    reads += 1;
                }
            });
        }
    });
}

#[test]
fn sync_kind_and_get_recent_enforce_removals_ttl_and_max_entries() {
    let dir = tempfile::tempdir().unwrap();
    let path = path_in(dir.path());
    let mut cache = Cache::open_at(&path).unwrap();

    // Seed an expired entry directly with an old timestamp and a separate kind that must stay.
    cache.put(Kind::Security, "keep", &1u32).unwrap();
    cache
        .connection
        .execute(
            "INSERT INTO entries (kind, key, value_json, saved_at) \
             VALUES ('checkout', 'old', '1', '2020-01-01T00:00:00.000Z')",
            [],
        )
        .unwrap();

    let recent = cache
        .get_recent::<u32>(Kind::Checkout, Duration::from_secs(60), 10)
        .unwrap();
    assert!(recent.is_empty(), "expired rows are excluded on read");

    cache
        .sync_kind(
            Kind::Checkout,
            &[("k1", &1u32), ("k2", &2u32), ("k3", &3u32), ("k4", &4u32)],
            &[],
            Duration::from_secs(3600),
            3,
        )
        .unwrap();
    let all = cache.get_all::<u32>(Kind::Checkout).unwrap();
    assert_eq!(all.len(), 3, "expired row and excess entries are pruned");
    assert!(all.iter().all(|(key, _)| key != "old"));

    cache
        .sync_kind::<u32>(Kind::Checkout, &[], &["k1"], Duration::from_secs(3600), 10)
        .unwrap();
    let remaining = cache
        .get_recent::<u32>(Kind::Checkout, Duration::from_secs(3600), 10)
        .unwrap();
    assert_eq!(remaining.len(), 2);
    assert!(remaining.iter().all(|(key, _)| key != "k1"));
    assert_eq!(
        cache
            .get::<u32>(Kind::Security, "keep")
            .unwrap()
            .unwrap()
            .value,
        1
    );
}
