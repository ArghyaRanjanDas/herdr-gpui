//! Reproducible SQLite WAL concurrency and latency benchmark for `sheprd-orchestrator`.
//!
//! Run with:
//! `cargo run --locked --release -p sheprd-orchestrator --example wal_bench`

use chrono::{DateTime, Utc};
use rusqlite::Connection;
use sheprd_orchestrator::{
    Activity, Backend, CheckState, Checkpoint, HerdrSession, Item, ItemKey, Owner, Pane, PrStatus,
    Provider, PullRequest, Review, Run, RunState, SourceKey, Store, cache::Cache, model::Workspace,
    review::Check,
};
use std::{
    collections::HashMap,
    path::Path,
    sync::{
        Arc, Barrier, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

type BenchResult<T> = Result<T, Box<dyn std::error::Error + Send + Sync>>;

struct Stats {
    count: usize,
    errors: usize,
    total_elapsed: Duration,
    p50: Duration,
    p95: Duration,
    p99: Duration,
    max: Duration,
}

impl Stats {
    fn from_samples(mut samples: Vec<Duration>, errors: usize, total_elapsed: Duration) -> Self {
        samples.sort_unstable();
        let count = samples.len();
        let pct = |p: usize| -> Duration {
            if samples.is_empty() {
                return Duration::ZERO;
            }
            let idx = (samples.len() - 1) * p / 100;
            samples[idx]
        };
        Self {
            count,
            errors,
            total_elapsed,
            p50: pct(50),
            p95: pct(95),
            p99: pct(99),
            max: samples.last().copied().unwrap_or(Duration::ZERO),
        }
    }

    fn ops_per_sec(&self) -> f64 {
        let secs = self.total_elapsed.as_secs_f64();
        if secs <= 0.0 {
            0.0
        } else {
            self.count as f64 / secs
        }
    }

    fn print(&self, label: &str) {
        println!(
            "{label:<44} n={:<5} err={:<4} p50={:>7.3}ms  p95={:>7.3}ms  p99={:>7.3}ms  max={:>7.3}ms  ops/s={:>8.1}",
            self.count,
            self.errors,
            self.p50.as_secs_f64() * 1000.0,
            self.p95.as_secs_f64() * 1000.0,
            self.p99.as_secs_f64() * 1000.0,
            self.max.as_secs_f64() * 1000.0,
            self.ops_per_sec(),
        );
    }
}

fn github_source() -> SourceKey {
    SourceKey {
        provider: Provider::Github,
        host: "github.com".into(),
        repository: "sheprd-labs/sheprd".into(),
    }
}

fn beads_source() -> SourceKey {
    SourceKey {
        provider: Provider::Beads,
        host: "local".into(),
        repository: "/Users/bench/src/herdr-gpui".into(),
    }
}

fn sample_time() -> DateTime<Utc> {
    DateTime::from_timestamp(1_791_500_000, 0).unwrap_or_else(Utc::now)
}

fn make_items(source: &SourceKey, count: usize, round: usize) -> Vec<Item> {
    let ts = sample_time();
    (0..count)
        .map(|i| {
            let is_pr = i % 3 == 0;
            Item {
                key: ItemKey {
                    source: source.clone(),
                    native_id: if is_pr {
                        format!("pr/{i}")
                    } else {
                        format!("{i}")
                    },
                },
                identifier: format!("#{i}"),
                title: format!("Realistic orchestrator issue #{i} (sync round {round})"),
                description: Some(format!(
                    "Detailed description for item #{i} in round {round}. \
                     Contains context, acceptance notes, and reproduction steps."
                )),
                acceptance: Some("All regression tests pass cleanly.".into()),
                state: "open".into(),
                url: Some(format!("https://github.com/sheprd-labs/sheprd/issues/{i}")),
                author: Some("penso".into()),
                assignee: Some("ada".into()),
                labels: vec!["perf".into(), "sqlite".into(), "orchestrator".into()],
                parent_id: (i > 0 && i % 5 == 0).then(|| format!("{}", i - 1)),
                blocked_by: if i % 7 == 0 {
                    vec![format!("#{}", i + 1)]
                } else {
                    Vec::new()
                },
                priority: Some((i % 4) as i64),
                created_at: Some(ts),
                updated_at: Some(ts),
                pull_request: is_pr.then(|| PullRequest {
                    number: i as u64,
                    additions: Some(120 + i as u64),
                    deletions: Some(35),
                    base_ref: "main".into(),
                    head_ref: format!("feat/item-{i}"),
                    base_sha: "a".repeat(40),
                    head_sha: "b".repeat(40),
                    head_repository: Some("sheprd-labs/sheprd".into()),
                }),
                activity: Some(Activity {
                    comments: Some((i % 12) as u64),
                    review_comments: is_pr.then_some(3),
                    commits: is_pr.then_some(4),
                }),
            }
        })
        .collect()
}

fn make_run(id: &str, item_num: usize, state: RunState) -> Run {
    let ts = sample_time();
    Run {
        id: id.into(),
        item_key: format!("github:github.com:sheprd-labs/sheprd:{item_num}"),
        workspace: Some(Workspace {
            backend: Backend::Herdr,
            id: format!("w{item_num}"),
            host: None,
            path: Some(format!("/Users/bench/.herdr/worktrees/app/item-{item_num}").into()),
            branch: format!("feat/item-{item_num}"),
        }),
        agent: "claude".into(),
        model: Some("claude-sonnet".into()),
        state,
        message: Some("Working through WAL concurrency verification".into()),
        session_id: Some(format!("session-{id}")),
        started_at: ts,
        updated_at: ts,
        owner: Owner::Sheprd,
    }
}

fn make_session(run_id: &str, round: usize) -> HerdrSession {
    HerdrSession {
        checkout_token: Some(format!("tok-{run_id}-{round}")),
        adopted: None,
        target: None,
        run_id: run_id.into(),
        host: None,
        session: None,
        pane: Pane::Herdr2 {
            terminal: format!("term-{run_id}-{round}"),
        },
        agent_name: format!("agent-{run_id}"),
        updated_at: sample_time(),
    }
}

fn make_pr_statuses(count: usize) -> HashMap<u64, PrStatus> {
    (0..count)
        .map(|i| {
            (
                i as u64,
                PrStatus {
                    review: Some(Review::Approved),
                    requested: vec!["reviewer-a".into()],
                    checks: vec![
                        Check {
                            name: "linux-ci".into(),
                            state: CheckState::Passed,
                        },
                        Check {
                            name: "macos-ci".into(),
                            state: CheckState::Passed,
                        },
                    ],
                    merge: sheprd_github::pull_request::MergeState::Clean,
                },
            )
        })
        .collect()
}

fn seed_realistic_db(path: &Path) -> BenchResult<()> {
    let mut store = Store::open(path)?;
    let gh = github_source();
    let bd = beads_source();
    store.replace_items(&gh, &make_items(&gh, 120, 0), &Checkpoint::default())?;
    store.replace_items(&bd, &make_items(&bd, 30, 0), &Checkpoint::default())?;
    for i in 0..40 {
        let id = format!("seed-run-{i}");
        store.save_run(
            &make_run(&id, i, RunState::Running),
            Some(&make_session(&id, 0)),
        )?;
    }
    store.replace_pr_statuses("sheprd-labs/sheprd", &make_pr_statuses(30))?;
    drop(store);

    // Seed realistic agent-launcher event rows in the shared `events` table.
    let conn = Connection::open(path)?;
    conn.busy_timeout(Duration::from_secs(5))?;
    let tx = conn.unchecked_transaction()?;
    for i in 0..200 {
        tx.execute(
            "INSERT INTO events (run_id, sequence, timestamp, payload_json) \
             VALUES (?1, ?2, ?3, ?4)",
            rusqlite::params![
                format!("seed-run-{}", i % 40),
                i as i64,
                "2026-10-08T06:12:47+00:00",
                r#"{"kind":"status","detail":"step completed"}"#,
            ],
        )?;
    }
    tx.commit()?;
    Ok(())
}

fn journal_mode(path: &Path) -> BenchResult<String> {
    let conn = Connection::open(path)?;
    let mode: String = conn.pragma_query_value(None, "journal_mode", |row| row.get(0))?;
    Ok(mode)
}

fn bench_writes() -> BenchResult<()> {
    println!("\n=== 1. Write Latency & Throughput (disk-backed temp DB) ===");
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("repo").join("state.sqlite3");
    seed_realistic_db(&path)?;
    let mut store = Store::open(&path)?;
    let gh = github_source();
    let checkpoint = Checkpoint {
        last_full_at: Some(sample_time()),
        ..Checkpoint::default()
    };

    // replace_items (120 items x 60 commits)
    let mut samples = Vec::with_capacity(60);
    let wall = Instant::now();
    for round in 1..=60 {
        let items = make_items(&gh, 120, round);
        let t0 = Instant::now();
        store.replace_items(&gh, &items, &checkpoint)?;
        samples.push(t0.elapsed());
    }
    Stats::from_samples(samples, 0, wall.elapsed()).print("replace_items (120 items)");

    // save_run + session insert (200 commits)
    let mut samples = Vec::with_capacity(200);
    let wall = Instant::now();
    for i in 0..200 {
        let id = format!("bench-run-{i}");
        let run = make_run(&id, i % 120, RunState::Running);
        let sess = make_session(&id, i);
        let t0 = Instant::now();
        store.save_run(&run, Some(&sess))?;
        samples.push(t0.elapsed());
    }
    Stats::from_samples(samples, 0, wall.elapsed()).print("save_run + session (insert)");

    // update_run + session update (200 commits)
    let mut samples = Vec::with_capacity(200);
    let wall = Instant::now();
    for i in 0..200 {
        let id = format!("bench-run-{}", i % 40);
        let run = make_run(&id, i % 120, RunState::NeedsInput);
        let sess = make_session(&id, i + 1);
        let t0 = Instant::now();
        store.update_run(&run, Some(&sess))?;
        samples.push(t0.elapsed());
    }
    Stats::from_samples(samples, 0, wall.elapsed()).print("update_run + session (update)");

    // replace_pr_statuses (30 PRs x 200 commits)
    let statuses = make_pr_statuses(30);
    let mut samples = Vec::with_capacity(200);
    let wall = Instant::now();
    for _ in 0..200 {
        let t0 = Instant::now();
        store.replace_pr_statuses("sheprd-labs/sheprd", &statuses)?;
        samples.push(t0.elapsed());
    }
    Stats::from_samples(samples, 0, wall.elapsed()).print("replace_pr_statuses (30 PRs)");

    Ok(())
}

fn bench_concurrent_reads_during_writes(label: &str, via_import: bool) -> BenchResult<()> {
    println!("\n=== 2. Concurrent Reads During Active Writes ({label}) ===");
    let dir = tempfile::tempdir()?;
    let path = if via_import {
        let legacy = dir.path().join("legacy").join("state.sqlite3");
        seed_realistic_db(&legacy)?;
        let imported = dir.path().join("imported").join("state.sqlite3");
        Store::import(&legacy, &imported)?;
        // Open once as the app does after import.
        drop(Store::open(&imported)?);
        imported
    } else {
        let db = dir.path().join("repo").join("state.sqlite3");
        seed_realistic_db(&db)?;
        db
    };

    println!("  journal_mode after open: {}", journal_mode(&path)?);

    // 2a: open_read_only + data_version + items + runs + sessions per iteration
    let done = Arc::new(AtomicBool::new(false));
    let writer_samples = Arc::new(Mutex::new(Vec::<Duration>::new()));
    let writer_errors = Arc::new(AtomicUsize::new(0));
    let writer_open_error = Arc::new(Mutex::new(None::<String>));
    let reader_open_samples = Arc::new(Mutex::new(Vec::<Duration>::new()));
    let reader_open_errors = Arc::new(AtomicUsize::new(0));
    let reader_steady_samples = Arc::new(Mutex::new(Vec::<Duration>::new()));
    let reader_steady_errors = Arc::new(AtomicUsize::new(0));

    let wall = Instant::now();
    std::thread::scope(|scope| {
        let writer_path = path.clone();
        let done_w = done.clone();
        let ws = writer_samples.clone();
        let we = writer_errors.clone();
        let woe = writer_open_error.clone();
        scope.spawn(move || {
            let mut local = Vec::with_capacity(160);
            match Store::open(&writer_path) {
                Ok(mut writer) => {
                    let gh = github_source();
                    let cp = Checkpoint::default();
                    for round in 0..80 {
                        let items = make_items(&gh, 100, round);
                        let t0 = Instant::now();
                        match writer.replace_items(&gh, &items, &cp) {
                            Ok(()) => local.push(t0.elapsed()),
                            Err(_) => {
                                we.fetch_add(1, Ordering::Relaxed);
                            }
                        }

                        let id = format!("conc-run-{}", round % 20);
                        let run = make_run(&id, round % 100, RunState::Running);
                        let sess = make_session(&id, round);
                        let t1 = Instant::now();
                        match writer.save_run(&run, Some(&sess)) {
                            Ok(()) => local.push(t1.elapsed()),
                            Err(_) => {
                                we.fetch_add(1, Ordering::Relaxed);
                            }
                        }
                    }
                }
                Err(error) => {
                    we.fetch_add(1, Ordering::Relaxed);
                    if let Ok(mut guard) = woe.lock() {
                        *guard = Some(format!("writer failed to open database: {error}"));
                    }
                }
            }
            done_w.store(true, Ordering::Release);
            if let Ok(mut guard) = ws.lock() {
                *guard = local;
            }
        });

        // 2 threads: open_read_only + full read on every iteration
        for _ in 0..2 {
            let rpath = path.clone();
            let done_r = done.clone();
            let rs = reader_open_samples.clone();
            let re = reader_open_errors.clone();
            scope.spawn(move || {
                let mut local = Vec::new();
                while !done_r.load(Ordering::Acquire) {
                    let t0 = Instant::now();
                    let res = (|| -> BenchResult<()> {
                        let Some(ro) = Store::open_read_only(&rpath)? else {
                            return Err("open_read_only returned None".into());
                        };
                        let _ = ro.data_version()?;
                        let _ = ro.items()?;
                        let _ = ro.runs()?;
                        let _ = ro.sessions()?;
                        Ok(())
                    })();
                    match res {
                        Ok(()) => local.push(t0.elapsed()),
                        Err(_) => {
                            re.fetch_add(1, Ordering::Relaxed);
                        }
                    }
                }
                if let Ok(mut guard) = rs.lock() {
                    guard.extend(local);
                }
            });
        }

        // 2 threads: persistent read_only handle polling data_version + items + runs + sessions
        for _ in 0..2 {
            let rpath = path.clone();
            let done_r = done.clone();
            let rs = reader_steady_samples.clone();
            let re = reader_steady_errors.clone();
            scope.spawn(move || {
                let mut local = Vec::new();
                let ro = match Store::open_read_only(&rpath) {
                    Ok(Some(ro)) => ro,
                    _ => {
                        re.fetch_add(1, Ordering::Relaxed);
                        return;
                    }
                };
                while !done_r.load(Ordering::Acquire) {
                    let t0 = Instant::now();
                    let res = (|| -> BenchResult<()> {
                        let _ = ro.data_version()?;
                        let _ = ro.items()?;
                        let _ = ro.runs()?;
                        let _ = ro.sessions()?;
                        Ok(())
                    })();
                    match res {
                        Ok(()) => local.push(t0.elapsed()),
                        Err(_) => {
                            re.fetch_add(1, Ordering::Relaxed);
                        }
                    }
                }
                if let Ok(mut guard) = rs.lock() {
                    guard.extend(local);
                }
            });
        }
    });
    let elapsed = wall.elapsed();

    let ws = writer_samples.lock().map(|g| g.clone()).unwrap_or_default();
    let ros = reader_open_samples
        .lock()
        .map(|g| g.clone())
        .unwrap_or_default();
    let rss = reader_steady_samples
        .lock()
        .map(|g| g.clone())
        .unwrap_or_default();

    if let Ok(mut guard) = writer_open_error.lock()
        && let Some(error) = guard.take()
    {
        return Err(error.into());
    }

    Stats::from_samples(ws, writer_errors.load(Ordering::Relaxed), elapsed)
        .print("writer (replace_items + save_run)");
    Stats::from_samples(ros, reader_open_errors.load(Ordering::Relaxed), elapsed)
        .print("reader (open_read_only + full read)");
    Stats::from_samples(rss, reader_steady_errors.load(Ordering::Relaxed), elapsed)
        .print("reader (steady handle + full read)");

    Ok(())
}

fn bench_cold_open_wal() -> BenchResult<()> {
    println!("\n=== 3. Multi-Connection Cold-Open WAL Race ===");
    let rounds = 25usize;
    let threads = 8usize;

    // Store::open cold-open race
    let mut all_samples = Vec::with_capacity(rounds * threads);
    let mut total_errors = 0usize;
    let wall = Instant::now();
    for round in 0..rounds {
        let dir = tempfile::tempdir()?;
        let path = dir
            .path()
            .join(format!("cold-{round}"))
            .join("state.sqlite3");
        let barrier = Arc::new(Barrier::new(threads));
        let samples = Arc::new(Mutex::new(Vec::<Duration>::new()));
        let errors = Arc::new(AtomicUsize::new(0));
        std::thread::scope(|scope| {
            for _ in 0..threads {
                let p = path.clone();
                let b = barrier.clone();
                let s = samples.clone();
                let e = errors.clone();
                scope.spawn(move || {
                    b.wait();
                    let t0 = Instant::now();
                    match Store::open(&p) {
                        Ok(store) => {
                            let elapsed = t0.elapsed();
                            let _ = store.data_version();
                            if let Ok(mut g) = s.lock() {
                                g.push(elapsed);
                            }
                        }
                        Err(_) => {
                            e.fetch_add(1, Ordering::Relaxed);
                        }
                    }
                });
            }
        });
        total_errors += errors.load(Ordering::Relaxed);
        if let Ok(g) = samples.lock() {
            all_samples.extend(g.iter().copied());
        }
    }
    Stats::from_samples(all_samples, total_errors, wall.elapsed())
        .print("Store::open cold-open (25x8 threads)");

    // Cache::open_at cold-open race
    let mut all_samples = Vec::with_capacity(rounds * threads);
    let mut total_errors = 0usize;
    let wall = Instant::now();
    for round in 0..rounds {
        let dir = tempfile::tempdir()?;
        let path = dir
            .path()
            .join(format!("cache-{round}"))
            .join("cache.sqlite3");
        let barrier = Arc::new(Barrier::new(threads));
        let samples = Arc::new(Mutex::new(Vec::<Duration>::new()));
        let errors = Arc::new(AtomicUsize::new(0));
        std::thread::scope(|scope| {
            for _ in 0..threads {
                let p = path.clone();
                let b = barrier.clone();
                let s = samples.clone();
                let e = errors.clone();
                scope.spawn(move || {
                    b.wait();
                    let t0 = Instant::now();
                    match Cache::open_at(&p) {
                        Ok(_cache) => {
                            let elapsed = t0.elapsed();
                            if let Ok(mut g) = s.lock() {
                                g.push(elapsed);
                            }
                        }
                        Err(_) => {
                            e.fetch_add(1, Ordering::Relaxed);
                        }
                    }
                });
            }
        });
        total_errors += errors.load(Ordering::Relaxed);
        if let Ok(g) = samples.lock() {
            all_samples.extend(g.iter().copied());
        }
    }
    Stats::from_samples(all_samples, total_errors, wall.elapsed())
        .print("Cache::open_at cold-open (25x8 threads)");

    Ok(())
}

fn bench_warm_open() -> BenchResult<()> {
    println!("\n=== 4. Warm Open Latency (already-migrated DB, 500 opens) ===");
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("repo").join("state.sqlite3");
    seed_realistic_db(&path)?;

    let mut rw_samples = Vec::with_capacity(500);
    let wall = Instant::now();
    for _ in 0..500 {
        let t0 = Instant::now();
        let store = Store::open(&path)?;
        rw_samples.push(t0.elapsed());
        drop(store);
    }
    Stats::from_samples(rw_samples, 0, wall.elapsed()).print("Store::open (warm, read-write)");

    let mut ro_samples = Vec::with_capacity(500);
    let wall = Instant::now();
    for _ in 0..500 {
        let t0 = Instant::now();
        let store = Store::open_read_only(&path)?;
        ro_samples.push(t0.elapsed());
        drop(store);
    }
    Stats::from_samples(ro_samples, 0, wall.elapsed()).print("Store::open_read_only (warm)");

    Ok(())
}

fn main() -> BenchResult<()> {
    println!("sheprd-orchestrator SQLite WAL Concurrency Benchmark");
    bench_writes()?;
    bench_concurrent_reads_during_writes("fresh WAL DB", false)?;
    bench_concurrent_reads_during_writes("after Store::import", true)?;
    bench_cold_open_wal()?;
    bench_warm_open()?;
    Ok(())
}
