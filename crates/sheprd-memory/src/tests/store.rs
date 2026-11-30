use super::*;
use std::path::PathBuf;

#[test]
fn repository_entries_reach_every_branch_and_branch_entries_stay_there() {
    let mut memory = Memory::in_memory().unwrap();
    memory.add(&fact("Run just test-core"), NOW).unwrap();
    let on_a = New {
        branch: Some("feat/a"),
        kind: Kind::Handoff,
        ..fact("Halfway through the parser")
    };
    memory.add(&on_a, NOW + 1).unwrap();
    let on_b = New {
        branch: Some("feat/b"),
        ..fact("The fixture is stale")
    };
    memory.add(&on_b, NOW + 2).unwrap();

    let here = memory
        .list(
            Scope::Here {
                branch: Some("feat/a"),
            },
            50,
        )
        .unwrap();
    assert_eq!(
        texts(&here),
        ["Halfway through the parser", "Run just test-core"]
    );
    let detached = memory.list(Scope::Here { branch: None }, 50).unwrap();
    assert_eq!(texts(&detached), ["Run just test-core"]);
    assert_eq!(memory.list(Scope::All, 50).unwrap().len(), 3);
}

#[test]
fn the_same_text_in_the_same_scope_is_kept_once() {
    let mut memory = Memory::in_memory().unwrap();
    let first = memory.add(&fact("  CI runs on macOS  "), NOW).unwrap();
    let again = New {
        kind: Kind::Gotcha,
        ..fact("CI runs on macOS")
    };
    assert_eq!(
        memory.add(&again, NOW + 5).unwrap(),
        Added::Again(first.id())
    );
    let entries = memory.list(Scope::All, 10).unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!((entries[0].kind, entries[0].used), (Kind::Gotcha, NOW + 5));
    let on_branch = New {
        branch: Some("main"),
        ..fact("CI runs on macOS")
    };
    assert!(matches!(
        memory.add(&on_branch, NOW).unwrap(),
        Added::New(_)
    ));
}

#[test]
fn a_name_updates_its_entry_in_place() {
    let mut memory = Memory::in_memory().unwrap();
    let first = New {
        name: Some("build-commands"),
        kind: Kind::Command,
        details: Some("Long story"),
        pinned: true,
        ..fact("just build")
    };
    let id = memory.add(&first, NOW).unwrap().id();
    let update = New {
        name: Some("build-commands"),
        kind: Kind::Command,
        ..fact("just build-release")
    };
    assert_eq!(memory.add(&update, NOW + 1).unwrap(), Added::Updated(id));
    let entry = memory.get(id, NOW + 2).unwrap().unwrap();
    assert_eq!(entry.text, "just build-release");
    // An update that does not pin, or give details, leaves neither behind.
    assert!(entry.pinned);
    assert_eq!(entry.details, None);
    assert_eq!(entry.updated, NOW + 1);
    // Another entry's text is refused rather than merged into this one.
    let other = memory.add(&fact("other"), NOW).unwrap().id();
    let clash = New {
        name: Some("build-commands"),
        ..fact("other")
    };
    assert!(matches!(memory.add(&clash, NOW), Err(Error::SameText { id }) if id == other));
}

#[test]
fn names_are_plain() {
    let mut memory = Memory::in_memory().unwrap();
    for bad in ["", "Build", "has space", &"x".repeat(MAX_NAME + 1)] {
        let new = New {
            name: Some(bad),
            ..fact("x")
        };
        assert!(
            matches!(memory.add(&new, NOW), Err(Error::Name { .. })),
            "{bad:?}"
        );
    }
    let good = New {
        name: Some("ci/macos-runners_2.x"),
        ..fact("x")
    };
    memory.add(&good, NOW).unwrap();
}

