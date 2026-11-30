//! Synthetic SQLite WAL concurrency benchmark for `sheprd-traces`.
//!
//! Populates a disk-backed temporary SQLite database with realistic sessions,
//! thousands of events, and FTS5 rows, then measures:
//! 1. Simultaneous cold opens on a fresh database (`SQLITE_BUSY` / lock errors).
//! 2. UI-style read latencies (`events`, `sessions`, `activity_for`,
//!    `cached_overlap` + `active_sessions`) under concurrent background writes.
//! 3. Interactive tag-write latency (`set_host_tags`) under background ingest.
//! 4. Background writer ingestion throughput (batches/sec, events/sec) and
//!    commit latency (p50/p95/p99/max) under concurrent readers.
//! 5. Peak and post-shutdown WAL file size.
//!
//! Run in release mode:
//! `cargo run --release --locked -p sheprd-traces --example wal_concurrency`
//!
//! Pass `--mode baseline` to reproduce the legacy multi-writer / reopen-per-click
//! pattern against the current library, or `--mode optimized` (default) to run
//! the `StoreWriter` + `StoreReadPool` path.

use sheprd_client::{device_tags::ComputerTags, herdr::AgentKind};
use sheprd_traces::{
    Host, OverlapCache, Root, Store, StoreReadPool, StoreWriter, index, index_paths,
    index_paths_with_writer, redact::Redactor,
};
use std::{
    fs::{self, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    sync::{
        Arc, Barrier,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

const SEED_SESSIONS: usize = 40;
const SEED_EVENTS_PER_SESSION: usize = 200; // 8,000+ events + FTS5 rows
const COLD_OPEN_ROUNDS: usize = 20;
const COLD_OPEN_THREADS: usize = 8;
const BG_WRITER_THREADS: usize = 3;
const BG_BATCHES_PER_THREAD: usize = 120;
const BG_EVENTS_PER_BATCH: usize = 10;
const DAY_MS: i64 = 86_400_000;
const BASE_TS: i64 = 1_760_000_000_000;

type BenchResult<T> = Result<T, Box<dyn std::error::Error + Send + Sync>>;

#[derive(Clone, Copy, Eq, PartialEq)]
enum Mode {
    Optimized,
    Baseline,
}

fn is_busy_error(err: &sheprd_traces::Error) -> bool {
    matches!(
        err,
        sheprd_traces::Error::Database(rusqlite::Error::SqliteFailure(sqlite_err, _))
            if matches!(
                sqlite_err.code,
                rusqlite::ErrorCode::DatabaseBusy | rusqlite::ErrorCode::DatabaseLocked
            )
    )
}

fn format_ts_iso(ms: i64) -> String {
    chrono::DateTime::from_timestamp_millis(ms)
        .map(|dt| dt.to_rfc3339())
        .unwrap_or_else(|| "2025-10-10T00:00:00Z".into())
}

fn synthetic_claude_lines(
    session_idx: usize,
    start_seq: usize,
    count: usize,
    start_ms: i64,
) -> String {
    let mut out = String::with_capacity(count * 240);
    for i in 0..count {
        let seq = start_seq + i;
        let ts = format_ts_iso(start_ms + (seq as i64) * 1_500);
        let topic = match seq % 5 {
            0 => "quarterly checkpoint roadmap reconciliation",
            1 => "sqlite wal concurrency lock contention investigation",
            2 => "architecture review notes for background worker pool",
            3 => "release readiness verification and regression tests",
            _ => "incident follow-up latency histogram breakdown",
        };
        let line = match seq % 3 {
            0 => format!(
                "{{\"type\":\"user\",\"timestamp\":\"{ts}\",\"cwd\":\"/work/repo-{}\",\"gitBranch\":\"feat/bench-{}\",\"message\":{{\"content\":\"Session {session_idx} prompt {seq}: inspect {topic} token_{}\"}}}}\n",
                session_idx % 8,
                session_idx % 4,
                seq % 250,
            ),
            1 => format!(
                "{{\"type\":\"assistant\",\"timestamp\":\"{ts}\",\"message\":{{\"model\":\"claude-opus-4-6\",\"content\":[{{\"type\":\"thinking\",\"thinking\":\"Analyzing {topic} step {seq}\"}},{{\"type\":\"tool_use\",\"name\":\"Bash\",\"input\":{{\"command\":\"cargo test bench_{seq}\"}}}}]}}}}\n",
            ),
            _ => format!(
                "{{\"type\":\"assistant\",\"timestamp\":\"{ts}\",\"message\":{{\"model\":\"claude-opus-4-6\",\"content\":[{{\"type\":\"text\",\"text\":\"Completed pass {seq} on {topic} for session {session_idx} with searchable marker benchhit_{}.\"}}]}}}}\n",
                seq % 200,
            ),
        };
        out.push_str(&line);
    }
    out
}

fn append_lines(path: &Path, text: &str) -> BenchResult<()> {
    let mut file = OpenOptions::new().create(true).append(true).open(path)?;
    file.write_all(text.as_bytes())?;
    Ok(())
}

fn percentile(sorted: &[Duration], pct: f64) -> Duration {
    if sorted.is_empty() {
        return Duration::ZERO;
    }
    let idx = ((sorted.len() as f64) * pct).ceil() as usize;
    sorted[idx.saturating_sub(1).min(sorted.len() - 1)]
}

fn print_stats(label: &str, samples: &mut [Duration], busy: u64, errors: u64) {
    samples.sort_unstable();
    let p50 = percentile(samples, 0.50).as_secs_f64() * 1000.0;
    let p95 = percentile(samples, 0.95).as_secs_f64() * 1000.0;
    let p99 = percentile(samples, 0.99).as_secs_f64() * 1000.0;
    let max = samples.last().copied().unwrap_or_default().as_secs_f64() * 1000.0;
    println!(
        "{label:<30} n={:<4} p50={p50:7.2}ms  p95={p95:7.2}ms  p99={p99:7.2}ms  max={max:7.2}ms  busy={busy}  err={errors}",
        samples.len()
    );
}

fn run_cold_open_race() -> BenchResult<()> {
    let mut total_attempts = 0u64;
    let mut busy_errors = 0u64;
    let mut other_errors = 0u64;
    let start = Instant::now();

    for round in 0..COLD_OPEN_ROUNDS {
        let dir = tempfile::tempdir()?;
        let db_path = dir.path().join("traces/traces.sqlite3");
        let barrier = Arc::new(Barrier::new(COLD_OPEN_THREADS));
        let round_busy = Arc::new(AtomicU64::new(0));
        let round_other = Arc::new(AtomicU64::new(0));

        thread::scope(|scope| {
            for _ in 0..COLD_OPEN_THREADS {
                let p = db_path.clone();
                let b = Arc::clone(&barrier);
                let busy = Arc::clone(&round_busy);
                let other = Arc::clone(&round_other);
                scope.spawn(move || {
                    b.wait();
                    if let Err(err) = Store::open(&p) {
                        if is_busy_error(&err) {
                            busy.fetch_add(1, Ordering::Relaxed);
                        } else if other.fetch_add(1, Ordering::Relaxed) == 0 && round == 0 {
                            eprintln!("cold-open sample error: {err}");
                        }
                    }
                });
            }
        });

        total_attempts += COLD_OPEN_THREADS as u64;
        busy_errors += round_busy.load(Ordering::Relaxed);
        other_errors += round_other.load(Ordering::Relaxed);
    }

    println!(
        "cold-open race ({COLD_OPEN_ROUNDS}x{COLD_OPEN_THREADS}): attempts={total_attempts}  busy={busy_errors}  other_err={other_errors}  elapsed={:.2}ms",
        start.elapsed().as_secs_f64() * 1000.0
    );
    Ok(())
}

fn seed_corpus(
    db_path: &Path,
    logs_root: &Path,
    host: &Host,
) -> BenchResult<(Vec<String>, Vec<PathBuf>, i64)> {
    let claude_dir = logs_root.join(".claude/projects/-work-bench");
    fs::create_dir_all(&claude_dir)?;

    let mut session_files = Vec::with_capacity(SEED_SESSIONS);
    let mut latest_ts = BASE_TS;
    for s in 0..SEED_SESSIONS {
        let day_offset = (s as i64 % 14) * DAY_MS;
        let start_ms = BASE_TS + day_offset + (s as i64) * 60_000;
        let path = claude_dir.join(format!("session-{s:03}.jsonl"));
        let lines = synthetic_claude_lines(s, 0, SEED_EVENTS_PER_SESSION, start_ms);
        fs::write(&path, lines)?;
        let end_ms = start_ms + (SEED_EVENTS_PER_SESSION as i64) * 1_500;
        if end_ms > latest_ts {
            latest_ts = end_ms;
        }
        session_files.push(path);
    }

    let roots = vec![Root {
        agent: AgentKind::Claude,
        dir: logs_root.join(".claude/projects"),
    }];
    let redactor = Redactor::new(None);
    let mut store = Store::open(db_path)?;
    let report = index(&mut store, host, &roots, &redactor, latest_ts)?;
    let sessions = store.sessions(None, 200)?;
    let session_ids: Vec<String> = sessions.into_iter().map(|s| s.id).collect();
    let _ = store.wal_checkpoint_truncate();
    println!(
        "Seeded corpus: {} sessions, {} events (+ FTS5 rows), latest_ts={latest_ts}",
        session_ids.len(),
        report.events
    );
    Ok((session_ids, session_files, latest_ts))
}

fn parse_mode() -> Mode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut i = 0;
    while i < args.len() {
        if args[i] == "--mode" && i + 1 < args.len() {
            if args[i + 1] == "baseline" {
                return Mode::Baseline;
            }
            i += 2;
        } else {
            i += 1;
        }
    }
    Mode::Optimized
}

fn main() -> BenchResult<()> {
    let mode = parse_mode();
    let label = match mode {
        Mode::Optimized => "AFTER (StoreWriter + StoreReadPool + WAL NORMAL + enable_wal)",
        Mode::Baseline => "BASELINE-PATTERN (multi-writer + reopen per click)",
    };
    println!("=== sheprd-traces SQLite WAL Concurrency Benchmark ({label}) ===");
    run_cold_open_race()?;

    let dir = tempfile::tempdir()?;
    let db_path = dir.path().join("state/traces.sqlite3");
    let logs_root = dir.path().join("home");
    let host = Host {
        id: Host::id_of("bench-host"),
        label: "bench-mac".into(),
        os: "macos".into(),
        user: "bench@bench-mac".into(),
    };

    let seed_start = Instant::now();
    let (session_ids, session_files, latest_ts) = seed_corpus(&db_path, &logs_root, &host)?;
    println!(
        "Seed completed in {:.2}s",
        seed_start.elapsed().as_secs_f64()
    );

    let roots = Arc::new(vec![Root {
        agent: AgentKind::Claude,
        dir: logs_root.join(".claude/projects"),
    }]);
    let host = Arc::new(host);
    let stop = Arc::new(AtomicBool::new(false));
    let peak_wal = Arc::new(AtomicU64::new(0));

    let wal_path = PathBuf::from(format!("{}-wal", db_path.display()));
    let wal_stop = Arc::clone(&stop);
    let wal_peak = Arc::clone(&peak_wal);
    let wal_monitor = thread::spawn(move || {
        while !wal_stop.load(Ordering::Relaxed) {
            if let Ok(meta) = fs::metadata(&wal_path) {
                wal_peak.fetch_max(meta.len(), Ordering::Relaxed);
            }
            thread::sleep(Duration::from_millis(5));
        }
    });

    let writer = (mode == Mode::Optimized)
        .then(|| StoreWriter::start(&db_path))
        .transpose()?;
    let writer_handle = writer.as_ref().map(StoreWriter::handle);
    let read_pool = (mode == Mode::Optimized).then(|| StoreReadPool::new(&db_path));

    let bench_start = Instant::now();
    let mut writer_threads = Vec::with_capacity(BG_WRITER_THREADS);
    for worker in 0..BG_WRITER_THREADS {
        let db = db_path.clone();
        let h = Arc::clone(&host);
        let r = Arc::clone(&roots);
        let files: Vec<PathBuf> = session_files
            .iter()
            .skip(worker)
            .step_by(BG_WRITER_THREADS)
            .cloned()
            .collect();
        let stop_flag = Arc::clone(&stop);
        let wh = writer_handle.clone();

        writer_threads.push(thread::spawn(
            move || -> BenchResult<(Vec<Duration>, u64, u64, u64)> {
                let redactor = Redactor::new(None);
                let mut latencies = Vec::with_capacity(BG_BATCHES_PER_THREAD);
                let mut events_written = 0u64;
                let mut busy = 0u64;
                let mut errs = 0u64;

                if let Some(handle) = wh {
                    let reader = Store::open_read_only(&db)?
                        .ok_or_else(|| sheprd_traces::Error::NoStateDirectory)?;
                    for batch in 0..BG_BATCHES_PER_THREAD {
                        if stop_flag.load(Ordering::Relaxed) {
                            break;
                        }
                        let file = &files[batch % files.len()];
                        let seq_base = SEED_EVENTS_PER_SESSION + (batch + 1) * BG_EVENTS_PER_BATCH;
                        let ts = latest_ts + ((worker * 10_000 + batch * 100) as i64);
                        let payload =
                            synthetic_claude_lines(worker, seq_base, BG_EVENTS_PER_BATCH, ts);
                        append_lines(file, &payload)?;

                        let t0 = Instant::now();
                        match index_paths_with_writer(
                            &reader,
                            &handle,
                            &h,
                            &r,
                            std::slice::from_ref(file),
                            &redactor,
                        ) {
                            Ok(report) => {
                                latencies.push(t0.elapsed());
                                events_written += report.events as u64;
                            }
                            Err(err) => {
                                latencies.push(t0.elapsed());
                                if is_busy_error(&err) {
                                    busy += 1;
                                } else {
                                    errs += 1;
                                }
                            }
                        }
                    }
                } else {
                    let mut store = Store::open(&db)?;
                    for batch in 0..BG_BATCHES_PER_THREAD {
                        if stop_flag.load(Ordering::Relaxed) {
                            break;
                        }
                        let file = &files[batch % files.len()];
                        let seq_base = SEED_EVENTS_PER_SESSION + (batch + 1) * BG_EVENTS_PER_BATCH;
                        let ts = latest_ts + ((worker * 10_000 + batch * 100) as i64);
                        let payload =
                            synthetic_claude_lines(worker, seq_base, BG_EVENTS_PER_BATCH, ts);
                        append_lines(file, &payload)?;

                        let t0 = Instant::now();
                        match index_paths(&mut store, &h, &r, std::slice::from_ref(file), &redactor)
                        {
                            Ok(report) => {
                                latencies.push(t0.elapsed());
                                events_written += report.events as u64;
                            }
                            Err(err) => {
                                latencies.push(t0.elapsed());
                                if is_busy_error(&err) {
                                    busy += 1;
                                } else {
                                    errs += 1;
                                }
                            }
                        }
                    }
                }
                Ok((latencies, events_written, busy, errs))
            },
        ));
    }

    thread::sleep(Duration::from_millis(10));

    // UI Reader 1: events() + sessions()
    let r1_db = db_path.clone();
    let r1_pool = read_pool.clone();
    let r1_ids = session_ids.clone();
    let r1 = thread::spawn(move || {
        let mut latencies = Vec::with_capacity(200);
        let mut busy = 0u64;
        let mut errs = 0u64;
        for i in 0..200usize {
            let sid = &r1_ids[i % r1_ids.len()];
            let t0 = Instant::now();
            let res = if let Some(pool) = &r1_pool {
                pool.with_read_only(|store| {
                    let _ = store.events(sid, 0, 400)?;
                    if i.is_multiple_of(4) {
                        let _ = store.sessions(None, 200)?;
                    }
                    Ok(())
                })
                .map(|_| ())
            } else {
                Store::open_for_read(&r1_db).and_then(|store| {
                    let _ = store.events(sid, 0, 400)?;
                    if i.is_multiple_of(4) {
                        let _ = store.sessions(None, 200)?;
                    }
                    Ok(())
                })
            };
            latencies.push(t0.elapsed());
            if let Err(err) = res {
                if is_busy_error(&err) {
                    busy += 1;
                } else {
                    errs += 1;
                }
            }
            thread::sleep(Duration::from_millis(1));
        }
        (latencies, busy, errs)
    });

    // UI Reader 2: activity_for()
    let r2_db = db_path.clone();
    let r2_pool = read_pool.clone();
    let r2_host = host.id.clone();
    let r2 = thread::spawn(move || {
        let mut latencies = Vec::with_capacity(120);
        let mut busy = 0u64;
        let mut errs = 0u64;
        let since = BASE_TS - DAY_MS;
        let until = latest_ts + 30 * DAY_MS;
        let hosts = [r2_host.as_str()];
        for _ in 0..120usize {
            let t0 = Instant::now();
            let res = if let Some(pool) = &r2_pool {
                pool.with_read_only(|store| store.activity_for(since, until, Some(&hosts)))
                    .map(|_| ())
            } else {
                Store::open_for_read(&r2_db)
                    .and_then(|store| store.activity_for(since, until, Some(&hosts)))
                    .map(|_| ())
            };
            latencies.push(t0.elapsed());
            if let Err(err) = res {
                if is_busy_error(&err) {
                    busy += 1;
                } else {
                    errs += 1;
                }
            }
            thread::sleep(Duration::from_millis(2));
        }
        (latencies, busy, errs)
    });

    // UI Reader 3: cached_overlap() + active_sessions()
    let r3_db = db_path.clone();
    let r3_pool = read_pool.clone();
    let r3 = thread::spawn(move || {
        let mut cache = OverlapCache::default();
        let mut latencies = Vec::with_capacity(120);
        let mut busy = 0u64;
        let mut errs = 0u64;
        for i in 0..120usize {
            let now = latest_ts + (i as i64) * 5_000;
            let t0 = Instant::now();
            let res = if let Some(pool) = &r3_pool {
                pool.with_read_only(|store| {
                    let chart = store.cached_overlap(&mut cache, now, 14, None, None)?;
                    let _ = store.active_sessions(chart.recent.at, None, None)?;
                    Ok(())
                })
                .map(|_| ())
            } else {
                Store::open_for_read(&r3_db).and_then(|store| {
                    let chart = store.cached_overlap(&mut cache, now, 14, None, None)?;
                    let _ = store.active_sessions(chart.recent.at, None, None)?;
                    Ok(())
                })
            };
            latencies.push(t0.elapsed());
            if let Err(err) = res {
                if is_busy_error(&err) {
                    busy += 1;
                } else {
                    errs += 1;
                }
            }
            thread::sleep(Duration::from_millis(2));
        }
        (latencies, busy, errs)
    });

    // Interactive UI-triggered write (host_filter/publish.rs calling set_host_tags).
    let mut tag_latencies = Vec::with_capacity(80);
    let mut tag_busy = 0u64;
    let mut tag_errs = 0u64;
    for i in 0..80usize {
        let tags = ComputerTags::new([format!("env-{}", i % 5), "work".into()], (i as u64) + 1);
        let host_id = host.id.clone();
        let t0 = Instant::now();
        let res = if let Some(handle) = &writer_handle {
            handle
                .write_high(move |store| store.set_host_tags(&host_id, tags, (i as u64) + 1))
                .map(|_| ())
        } else {
            Store::open(&db_path)
                .and_then(|mut store| store.set_host_tags(&host_id, tags, (i as u64) + 1))
                .map(|_| ())
        };
        tag_latencies.push(t0.elapsed());
        if let Err(err) = res {
            if is_busy_error(&err) {
                tag_busy += 1;
            } else {
                tag_errs += 1;
            }
        }
        thread::sleep(Duration::from_millis(2));
    }

    let (mut r1_lat, r1_busy, r1_err) = r1.join().map_err(|_| "reader 1 panicked")?;
    let (mut r2_lat, r2_busy, r2_err) = r2.join().map_err(|_| "reader 2 panicked")?;
    let (mut r3_lat, r3_busy, r3_err) = r3.join().map_err(|_| "reader 3 panicked")?;

    let mut all_writer_lat = Vec::new();
    let mut total_events = 0u64;
    let mut total_writer_busy = 0u64;
    let mut total_writer_err = 0u64;
    for wh in writer_threads {
        let (lat, ev, b, e) = wh.join().map_err(|_| "writer panicked")??;
        all_writer_lat.extend(lat);
        total_events += ev;
        total_writer_busy += b;
        total_writer_err += e;
    }
    let total_elapsed = bench_start.elapsed();

    stop.store(true, Ordering::Relaxed);
    let _ = wal_monitor.join();
    if let Some(writer) = writer {
        writer.shutdown();
    }
    if let Some(pool) = read_pool {
        pool.clear();
    }

    let final_wal = fs::metadata(format!("{}-wal", db_path.display()))
        .map(|m| m.len())
        .unwrap_or(0);

    print_stats("UI events()+sessions()", &mut r1_lat, r1_busy, r1_err);
    print_stats("UI activity_for()", &mut r2_lat, r2_busy, r2_err);
    print_stats(
        "UI overlap()+active_sessions()",
        &mut r3_lat,
        r3_busy,
        r3_err,
    );
    print_stats(
        "Interactive publish(tags)",
        &mut tag_latencies,
        tag_busy,
        tag_errs,
    );
    print_stats(
        "BG writer apply() batch",
        &mut all_writer_lat,
        total_writer_busy,
        total_writer_err,
    );
    let batches = all_writer_lat.len() as f64;
    let secs = total_elapsed.as_secs_f64();
    println!(
        "BG throughput: batches={} ({:.1} batches/s), events={} ({:.1} events/s), elapsed={:.2}s",
        all_writer_lat.len(),
        batches / secs,
        total_events,
        total_events as f64 / secs,
        secs,
    );
    println!(
        "WAL file size: peak={:.2} KiB ({:.2} MiB), post-shutdown={} bytes",
        peak_wal.load(Ordering::Relaxed) as f64 / 1024.0,
        peak_wal.load(Ordering::Relaxed) as f64 / (1024.0 * 1024.0),
        final_wal,
    );
    Ok(())
}
