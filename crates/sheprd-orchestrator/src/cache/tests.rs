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
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    };
    let dir = tempfile::tempdir().unwrap();
    let path = path_in(dir.path());
    assert!(Cache::open_read_only(&path).unwrap().is_none());
    let mut cache = Cache::open_at(&path).unwrap();
    let items: Vec<(String, u32)> = (0..200).map(|i| (format!("Local\n/wt/{i}"), i)).collect();
    let refs: Vec<(&str, &u32)> = items.iter().map(|(k, v)| (k.as_str(), v)).collect();
    cache.put_many(Kind::Checkout, &refs).unwrap();

    let all = cache.get_all::<u32>(Kind::Checkout).unwrap();
    assert_eq!(all.len(), 200);

    let done = Arc::new(AtomicBool::new(false));
    std::thread::scope(|scope| {
        let writer_path = path.clone();
        let writer_done = done.clone();
        scope.spawn(move || {
            let mut writer = Cache::open_at(&writer_path).unwrap();
            for round in 0..40u32 {
                let batch: Vec<(String, u32)> = (0..10)
                    .map(|i| (format!("Local\n/wt/{i}"), round * 10 + i))
                    .collect();
                let refs: Vec<(&str, &u32)> = batch.iter().map(|(k, v)| (k.as_str(), v)).collect();
                writer.put_many(Kind::Checkout, &refs).unwrap();
            }
            writer_done.store(true, Ordering::Release);
        });
        for _ in 0..6 {
            let reader_path = path.clone();
            let reader_done = done.clone();
            scope.spawn(move || {
                let mut reads = 0usize;
                while !reader_done.load(Ordering::Acquire) || reads < 10 {
                    let ro = Cache::open_read_only(&reader_path).unwrap().unwrap();
                    let rows = ro.get_all::<u32>(Kind::Checkout).unwrap();
                    assert_eq!(rows.len(), 200);
                    reads += 1;
                }
            });
        }
    });
}