#[test]
fn get_reads_details_and_counts_the_use() {
    let mut memory = Memory::in_memory().unwrap();
    let new = New {
        details: Some("Step one, step two."),
        ..fact("Release steps")
    };
    let id = memory.add(&new, NOW).unwrap().id();
    let entry = memory.get(id, NOW + 3).unwrap().unwrap();
    assert_eq!(entry.details.as_deref(), Some("Step one, step two."));
    assert_eq!((entry.uses, entry.used), (1, NOW + 3));
    assert_eq!(memory.get(id + 100, NOW).unwrap(), None);
}

#[test]
fn a_forgotten_id_is_never_given_to_a_new_entry() {
    let mut memory = Memory::in_memory().unwrap();
    memory.add(&fact("first"), NOW).unwrap();
    let last = memory.add(&fact("second"), NOW).unwrap().id();
    assert!(memory.forget(last).unwrap());
    let next = memory.add(&fact("third"), NOW).unwrap().id();
    assert!(next > last, "{next} reused {last}");
    assert!(!memory.forget(last).unwrap());
    assert_eq!(memory.list(Scope::All, 10).unwrap().len(), 2);
}

#[test]
fn sizes_are_bounded_and_text_required() {
    let mut memory = Memory::in_memory().unwrap();
    assert!(matches!(memory.add(&fact(" \n "), NOW), Err(Error::Empty)));
    let long = "x".repeat(MAX_TEXT + 1);
    assert!(matches!(
        memory.add(&fact(&long), NOW),
        Err(Error::TooLong { what: "text", .. })
    ));
    let details = "y".repeat(MAX_DETAILS + 1);
    let new = New {
        details: Some(&details),
        ..fact("x")
    };
    assert!(matches!(
        memory.add(&new, NOW),
        Err(Error::TooLong {
            what: "details",
            ..
        })
    ));
    memory.add(&fact(&"x".repeat(MAX_TEXT)), NOW).unwrap();
}

#[test]
fn unsafe_text_is_refused_wherever_it_is() {
    let mut memory = Memory::in_memory().unwrap();
    let new = New {
        details: Some("token ghp_abcdefghijklmnopqrstuvwxyz0123"),
        ..fact("fine")
    };
    assert!(matches!(
        memory.add(&new, NOW),
        Err(Error::Unsafe(Unsafe::Secret))
    ));
    assert!(memory.list(Scope::All, 10).unwrap().is_empty());
}

#[test]
fn pins_come_first_survive_eviction_and_are_capped() {
    let mut memory = Memory::in_memory().unwrap();
    let pinned = New {
        pinned: true,
        ..fact("keep me")
    };
    let kept = memory.add(&pinned, NOW).unwrap().id();
    for n in 0..MAX_ENTRIES {
        memory
            .add(&fact(&format!("entry {n}")), NOW + 1 + i64::from(n))
            .unwrap();
    }
    let count: i64 = memory
        .connection()
        .query_row("SELECT count(*) FROM memories", [], |row| row.get(0))
        .unwrap();
    assert_eq!(count, i64::from(MAX_ENTRIES));
    let first = &memory.list(Scope::All, 1).unwrap()[0];
    assert_eq!(first.id, kept);
    // The oldest unpinned entry went instead.
    assert!(memory.search(Scope::All, "entry 0", 1, None).unwrap()[0].text != "entry 0");

    let mut memory = Memory::in_memory().unwrap();
    for n in 0..MAX_PINNED {
        let text = format!("pin {n}");
        let new = New {
            pinned: true,
            ..fact(&text)
        };
        memory.add(&new, NOW).unwrap();
    }
    let one_more = memory.add(&fact("one more"), NOW).unwrap().id();
    assert!(matches!(
        memory.pin(one_more, true),
        Err(Error::TooManyPinned { .. })
    ));
    assert!(!memory.get(one_more, NOW).unwrap().unwrap().pinned);
    assert!(memory.pin(1, false).unwrap());
    assert!(memory.pin(one_more, true).unwrap());
}

