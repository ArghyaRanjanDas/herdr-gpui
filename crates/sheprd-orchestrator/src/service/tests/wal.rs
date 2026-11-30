//! Worker WAL checkpoint scheduling regressions: retained WAL allocation does
//! not cause per-commit checkpoints, and reader-blocked checkpoints respect the
//! retry backoff.

use super::*;
use crate::{Checkpoint, Item, ItemKey, Provider, SourceKey, service::wal::WalMaintainer};
use rusqlite::{Connection, OpenFlags};

fn test_source() -> SourceKey {
    SourceKey {
        provider: Provider::Github,
        host: "github.com".into(),
        repository: "sheprd-labs/sheprd".into(),
    }
}

fn large_items(source: &SourceKey, round: usize, count: usize) -> Vec<Item> {
    let body = "x".repeat(4096);
    (0..count)
        .map(|i| Item {
            key: ItemKey {
                source: source.clone(),
                native_id: format!("{i}"),
            },
            identifier: format!("#{i}"),
            title: format!("Round {round} item {i}"),
            description: Some(body.clone()),
            acceptance: None,
            state: "open".into(),
            url: None,
            author: None,
            assignee: None,
            labels: Vec::new(),
            parent_id: None,
            blocked_by: Vec::new(),
            priority: None,
            created_at: None,
            updated_at: None,
            pull_request: None,
            activity: None,
        })
        .collect()
}

#[test]
fn retained_large_wal_does_not_repeat_checkpoint_on_every_commit() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("repo").join("state.sqlite3");
    let mut store = Store::open(&path).unwrap();
    let mut wal = WalMaintainer::default();
    wal.attach(&store);

    let source = test_source();
    let checkpoint = Checkpoint::default();

    // Grow the WAL past 3 MiB in a few commits until checkpoint_if_due fires once.
    let mut triggered = false;
    for round in 0..20 {
        store
            .replace_items(&source, &large_items(&source, round, 120), &checkpoint)
            .unwrap();
        wal.mark_dirty();
        if wal.checkpoint_if_due(Some(&store)) {
            triggered = true;
            break;
        }
    }
    assert!(
        triggered,
        "expected WAL growth past 3 MiB to trigger passive checkpoint"
    );

    // PASSIVE keeps the WAL file allocated >= 3 MiB on disk.
    let wal_file = store.wal_path().unwrap();
    assert!(std::fs::metadata(&wal_file).unwrap().len() >= 3 * 1024 * 1024);

    // Subsequent small commits reuse frame 0 without growing the WAL and must
    // not checkpoint on every commit.
    for round in 20..25 {
        store
            .replace_items(&source, &large_items(&source, round, 1), &checkpoint)
            .unwrap();
        wal.mark_dirty();
        assert!(
            !wal.checkpoint_if_due(Some(&store)),
            "retained WAL file size must not trigger a checkpoint on commit {round}"
        );
    }
}

#[test]
fn reader_blocked_checkpoint_respects_retry_backoff_even_when_wal_is_large() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("repo").join("state.sqlite3");
    let mut store = Store::open(&path).unwrap();
    let mut wal = WalMaintainer::default();
    wal.attach(&store);

    let source = test_source();
    let checkpoint = Checkpoint::default();
    store
        .replace_items(&source, &large_items(&source, 0, 1), &checkpoint)
        .unwrap();

    // Hold a read snapshot on frame 0 so PASSIVE cannot checkpoint new frames.
    let reader = Connection::open_with_flags(
        &path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .unwrap();
    reader
        .execute_batch("BEGIN DEFERRED; SELECT COUNT(*) FROM issues;")
        .unwrap();

    // Grow the WAL past 3 MiB so the first checkpoint runs and sees a blocked wrap.
    let mut first_checkpoint = false;
    for round in 1..20 {
        store
            .replace_items(&source, &large_items(&source, round, 120), &checkpoint)
            .unwrap();
        wal.mark_dirty();
        if wal.checkpoint_if_due(Some(&store)) {
            first_checkpoint = true;
            break;
        }
    }
    assert!(first_checkpoint);

    // Next 3 commits must obey the 4-commit backoff even though the WAL stays > 3 MiB.
    for round in 20..23 {
        store
            .replace_items(&source, &large_items(&source, round, 5), &checkpoint)
            .unwrap();
        wal.mark_dirty();
        assert!(
            !wal.checkpoint_if_due(Some(&store)),
            "blocked checkpoint bypassed retry backoff on commit {round}"
        );
    }

    // 4th commit retries the passive checkpoint.
    store
        .replace_items(&source, &large_items(&source, 23, 5), &checkpoint)
        .unwrap();
    wal.mark_dirty();
    assert!(wal.checkpoint_if_due(Some(&store)));

    reader.execute_batch("COMMIT;").unwrap();
}
