use super::*;
use crate::cli::control::MemoryCommand;
use sheprd_memory::{Kind, Memory, New};
use std::{
    sync::{
        Arc, Barrier,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

#[test]
fn missing_database_reads_return_empty_without_creating_files() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("memory/memory.sqlite3");

    let listed = memory::run_at(
        &path,
        Some("main"),
        MemoryCommand::List {
            all: false,
            limit: 20,
        },
    )
    .unwrap();
    assert_eq!(listed.json["entries"], serde_json::json!([]));

    let indexed =
        memory::run_at(&path, Some("main"), MemoryCommand::Index { chars: 2000 }).unwrap();
    assert_eq!(indexed.json["total"], 0);

    let searched = memory::run_at(
        &path,
        Some("main"),
        MemoryCommand::Search {
            query: "wal".into(),
            all: false,
            limit: 20,
        },
    )
    .unwrap();
    assert_eq!(searched.json["entries"], serde_json::json!([]));

    assert!(memory::run_at(&path, Some("main"), MemoryCommand::Get { id: 1 }).is_err());
    assert!(!path.exists());
    assert!(!path.parent().unwrap().exists());
}

#[test]
fn search_command_marks_hits_used_and_never_stalls_behind_writers() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("memory/memory.sqlite3");
    let id = Memory::open(&path)
        .unwrap()
        .add(
            &New {
                branch: Some("main"),
                name: Some("wal-note"),
                kind: Kind::Fact,
                text: "WAL read-only search returns promptly",
                details: None,
                pinned: false,
            },
            100,
        )
        .unwrap()
        .id();

    // Uncontended search returns the hit and bumps uses via non-blocking try_touch_path.
    let output = memory::run_at(
        &path,
        Some("main"),
        MemoryCommand::Search {
            query: "promptly".into(),
            all: false,
            limit: 10,
        },
    )
    .unwrap();
    assert_eq!(output.json["entries"].as_array().unwrap().len(), 1);
    let after = Memory::open_read_only(&path)
        .unwrap()
        .unwrap()
        .list(sheprd_memory::Scope::All, 10)
        .unwrap();
    assert_eq!(after[0].id, id);
    assert_eq!(after[0].uses, 1);

    // Concurrent writers hammering the database never stall the complete CLI search command.
    struct StopOnDrop<'a>(&'a AtomicBool);
    impl Drop for StopOnDrop<'_> {
        fn drop(&mut self) {
            self.0.store(true, Ordering::Release);
        }
    }
    let stop = Arc::new(AtomicBool::new(false));
    let ready = Arc::new(Barrier::new(2));
    std::thread::scope(|scope| {
        let stop_w = Arc::clone(&stop);
        let ready_w = Arc::clone(&ready);
        let writer_path = path.clone();
        scope.spawn(move || {
            let mut writer = Memory::open(&writer_path).unwrap();
            ready_w.wait();
            let mut i = 0i64;
            while !stop_w.load(Ordering::Acquire) {
                let text = format!("concurrent writer entry {i}");
                let _ = writer.add(
                    &New {
                        branch: Some("main"),
                        name: None,
                        kind: Kind::Fact,
                        text: &text,
                        details: None,
                        pinned: false,
                    },
                    200 + i,
                );
                i += 1;
            }
        });

        let _stop_writer = StopOnDrop(&stop);
        ready.wait();
        for _ in 0..20 {
            let t0 = Instant::now();
            let res = memory::run_at(
                &path,
                Some("main"),
                MemoryCommand::Search {
                    query: "promptly".into(),
                    all: false,
                    limit: 10,
                },
            )
            .unwrap();
            assert_eq!(res.json["entries"].as_array().unwrap().len(), 1);
            assert!(
                t0.elapsed() < Duration::from_secs(1),
                "CLI memory search stalled for {:?}",
                t0.elapsed()
            );
        }
    });
}

#[cfg(unix)]
#[test]
fn cli_memory_reads_refuse_non_private_files_and_symlinks() {
    use std::os::unix::fs::{PermissionsExt, symlink};

    let dir = tempfile::tempdir().unwrap();
    let real = dir.path().join("private/memory.sqlite3");
    Memory::open(&real)
        .unwrap()
        .add(
            &New {
                text: "secret note",
                ..New::default()
            },
            100,
        )
        .unwrap();

    // Symlinked DB file is refused across all read commands.
    let link_dir = dir.path().join("linked");
    std::fs::create_dir(&link_dir).unwrap();
    std::fs::set_permissions(&link_dir, std::fs::Permissions::from_mode(0o700)).unwrap();
    let linked = link_dir.join("memory.sqlite3");
    symlink(&real, &linked).unwrap();

    for cmd in [
        MemoryCommand::List {
            all: true,
            limit: 10,
        },
        MemoryCommand::Index { chars: 1000 },
        MemoryCommand::Search {
            query: "secret".into(),
            all: true,
            limit: 10,
        },
        MemoryCommand::Get { id: 1 },
    ] {
        assert!(
            memory::run_at(&linked, Some("main"), cmd).is_err(),
            "expected symlinked DB to be refused"
        );
    }

    // Group/world-readable DB file is refused.
    std::fs::set_permissions(&real, std::fs::Permissions::from_mode(0o644)).unwrap();
    assert!(
        memory::run_at(
            &real,
            Some("main"),
            MemoryCommand::List {
                all: true,
                limit: 10,
            },
        )
        .is_err()
    );
    assert!(
        memory::run_at(
            &real,
            Some("main"),
            MemoryCommand::Search {
                query: "secret".into(),
                all: true,
                limit: 10,
            },
        )
        .is_err()
    );
}