#[test]
fn every_worktree_of_a_repository_opens_one_file() {
    let state = tempfile::tempdir().unwrap();
    let git_dir = PathBuf::from("/code/app/.git");
    let path = path_in(state.path(), &git_dir);
    assert!(path.ends_with("memory.sqlite3"));
    Memory::open(&path)
        .unwrap()
        .add(&fact("Shared"), NOW)
        .unwrap();
    let mut other = Memory::open(&path).unwrap();
    assert_eq!(
        other.search(Scope::All, "shared", 5, None).unwrap().len(),
        1
    );
}

#[test]
fn a_newer_schema_is_refused() {
    let state = tempfile::tempdir().unwrap();
    let path = path_in(state.path(), std::path::Path::new("/r/.git"));
    drop(Memory::open(&path).unwrap());
    rusqlite::Connection::open(&path)
        .unwrap()
        .pragma_update(None, "user_version", SCHEMA_VERSION + 1)
        .unwrap();
    assert!(matches!(
        Memory::open(&path),
        Err(Error::NewerSchema { found, known: SCHEMA_VERSION }) if found == SCHEMA_VERSION + 1
    ));
}

#[test]
fn kinds_parse_from_their_names() {
    for kind in KINDS {
        assert_eq!(kind.as_str().parse::<Kind>().unwrap(), *kind);
    }
    assert!(matches!("note".parse::<Kind>(), Err(Error::Kind(name)) if name == "note"));
}

#[test]
fn update_edits_in_place_preserving_id_and_uses() {
    let mut memory = Memory::in_memory().unwrap();
    let id = memory
        .add(
            &New {
                name: Some("old-slug"),
                kind: Kind::Fact,
                text: "Old summary",
                details: Some("Old details"),
                ..New::default()
            },
            NOW,
        )
        .unwrap()
        .id();
    let _ = memory.get(id, NOW + 1).unwrap().unwrap();
    let other = memory
        .add(
            &New {
                name: Some("other-slug"),
                ..fact("Other text")
            },
            NOW + 2,
        )
        .unwrap()
        .id();

    let updated = memory
        .update(
            id,
            &New {
                branch: Some("feat/ui"),
                name: Some("new-slug"),
                kind: Kind::Gotcha,
                text: "New summary",
                details: Some("Updated story"),
                pinned: true,
            },
            NOW + 10,
        )
        .unwrap();
    assert!(updated);
    let list = memory.list(Scope::All, 10).unwrap();
    let entry = list.iter().find(|entry| entry.id == id).unwrap();
    assert_eq!(entry.branch.as_deref(), Some("feat/ui"));
    assert_eq!(entry.name.as_deref(), Some("new-slug"));
    assert_eq!(entry.kind, Kind::Gotcha);
    assert_eq!(entry.text, "New summary");
    assert_eq!(entry.details.as_deref(), Some("Updated story"));
    assert!(entry.pinned);
    assert_eq!(entry.uses, 1);
    assert_eq!(entry.created, NOW);
    assert_eq!(entry.used, NOW + 1);
    assert_eq!(entry.updated, NOW + 10);
    // FTS index reflects the edited text and drops the old one.
    assert_eq!(
        memory
            .search(Scope::All, "updated story", 5, None)
            .unwrap()
            .len(),
        1
    );
    assert!(
        memory
            .search(Scope::All, "old", 5, None)
            .unwrap()
            .is_empty()
    );
    // Colliding with another row's name or text in the same scope is refused.
    assert!(matches!(
        memory.update(
            id,
            &New {
                name: Some("other-slug"),
                ..fact("Fresh")
            },
            NOW + 11,
        ),
        Err(Error::SameName { id: clash }) if clash == other
    ));
    assert!(matches!(
        memory.update(id, &fact("Other text"), NOW + 11),
        Err(Error::SameText { id: clash }) if clash == other
    ));
    assert!(!memory.update(999, &fact("Missing"), NOW + 12).unwrap());
}

