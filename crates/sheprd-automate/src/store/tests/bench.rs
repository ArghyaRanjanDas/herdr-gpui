use super::*;
use sheprd_automation::report::{
    Reason, RunState, ScriptCaps, StepState, Terminals, Tokens, TriggerStatus,
};
use std::{
    sync::{
        Arc, Barrier,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

const DAY: i64 = 1_700_000_000;
const SEED_REPOS: usize = 5;
const SEED_SCRIPTS: usize = 15;
const SEED_RUNS: usize = 200;
const STEPS_PER_RUN: u32 = 4;
const ACTIVE_POOL: usize = 16;
const READER_THREADS: usize = 4;
const READER_ITERATIONS: usize = 400;
const WRITER_BURST_DURATION: Duration = Duration::from_secs(1);
const COLD_OPEN_ROUNDS: usize = 30;
const COLD_OPEN_THREADS: usize = 8;

struct Stats {
    count: usize,
    errors: usize,
    busy_errors: usize,
    p50_us: u64,
    p95_us: u64,
    p99_us: u64,
    max_us: u64,
}

fn summarize(mut samples_us: Vec<u64>, errors: usize, busy_errors: usize) -> Stats {
    samples_us.sort_unstable();
    let percentile = |p: usize| -> u64 {
        if samples_us.is_empty() {
            return 0;
        }
        let idx = (samples_us.len() - 1) * p / 100;
        samples_us[idx]
    };
    Stats {
        count: samples_us.len(),
        errors,
        busy_errors,
        p50_us: percentile(50),
        p95_us: percentile(95),
        p99_us: percentile(99),
        max_us: samples_us.last().copied().unwrap_or(0),
    }
}

fn is_busy_error(error: &crate::Error) -> bool {
    matches!(
        error,
        crate::Error::Store(sql_err)
            if matches!(
                sql_err.sqlite_error_code(),
                Some(rusqlite::ErrorCode::DatabaseBusy | rusqlite::ErrorCode::DatabaseLocked)
            )
    )
}

fn seed_realistic_db(path: &Path) -> (Vec<i64>, Vec<(i64, String)>) {
    let store = Store::open(path).unwrap();
    store.beat(4242, "0.1.0", DAY - 3600, DAY).unwrap();

    for i in 0..SEED_REPOS {
        store
            .add_repo(&format!("/work/repo-{i}"), DAY - 86_400)
            .unwrap();
    }

    let mut script_paths = Vec::with_capacity(SEED_SCRIPTS);
    for i in 0..SEED_SCRIPTS {
        let repo = format!("/work/repo-{}", i % SEED_REPOS);
        let script_path = format!("{repo}/.herdr/automations/script-{i:02}.luau");
        let hash = format!("hash-{i:02}-0123456789abcdef");
        store
            .put_script(&ScriptRow {
                path: script_path.clone(),
                name: format!("script-{i:02}"),
                repo: Some(repo),
                hash: hash.clone(),
                error: None,
                plan: Some(format!("script-{i:02}\n  1. pull main\n  2. sh `just ci`")),
                triggers: vec![TriggerStatus {
                    index: 0,
                    name: Some("nightly".to_owned()),
                    schedule: "at 03:00".to_owned(),
                    zone: "UTC".to_owned(),
                    next: Some(DAY + 3_600),
                }],
                caps: Some(ScriptCaps {
                    agents_per_run: 2,
                    tokens_per_day: 2_000_000,
                    wall_time_seconds: 3_600,
                }),
                seen_at: DAY,
            })
            .unwrap();
        store
            .approve(&script_path, &hash, "terminal", DAY - 100)
            .unwrap();
        store.set_switch(&script_path, &Switch::default()).unwrap();
        store
            .set_cursor(&script_path, 0, DAY - 10, Some(DAY - 3_600))
            .unwrap();
        script_paths.push(script_path);
    }

    let mut run_ids = Vec::with_capacity(SEED_RUNS);
    for i in 0..SEED_RUNS {
        let script_path = &script_paths[i % SEED_SCRIPTS];
        let started = DAY - i64::try_from((SEED_RUNS - i) * 60).unwrap();
        let run_id = store
            .start_run(&NewRun {
                path: script_path.clone(),
                name: format!("script-{:02}", i % SEED_SCRIPTS),
                trigger: 0,
                trigger_name: Some("nightly".to_owned()),
                reason: Reason::Schedule,
                scheduled: Some(started),
                hash: format!("hash-{:02}-0123456789abcdef", i % SEED_SCRIPTS),
                started_at: started,
            })
            .unwrap()
            .unwrap();
        for pos in 1..=STEPS_PER_RUN {
            store
                .start_step(
                    run_id,
                    pos,
                    "sh",
                    &format!("step {pos}"),
                    started + i64::from(pos),
                )
                .unwrap();
            store
                .finish_step(
                    run_id,
                    pos,
                    &StepRow {
                        run: run_id,
                        position: pos,
                        kind: "sh".to_owned(),
                        summary: format!("step {pos}"),
                        started_at: started + i64::from(pos),
                        finished_at: Some(started + i64::from(pos) + 5),
                        state: StepState::Succeeded,
                        exit: Some(0),
                        log_tail: "ok: completed cleanly\n".repeat(4),
                        worktree: Some(format!("/work/wt-{run_id}")),
                        pane: Some(format!("p-{run_id}-{pos}")),
                        cpu_ms: Some(1_200),
                        peak_memory: Some(128_000_000),
                        terminals: Terminals::HerdrCore,
                    },
                    started + i64::from(pos) + 5,
                )
                .unwrap();
        }
        if i % 2 == 0 {
            let agent = AgentRow {
                run: run_id,
                position: 4,
                path: script_path.clone(),
                harness: "claude".to_owned(),
                pane: format!("t-{run_id}"),
                cwd: format!("/work/wt-{run_id}"),
                started_at: started + 4,
                done_at: Some(started + 50),
                tokens: Some(Tokens {
                    input: 12_000,
                    output: 3_500,
                    cache_read: 40_000,
                    cache_write: 4_000,
                }),
                cpu_ms: Some(4_500),
                peak_memory: Some(256_000_000),
                sampled_at: Some(started + 50),
                terminals: Terminals::HerdrCore,
                ..AgentRow::default()
            };
            store.add_agent(&agent).unwrap();
            store.sample_agent(&agent, DAY).unwrap();
        }
        store
            .finish_run(run_id, RunState::Completed, None, started + 55)
            .unwrap();
        store
            .record_dispatch(
                script_path,
                "pr_agents",
                &format!("pr:{i}"),
                &format!("fp-{i}"),
                Some(&format!("t-{run_id}")),
                started,
            )
            .unwrap();
        run_ids.push(run_id);
    }

    let mut active = Vec::with_capacity(ACTIVE_POOL);
    for i in 0..ACTIVE_POOL {
        let script_path = script_paths[i % SEED_SCRIPTS].clone();
        let run_id = store
            .start_run(&NewRun {
                path: script_path.clone(),
                name: format!("script-{:02}", i % SEED_SCRIPTS),
                trigger: 0,
                trigger_name: Some("nightly".to_owned()),
                reason: Reason::Manual,
                scheduled: None,
                hash: format!("hash-{:02}-0123456789abcdef", i % SEED_SCRIPTS),
                started_at: DAY,
            })
            .unwrap()
            .unwrap();
        store
            .add_agent(&AgentRow {
                run: run_id,
                position: 1,
                path: script_path.clone(),
                harness: "claude".to_owned(),
                pane: format!("t-live-{i}"),
                cwd: format!("/work/wt-live-{i}"),
                started_at: DAY,
                terminals: Terminals::HerdrCore,
                ..AgentRow::default()
            })
            .unwrap();
        active.push((run_id, script_path));
    }

    (run_ids, active)
}

fn open_cli_reader(path: &Path) -> Result<Store> {
    Store::open_for_read(path)
}

fn run_daemon_write_cycle(
    store: &Store,
    active: &[(i64, String)],
    seq: i64,
    latencies: &mut Vec<u64>,
    commits: &AtomicU64,
    errors: &mut usize,
    busy_errors: &mut usize,
) {
    let now = DAY + seq;
    let idx = usize::try_from(seq).unwrap() % active.len();
    let (run_id, ref script) = active[idx];

    let mut record = |t0: Instant, res: Result<()>| match res {
        Ok(()) => {
            latencies.push(u64::try_from(t0.elapsed().as_micros()).unwrap_or(u64::MAX));
            commits.fetch_add(1, Ordering::Relaxed);
        }
        Err(err) => {
            *errors += 1;
            if is_busy_error(&err) {
                *busy_errors += 1;
            }
        }
    };

    record(Instant::now(), store.beat(4242, "0.1.0", DAY - 3600, now));
    record(Instant::now(), store.take_requests(now).map(|_| ()));
    record(
        Instant::now(),
        store.start_step(run_id, 1, "agent", "agent step", now),
    );
    record(
        Instant::now(),
        store.finish_step(
            run_id,
            1,
            &StepRow {
                run: run_id,
                position: 1,
                kind: "agent".to_owned(),
                summary: "agent step".to_owned(),
                started_at: now,
                finished_at: Some(now + 1),
                state: StepState::Succeeded,
                exit: Some(0),
                log_tail: "ok\n".to_owned(),
                worktree: Some("/work/wt".to_owned()),
                pane: Some(format!("t-live-{idx}")),
                cpu_ms: Some(1_000),
                peak_memory: Some(128_000_000),
                terminals: Terminals::HerdrCore,
            },
            now + 1,
        ),
    );
    let sample = AgentRow {
        run: run_id,
        position: 1,
        path: script.clone(),
        harness: "claude".to_owned(),
        pane: format!("t-live-{idx}"),
        cwd: format!("/work/wt-live-{idx}"),
        started_at: DAY,
        tokens: Some(Tokens {
            input: 5_000 + u64::try_from(seq).unwrap_or(0),
            output: 1_500,
            cache_read: 10_000,
            cache_write: 1_000,
        }),
        sampled_at: Some(now),
        terminals: Terminals::HerdrCore,
        ..AgentRow::default()
    };
    record(Instant::now(), store.sample_agent(&sample, DAY).map(|_| ()));
    record(
        Instant::now(),
        store.record_dispatch(
            script,
            "pr_agents",
            &format!("pr:live-{idx}"),
            "fp-live",
            Some(&format!("t-live-{idx}")),
            now,
        ),
    );
}

#[test]
#[ignore = "manual performance benchmark: run with --release -- --ignored --nocapture"]
fn wal_concurrency_benchmark() {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("state.sqlite");
    let (run_ids, active_pool) = seed_realistic_db(&db_path);
    let latest_run_id = *run_ids.last().unwrap();

    // Benchmark 0: Single-threaded isolated read baseline (with one keeper conn so -shm stays warm)
    {
        let _keeper = Store::open(&db_path).unwrap();
        let mut open_ro = Vec::with_capacity(100);
        let mut query_ro = Vec::with_capacity(100);
        let mut open_rw = Vec::with_capacity(100);
        let mut query_rw = Vec::with_capacity(100);
        for _ in 0..100 {
            let t0 = Instant::now();
            let store = Store::open_read_only(&db_path).unwrap().unwrap();
            open_ro.push(u64::try_from(t0.elapsed().as_micros()).unwrap_or(u64::MAX));
            let tq = Instant::now();
            store
                .read_snapshot(|| {
                    let _ = store.daemon()?;
                    let _ = store.repos()?;
                    let _ = store.scripts()?;
                    let runs = store.runs(None, 20)?;
                    let _ = store.steps(runs[0].id)?;
                    let _ = store.run_agents(runs[0].id)?;
                    let _ = store.tokens_on(None, DAY)?;
                    Ok(())
                })
                .unwrap();
            query_ro.push(u64::try_from(tq.elapsed().as_micros()).unwrap_or(u64::MAX));

            let t1 = Instant::now();
            let store = Store::open(&db_path).unwrap();
            open_rw.push(u64::try_from(t1.elapsed().as_micros()).unwrap_or(u64::MAX));
            let tq2 = Instant::now();
            let _ = store.daemon().unwrap();
            let _ = store.repos().unwrap();
            let _ = store.scripts().unwrap();
            let runs = store.runs(None, 20).unwrap();
            let _ = store.steps(runs[0].id).unwrap();
            let _ = store.run_agents(runs[0].id).unwrap();
            let _ = store.tokens_on(None, DAY).unwrap();
            query_rw.push(u64::try_from(tq2.elapsed().as_micros()).unwrap_or(u64::MAX));
        }
        let or = summarize(open_ro, 0, 0);
        let qr = summarize(query_ro, 0, 0);
        let ow = summarize(open_rw, 0, 0);
        let qw = summarize(query_rw, 0, 0);
        println!(
            "Isolated (warm -shm, no writer): RO open p50={}us query p50={}us | RW open p50={}us query p50={}us",
            or.p50_us, qr.p50_us, ow.p50_us, qw.p50_us
        );
    }

    // Benchmark 1: Read-only CLI query latency under continuous paced daemon writes.
    // Pacing the background daemon writer to ~1ms/cycle (~6k writes/s) keeps WAL
    // size comparable across runs so reader latency measures open+read efficiency.
    let stop_writer = Arc::new(AtomicBool::new(false));
    let ready = Arc::new(Barrier::new(READER_THREADS + 1));
    let paced_commits = Arc::new(AtomicU64::new(0));
    let (reader_stats, open_stats, query_stats) = std::thread::scope(|scope| {
        let writer_db = db_path.clone();
        let active = active_pool.clone();
        let stop_ref = stop_writer.clone();
        let ready_ref = ready.clone();
        let commits_ref = paced_commits.clone();
        let writer = scope.spawn(move || {
            let store = Store::open(&writer_db).unwrap();
            let mut latencies = Vec::new();
            let mut errors = 0usize;
            let mut busy = 0usize;
            let mut seq = 0i64;
            ready_ref.wait();
            while !stop_ref.load(Ordering::Acquire) {
                seq += 1;
                run_daemon_write_cycle(
                    &store,
                    &active,
                    seq,
                    &mut latencies,
                    &commits_ref,
                    &mut errors,
                    &mut busy,
                );
                std::thread::sleep(Duration::from_millis(1));
            }
        });

        let mut reader_handles = Vec::with_capacity(READER_THREADS);
        for _ in 0..READER_THREADS {
            let reader_db = db_path.clone();
            let ready_ref = ready.clone();
            reader_handles.push(scope.spawn(move || {
                let mut latencies = Vec::with_capacity(READER_ITERATIONS);
                let mut open_latencies = Vec::with_capacity(READER_ITERATIONS);
                let mut query_latencies = Vec::with_capacity(READER_ITERATIONS);
                let mut errors = 0usize;
                let mut busy_errors = 0usize;
                ready_ref.wait();
                for _ in 0..READER_ITERATIONS {
                    let t0 = Instant::now();
                    let outcome = (|| -> Result<(u64, u64)> {
                        let store = open_cli_reader(&reader_db)?;
                        let open_us = u64::try_from(t0.elapsed().as_micros()).unwrap_or(u64::MAX);
                        let tq = Instant::now();
                        store.read_snapshot(|| {
                            let _ = store.daemon()?;
                            let _ = store.repos()?;
                            let _ = store.scripts()?;
                            let runs = store.runs(None, 20)?;
                            if let Some(first) = runs.first() {
                                let _ = store.steps(first.id)?;
                                let _ = store.run_agents(first.id)?;
                            } else {
                                let _ = store.steps(latest_run_id)?;
                            }
                            let _ = store.tokens_on(None, DAY)?;
                            Ok(())
                        })?;
                        let query_us = u64::try_from(tq.elapsed().as_micros()).unwrap_or(u64::MAX);
                        Ok((open_us, query_us))
                    })();
                    match outcome {
                        Ok((open_us, query_us)) => {
                            latencies
                                .push(u64::try_from(t0.elapsed().as_micros()).unwrap_or(u64::MAX));
                            open_latencies.push(open_us);
                            query_latencies.push(query_us);
                        }
                        Err(err) => {
                            errors += 1;
                            if is_busy_error(&err) {
                                busy_errors += 1;
                            }
                        }
                    }
                }
                (
                    latencies,
                    open_latencies,
                    query_latencies,
                    errors,
                    busy_errors,
                )
            }));
        }

        let mut all_reader = Vec::with_capacity(READER_THREADS * READER_ITERATIONS);
        let mut all_open = Vec::with_capacity(READER_THREADS * READER_ITERATIONS);
        let mut all_query = Vec::with_capacity(READER_THREADS * READER_ITERATIONS);
        let mut total_errors = 0usize;
        let mut total_busy = 0usize;
        for handle in reader_handles {
            let (latencies, opens, queries, errors, busy) = handle.join().unwrap();
            all_reader.extend(latencies);
            all_open.extend(opens);
            all_query.extend(queries);
            total_errors += errors;
            total_busy += busy;
        }
        stop_writer.store(true, Ordering::Release);
        writer.join().unwrap();
        (
            summarize(all_reader, total_errors, total_busy),
            summarize(all_open, 0, 0),
            summarize(all_query, 0, 0),
        )
    });

    // Benchmark 2: Max daemon write throughput & commit latency under concurrent readers.
    let stop_readers = Arc::new(AtomicBool::new(false));
    let burst_ready = Arc::new(Barrier::new(READER_THREADS + 1));
    let burst_commits = Arc::new(AtomicU64::new(0));
    let (writer_stats, writer_elapsed) = std::thread::scope(|scope| {
        let mut reader_handles = Vec::with_capacity(READER_THREADS);
        for _ in 0..READER_THREADS {
            let reader_db = db_path.clone();
            let stop_ref = stop_readers.clone();
            let ready_ref = burst_ready.clone();
            reader_handles.push(scope.spawn(move || {
                ready_ref.wait();
                while !stop_ref.load(Ordering::Acquire) {
                    if let Ok(store) = open_cli_reader(&reader_db) {
                        let _ = store.daemon();
                        let _ = store.runs(None, 20);
                        let _ = store.scripts();
                    }
                }
            }));
        }

        let store = Store::open(&db_path).unwrap();
        let mut latencies = Vec::with_capacity(32_768);
        let mut errors = 0usize;
        let mut busy = 0usize;
        let mut seq = 10_000i64;
        burst_ready.wait();
        let started = Instant::now();
        while started.elapsed() < WRITER_BURST_DURATION {
            seq += 1;
            run_daemon_write_cycle(
                &store,
                &active_pool,
                seq,
                &mut latencies,
                &burst_commits,
                &mut errors,
                &mut busy,
            );
        }
        let elapsed = started.elapsed();
        stop_readers.store(true, Ordering::Release);
        for handle in reader_handles {
            handle.join().unwrap();
        }
        (summarize(latencies, errors, busy), elapsed)
    });

    // Benchmark 3: Read latency while a writer holds an active write transaction (25ms).
    let hold_duration = Duration::from_millis(25);
    let hold_barrier = Arc::new(Barrier::new(2));
    let held_reader_us = std::thread::scope(|scope| {
        let writer_db = db_path.clone();
        let barrier_w = hold_barrier.clone();
        let writer = scope.spawn(move || {
            let conn = Connection::open(&writer_db).unwrap();
            conn.execute_batch("BEGIN IMMEDIATE;").unwrap();
            conn.execute("UPDATE daemon SET beat_at = beat_at + 1 WHERE id = 1", [])
                .unwrap();
            barrier_w.wait();
            std::thread::sleep(hold_duration);
            conn.execute_batch("COMMIT;").unwrap();
        });
        hold_barrier.wait();
        let mut samples = Vec::with_capacity(20);
        for _ in 0..20 {
            let t0 = Instant::now();
            let store = open_cli_reader(&db_path).unwrap();
            store
                .read_snapshot(|| {
                    let _ = store.daemon()?;
                    let _ = store.runs(None, 20)?;
                    Ok(())
                })
                .unwrap();
            samples.push(u64::try_from(t0.elapsed().as_micros()).unwrap_or(u64::MAX));
        }
        writer.join().unwrap();
        summarize(samples, 0, 0)
    });

    // Benchmark 4: Simultaneous cold-open contention on brand-new databases.
    let mut cold_latencies = Vec::with_capacity(COLD_OPEN_ROUNDS * COLD_OPEN_THREADS);
    let mut cold_errors = 0usize;
    let mut cold_busy = 0usize;
    let mut cold_other_errors = Vec::new();
    for round in 0..COLD_OPEN_ROUNDS {
        let cold_dir = tempfile::tempdir().unwrap();
        let cold_db = cold_dir.path().join(format!("cold-{round}.sqlite"));
        let barrier = Arc::new(Barrier::new(COLD_OPEN_THREADS));
        std::thread::scope(|scope| {
            let mut handles = Vec::with_capacity(COLD_OPEN_THREADS);
            for _ in 0..COLD_OPEN_THREADS {
                let p = cold_db.clone();
                let b = barrier.clone();
                handles.push(scope.spawn(move || {
                    b.wait();
                    let t0 = Instant::now();
                    let res = Store::open(&p);
                    let us = u64::try_from(t0.elapsed().as_micros()).unwrap_or(u64::MAX);
                    (res, us)
                }));
            }
            for handle in handles {
                let (res, us) = handle.join().unwrap();
                match res {
                    Ok(_store) => cold_latencies.push(us),
                    Err(err) => {
                        cold_errors += 1;
                        if is_busy_error(&err) {
                            cold_busy += 1;
                        } else if cold_other_errors.len() < 5 {
                            cold_other_errors.push(err.to_string());
                        }
                    }
                }
            }
        });
    }
    let cold_stats = summarize(cold_latencies, cold_errors, cold_busy);
    let cold_total = COLD_OPEN_ROUNDS * COLD_OPEN_THREADS;
    let writes_per_sec =
        burst_commits.load(Ordering::Relaxed) as f64 / writer_elapsed.as_secs_f64();

    println!("\n=== sheprd-automate SQLite WAL Concurrency Benchmark ===");
    println!(
        "CLI Readers ({READER_THREADS}x{READER_ITERATIONS}, paced bg writes={}): ok={} err={} busy={} | p50={}us p95={}us p99={}us max={}us",
        paced_commits.load(Ordering::Relaxed),
        reader_stats.count,
        reader_stats.errors,
        reader_stats.busy_errors,
        reader_stats.p50_us,
        reader_stats.p95_us,
        reader_stats.p99_us,
        reader_stats.max_us,
    );
    println!(
        "  Reader open:  p50={}us p95={}us p99={}us max={}us",
        open_stats.p50_us, open_stats.p95_us, open_stats.p99_us, open_stats.max_us,
    );
    println!(
        "  Reader query: p50={}us p95={}us p99={}us max={}us",
        query_stats.p50_us, query_stats.p95_us, query_stats.p99_us, query_stats.max_us,
    );
    println!(
        "Daemon Writer (1s burst under {READER_THREADS} readers): commits={} ({:.1} writes/s) err={} busy={} | p50={}us p95={}us p99={}us max={}us",
        writer_stats.count,
        writes_per_sec,
        writer_stats.errors,
        writer_stats.busy_errors,
        writer_stats.p50_us,
        writer_stats.p95_us,
        writer_stats.p99_us,
        writer_stats.max_us,
    );
    println!(
        "Read during 25ms active write tx (20x): p50={}us p95={}us p99={}us max={}us",
        held_reader_us.p50_us, held_reader_us.p95_us, held_reader_us.p99_us, held_reader_us.max_us,
    );
    println!(
        "Cold-open contention ({COLD_OPEN_ROUNDS}x{COLD_OPEN_THREADS}={cold_total}): ok={} err={} ({:.1}%) busy={} ({:.1}%) | p50={}us p95={}us p99={}us max={}us",
        cold_stats.count,
        cold_stats.errors,
        (cold_stats.errors as f64 / cold_total as f64) * 100.0,
        cold_stats.busy_errors,
        (cold_stats.busy_errors as f64 / cold_total as f64) * 100.0,
        cold_stats.p50_us,
        cold_stats.p95_us,
        cold_stats.p99_us,
        cold_stats.max_us,
    );
    if !cold_other_errors.is_empty() {
        println!("Sample non-busy cold-open errors: {cold_other_errors:?}");
    }
}