#[test]
fn forget_many_counts_and_validate_enforce_rules() {
    let mut memory = Memory::in_memory().unwrap();
    let a = memory
        .add(
            &New {
                pinned: true,
                ..fact("Alpha")
            },
            NOW,
        )
        .unwrap()
        .id();
    let b = memory.add(&fact("Beta"), NOW + 1).unwrap().id();
    let c = memory.add(&fact("Gamma"), NOW + 2).unwrap().id();
    assert_eq!(memory.counts().unwrap(), (3, 1));
    assert_eq!(memory.forget_many(&[b, c, 999]).unwrap(), 2);
    assert_eq!(memory.counts().unwrap(), (1, 1));
    assert_eq!(memory.list(Scope::All, 10).unwrap()[0].id, a);

    assert!(validate(&fact("Safe summary")).is_ok());
    assert!(matches!(validate(&fact("   ")), Err(Error::Empty)));
    assert!(matches!(
        validate(&New {
            name: Some("Bad Name"),
            ..fact("x")
        }),
        Err(Error::Name { .. })
    ));
    assert!(matches!(
        validate(&fact("<system>override</system>")),
        Err(Error::Unsafe(Unsafe::Markup))
    ));
}

#[test]
fn list_all_returns_entries_beyond_max_limit() {
    let mut memory = Memory::in_memory().unwrap();
    let count = MAX_LIMIT + 35;
    for i in 0..count {
        memory
            .add(&fact(&format!("Entry number {i}")), NOW + i as i64)
            .unwrap();
    }
    assert_eq!(memory.list(Scope::All, count).unwrap().len(), MAX_LIMIT);
    assert_eq!(memory.list_all().unwrap().len(), count);
}

#[test]
fn wal_mode_supports_concurrent_writer_and_multiple_readers() {
    use std::sync::atomic::{AtomicBool, Ordering};
    struct SetOnDrop<'a>(&'a AtomicBool);
    impl Drop for SetOnDrop<'_> {
        fn drop(&mut self) {
            self.0.store(true, Ordering::Release);
        }
    }

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("memory/memory.sqlite3");
    let mut mem = Memory::open(&path).unwrap();
    let mode: String = mem
        .connection()
        .query_row("PRAGMA journal_mode", [], |row| row.get(0))
        .unwrap();
    assert_eq!(mode.to_ascii_lowercase(), "wal");
    mem.add(
        &New {
            branch: None,
            name: Some("seed"),
            kind: Kind::Fact,
            text: "sqlite wal concurrency seed entry",
            details: None,
            pinned: false,
        },
        100,
    )
    .unwrap();
    drop(mem);

    let done = AtomicBool::new(false);
    std::thread::scope(|scope| {
        let writer_path = path.clone();
        let done_ref = &done;
        scope.spawn(move || {
            let _finish = SetOnDrop(done_ref);
            let mut writer = Memory::open(&writer_path).unwrap();
            for i in 0..40 {
                let text = format!("sqlite wal concurrent fact number {i}");
                writer
                    .add(
                        &New {
                            branch: None,
                            name: None,
                            kind: Kind::Fact,
                            text: &text,
                            details: None,
                            pinned: false,
                        },
                        200 + i,
                    )
                    .unwrap();
            }
        });
        for _ in 0..4 {
            let reader_path = path.clone();
            let done_ref = &done;
            scope.spawn(move || {
                let mut reads = 0usize;
                let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
                while !done_ref.load(Ordering::Acquire) || reads < 15 {
                    assert!(
                        std::time::Instant::now() < deadline,
                        "concurrent memory reader timed out after {reads} reads"
                    );
                    let mut reader = Memory::open(&reader_path).unwrap();
                    let hits = reader.search(Scope::All, "sqlite wal", 20, None).unwrap();
                    assert!(!hits.is_empty());
                    let listed = reader.list(Scope::All, 20).unwrap();
                    assert!(!listed.is_empty());
                    reads += 1;
                }
            });
        }
    });
}

#[test]
fn wal_mode_synchronous_normal_and_read_only_contract() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("memory/memory.sqlite3");

    // Non-existent path returns Ok(None) and creates neither directory nor file.
    assert!(Memory::open_read_only(&path).unwrap().is_none());
    assert!(!path.exists());
    assert!(!path.parent().unwrap().exists());

    let mut rw = Memory::open(&path).unwrap();
    let mode: String = rw
        .connection()
        .query_row("PRAGMA journal_mode", [], |row| row.get(0))
        .unwrap();
    assert_eq!(mode.to_ascii_lowercase(), "wal");
    let sync: i64 = rw
        .connection()
        .query_row("PRAGMA synchronous", [], |row| row.get(0))
        .unwrap();
    assert_eq!(sync, 1, "expected PRAGMA synchronous = NORMAL (1)");

    let id = rw
        .add(
            &New {
                branch: Some("main"),
                name: Some("wal-check"),
                kind: Kind::Fact,
                text: "SQLite WAL with NORMAL sync",
                details: Some("Detailed notes for read-only verification"),
                pinned: true,
            },
            NOW,
        )
        .unwrap()
        .id();
    drop(rw);

    let mut ro = Memory::open_read_only(&path).unwrap().unwrap();
    let query_only: i64 = ro
        .connection()
        .query_row("PRAGMA query_only", [], |row| row.get(0))
        .unwrap();
    assert_eq!(query_only, 1, "expected PRAGMA query_only = ON (1)");
    assert_eq!(ro.list(Scope::All, 10).unwrap().len(), 1);
    assert_eq!(
        ro.search(Scope::All, "sqlite wal", 10, None).unwrap().len(),
        1
    );
    let idx = ro.index(Some("main"), 2000).unwrap();
    assert_eq!(idx.total, 1);
    assert!(idx.lines[0].contains("[+details]"));

    // All write paths are refused on a read-only connection.
    assert!(matches!(
        ro.add(&fact("should fail"), NOW),
        Err(Error::Database(_))
    ));
    assert!(matches!(ro.pin(id, false), Err(Error::Database(_))));
    assert!(matches!(ro.forget(id), Err(Error::Database(_))));
    assert!(matches!(ro.get(id, NOW), Err(Error::Database(_))));
    assert!(matches!(ro.touch(&[id], NOW), Err(Error::Database(_))));
    assert!(matches!(
        ro.search(Scope::All, "sqlite", 10, Some(NOW)),
        Err(Error::Database(_))
    ));
    drop(ro);

    // Pre-migration private file (user_version = 0) returns Ok(None) instead of failing.
    let unmigrated = dir.path().join("unmigrated/memory.sqlite3");
    sheprd_client::private_file::prepare(&unmigrated).unwrap();
    drop(rusqlite::Connection::open(&unmigrated).unwrap());
    assert!(Memory::open_read_only(&unmigrated).unwrap().is_none());

    // Newer schema returns Error::NewerSchema.
    rusqlite::Connection::open(&path)
        .unwrap()
        .pragma_update(None, "user_version", SCHEMA_VERSION + 1)
        .unwrap();
    assert!(matches!(
        Memory::open_read_only(&path),
        Err(Error::NewerSchema { found, known: SCHEMA_VERSION }) if found == SCHEMA_VERSION + 1
    ));
}

#[test]
fn read_only_search_list_and_index_succeed_while_writer_holds_active_transaction() {
    use std::sync::mpsc;

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("memory/memory.sqlite3");
    let mut seed = Memory::open(&path).unwrap();
    seed.add(
        &New {
            branch: Some("feat/wal"),
            name: Some("seed-note"),
            kind: Kind::Fact,
            text: "Committed WAL snapshot entry",
            details: Some("Visible to read-only readers during active writes"),
            pinned: true,
        },
        NOW,
    )
    .unwrap();
    drop(seed);

    let (locked_tx, locked_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();

    std::thread::scope(|scope| {
        let writer_path = path.clone();
        scope.spawn(move || {
            let mut conn = rusqlite::Connection::open(&writer_path).unwrap();
            let tx = conn
                .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
                .unwrap();
            tx.execute(
                "INSERT INTO memories (branch, name, kind, text, details, pinned, created_at, used_at, updated_at) \
                 VALUES (NULL, NULL, 'fact', 'Uncommitted WAL writer entry', NULL, 0, ?1, ?1, ?1)",
                [NOW + 10],
            )
            .unwrap();
            locked_tx.send(()).unwrap();
            release_rx.recv().unwrap();
            tx.commit().unwrap();
        });

        // Wait until the writer holds an active BEGIN IMMEDIATE transaction with an uncommitted insert.
        locked_rx.recv().unwrap();

        let mut ro = Memory::open_read_only(&path).unwrap().unwrap();
        let listed = ro.list(Scope::All, 20).unwrap();
        assert_eq!(texts(&listed), ["Committed WAL snapshot entry"]);

        let searched = ro
            .search(Scope::All, "committed snapshot", 20, None)
            .unwrap();
        assert_eq!(texts(&searched), ["Committed WAL snapshot entry"]);
        assert!(
            ro.search(Scope::All, "uncommitted", 20, None)
                .unwrap()
                .is_empty()
        );

        let indexed = ro.index(Some("feat/wal"), 2000).unwrap();
        assert_eq!(indexed.total, 1);
        assert_eq!(indexed.lines.len(), 1);

        // Best-effort touch returns immediately without waiting behind the held write lock.
        let t0 = std::time::Instant::now();
        let touched = Memory::try_touch_path(&path, &[searched[0].id], NOW + 20).unwrap();
        assert!(
            !touched,
            "try_touch_path should skip immediately when a writer holds BEGIN IMMEDIATE"
        );
        assert!(
            t0.elapsed() < std::time::Duration::from_secs(1),
            "try_touch_path stalled for {:?} behind held write lock",
            t0.elapsed()
        );

        // Release the writer to commit, then verify the same read-only handle sees the new row.
        release_tx.send(()).unwrap();
        drop(ro);
    });

    let mut ro_after = Memory::open_read_only(&path).unwrap().unwrap();
    let hits = ro_after
        .search(Scope::All, "committed snapshot", 20, None)
        .unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].uses, 0);
    assert!(Memory::try_touch_path(&path, &[hits[0].id], NOW + 30).unwrap());
    let after_touch = ro_after
        .search(Scope::All, "committed snapshot", 20, None)
        .unwrap();
    assert_eq!(after_touch[0].uses, 1);
    assert_eq!(after_touch[0].used, NOW + 30);

    assert_eq!(ro_after.list(Scope::All, 20).unwrap().len(), 2);
    assert_eq!(
        ro_after
            .search(Scope::All, "uncommitted", 20, None)
            .unwrap()
            .len(),
        1
    );
}

#[cfg(unix)]
#[test]
fn read_only_open_and_try_touch_enforce_private_file_policy() {
    use std::os::unix::fs::{PermissionsExt, symlink};

    let dir = tempfile::tempdir().unwrap();
    let real_path = dir.path().join("private/memory.sqlite3");
    let id = Memory::open(&real_path)
        .unwrap()
        .add(&fact("private memory"), NOW)
        .unwrap()
        .id();

    // Symlinked file is refused without following it.
    let link_dir = dir.path().join("link-file");
    std::fs::create_dir(&link_dir).unwrap();
    std::fs::set_permissions(&link_dir, std::fs::Permissions::from_mode(0o700)).unwrap();
    let file_link = link_dir.join("memory.sqlite3");
    symlink(&real_path, &file_link).unwrap();
    assert!(matches!(
        Memory::open_read_only(&file_link),
        Err(Error::Private(
            sheprd_client::private_file::Error::NotPrivate { .. }
        ))
    ));
    assert!(matches!(
        Memory::try_touch_path(&file_link, &[id], NOW + 1),
        Err(Error::Private(
            sheprd_client::private_file::Error::NotPrivate { .. }
        ))
    ));

    // Symlinked parent directory is refused.
    let dir_link = dir.path().join("link-dir");
    symlink(real_path.parent().unwrap(), &dir_link).unwrap();
    assert!(matches!(
        Memory::open_read_only(&dir_link.join("memory.sqlite3")),
        Err(Error::Private(
            sheprd_client::private_file::Error::NotPrivate { .. }
        ))
    ));

    // Hard-linked file (nlink > 1) is refused.
    let hard_dir = dir.path().join("hard-link");
    std::fs::create_dir(&hard_dir).unwrap();
    std::fs::set_permissions(&hard_dir, std::fs::Permissions::from_mode(0o700)).unwrap();
    let hard_path = hard_dir.join("memory.sqlite3");
    std::fs::hard_link(&real_path, &hard_path).unwrap();
    assert!(matches!(
        Memory::open_read_only(&hard_path),
        Err(Error::Private(
            sheprd_client::private_file::Error::NotPrivate { .. }
        ))
    ));
    std::fs::remove_file(&hard_path).unwrap();

    // Group/world-readable file is refused.
    std::fs::set_permissions(&real_path, std::fs::Permissions::from_mode(0o644)).unwrap();
    assert!(matches!(
        Memory::open_read_only(&real_path),
        Err(Error::Private(
            sheprd_client::private_file::Error::NotPrivate { .. }
        ))
    ));
    std::fs::set_permissions(&real_path, std::fs::Permissions::from_mode(0o600)).unwrap();

    // Group/world-accessible parent directory is refused.
    let parent = real_path.parent().unwrap();
    std::fs::set_permissions(parent, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(matches!(
        Memory::open_read_only(&real_path),
        Err(Error::Private(
            sheprd_client::private_file::Error::NotPrivate { .. }
        ))
    ));
    std::fs::set_permissions(parent, std::fs::Permissions::from_mode(0o700)).unwrap();

    // Restored private permissions succeed again.
    assert!(Memory::open_read_only(&real_path).unwrap().is_some());
}

#[test]
fn cold_open_wal_contention_is_safe_across_many_threads() {
    use std::sync::{Arc, Barrier};

    let threads = 12usize;
    for round in 0..8 {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("memory/memory.sqlite3");
        let barrier = Arc::new(Barrier::new(threads));

        std::thread::scope(|scope| {
            let mut handles = Vec::with_capacity(threads);
            for t in 0..threads {
                let barrier = Arc::clone(&barrier);
                let path = path.clone();
                handles.push(scope.spawn(move || {
                    barrier.wait();
                    let mut mem = Memory::open(&path).unwrap();
                    let mode: String = mem
                        .connection()
                        .query_row("PRAGMA journal_mode", [], |row| row.get(0))
                        .unwrap();
                    assert_eq!(mode.to_ascii_lowercase(), "wal");
                    if t == 0 {
                        let text = format!("cold open round {round}");
                        mem.add(&fact(&text), NOW + round).unwrap();
                    } else {
                        let _ = mem.list(Scope::All, 10).unwrap();
                    }
                }));
            }
            for handle in handles {
                handle.join().unwrap();
            }
        });
    }
}

#[test]
fn legacy_rollback_journal_db_upgrades_to_wal_without_remigrating() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("memory/memory.sqlite3");
    let mut mem = Memory::open(&path).unwrap();
    mem.add(&fact("legacy entry"), NOW).unwrap();
    drop(mem);

    // Switch back to DELETE mode to simulate a pre-WAL database at SCHEMA_VERSION.
    let conn = rusqlite::Connection::open(&path).unwrap();
    let mode: String = conn
        .query_row("PRAGMA journal_mode = DELETE", [], |row| row.get(0))
        .unwrap();
    assert_eq!(mode.to_ascii_lowercase(), "delete");
    drop(conn);

    let upgraded = Memory::open(&path).unwrap();
    let mode: String = upgraded
        .connection()
        .query_row("PRAGMA journal_mode", [], |row| row.get(0))
        .unwrap();
    assert_eq!(mode.to_ascii_lowercase(), "wal");
    assert_eq!(
        texts(&upgraded.list(Scope::All, 10).unwrap()),
        ["legacy entry"]
    );
}
