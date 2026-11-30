//! Reproducible SQLite concurrency benchmark for `sheprd-memory`.
//!
//! Run with:
//! `cargo run --release -p sheprd-memory --example bench_wal`

use rusqlite::ErrorCode;
use sheprd_memory::{Error, Kind, Memory, New, Scope};
use std::{
    error::Error as StdError,
    path::Path,
    sync::{
        Arc, Barrier,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

const SEED_ENTRIES: usize = 1_500;
const BASE_NOW: i64 = 1_700_000_000;

const TOPICS: &[&str] = &[
    "sqlite wal concurrency checkpoint busy timeout snapshot isolation",
    "cargo nextest build cache incremental compilation target dir",
    "gpui window rendering frame budget Metal shader texture atlas",
    "git worktree common directory branch checkout detached head",
    "mcp tool table jsonrpc stdio transport request schema validation",
    "relay quic stream reconnect backoff certificate pinning",
    "herdr daemon socket protocol terminal emulator scrollback cells",
    "fts5 prefix search bm25 ranking external content triggers",
];

const KINDS: &[Kind] = &[
    Kind::Fact,
    Kind::Gotcha,
    Kind::Command,
    Kind::Decision,
    Kind::Preference,
    Kind::Handoff,
];

const BRANCHES: &[Option<&str>] = &[
    None,
    None,
    Some("main"),
    Some("feat/wal-bench"),
    Some("fix/concurrency"),
];

const QUERIES: &[&str] = &[
    "sqlite wal",
    "cargo nextest",
    "gpui rendering",
    "worktree branch",
    "fts5 bm25",
    "relay quic",
    "daemon socket",
    "mcp jsonrpc",
];

#[derive(Default)]
struct LatencyStats {
    samples_us: Vec<u64>,
    busy_errors: usize,
    other_errors: usize,
}

impl LatencyStats {
    fn record_ok(&mut self, elapsed: Duration) {
        let us = u64::try_from(elapsed.as_micros()).unwrap_or(u64::MAX);
        self.samples_us.push(us);
    }

    fn record_err(&mut self, err: &Error) {
        if is_busy(err) {
            self.busy_errors += 1;
        } else {
            self.other_errors += 1;
        }
    }

    fn merge(&mut self, other: Self) {
        self.samples_us.extend(other.samples_us);
        self.busy_errors += other.busy_errors;
        self.other_errors += other.other_errors;
    }

    fn percentile(&self, sorted: &[u64], pct: f64) -> f64 {
        if sorted.is_empty() {
            return 0.0;
        }
        let idx = ((sorted.len() - 1) as f64 * pct).round() as usize;
        sorted[idx.min(sorted.len() - 1)] as f64 / 1_000.0
    }

    fn report(&self, label: &str) {
        let mut sorted = self.samples_us.clone();
        sorted.sort_unstable();
        let total = sorted.len() + self.busy_errors + self.other_errors;
        let busy_pct = if total == 0 {
            0.0
        } else {
            (self.busy_errors as f64 / total as f64) * 100.0
        };
        let p50 = self.percentile(&sorted, 0.50);
        let p95 = self.percentile(&sorted, 0.95);
        let p99 = self.percentile(&sorted, 0.99);
        let max = sorted.last().copied().unwrap_or(0) as f64 / 1_000.0;
        println!(
            "{label:<36} | n={:>4} | p50={:>7.3}ms p95={:>7.3}ms p99={:>7.3}ms max={:>8.3}ms | busy={:>3} ({:>5.1}%) err={}",
            sorted.len(),
            p50,
            p95,
            p99,
            max,
            self.busy_errors,
            busy_pct,
            self.other_errors,
        );
    }
}

fn is_busy(err: &Error) -> bool {
    matches!(
        err,
        Error::Database(db_err)
            if matches!(
                db_err.sqlite_error_code(),
                Some(ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked)
            )
    )
}

fn seed_database(path: &Path) -> Result<Vec<i64>, Error> {
    let mut mem = Memory::open(path)?;
    let mut ids = Vec::with_capacity(SEED_ENTRIES);
    for i in 0..SEED_ENTRIES {
        let topic = TOPICS[i % TOPICS.len()];
        let kind = KINDS[i % KINDS.len()];
        let branch = BRANCHES[i % BRANCHES.len()];
        let pinned = i < 20;
        let name = if i % 15 == 0 {
            Some(format!("entry-{i}"))
        } else {
            None
        };
        let text = format!("Memory #{i}: {topic} (note revision {})", i % 37);
        let details = if i % 2 == 0 {
            Some(format!(
                "Detailed engineering context for entry #{i}: {topic}. Verified across worktrees and benchmarked under load #{}.",
                i * 7
            ))
        } else {
            None
        };
        let new = New {
            branch,
            name: name.as_deref(),
            kind,
            text: &text,
            details: details.as_deref(),
            pinned,
        };
        let added = mem.add(&new, BASE_NOW + i64::try_from(i).unwrap_or(0))?;
        ids.push(added.id());
    }
    Ok(ids)
}

fn open_reader(path: &Path) -> Result<Memory, Error> {
    Memory::open_for_read(path)
}

fn bench_reads_under_concurrent_writers(
    path: &Path,
    seed_ids: &[i64],
) -> Result<(), Box<dyn StdError>> {
    println!("\n=== 1. Read Latency Under Concurrent Writers (4 readers + 2 writers) ===");
    let stop = Arc::new(AtomicBool::new(false));
    let writer_ops = Arc::new(AtomicUsize::new(0));
    let start_barrier = Arc::new(Barrier::new(6));

    let mut search_stats = LatencyStats::default();
    let mut search_touch_stats = LatencyStats::default();
    let mut list_stats = LatencyStats::default();
    let mut index_stats = LatencyStats::default();
    let mut writer_add_stats = LatencyStats::default();
    let mut writer_get_stats = LatencyStats::default();

    std::thread::scope(|scope| {
        let mut writer_handles = Vec::new();
        for w in 0..2usize {
            let stop = Arc::clone(&stop);
            let writer_ops = Arc::clone(&writer_ops);
            let barrier = Arc::clone(&start_barrier);
            writer_handles.push(scope.spawn(move || {
                let mut add_stats = LatencyStats::default();
                let mut get_stats = LatencyStats::default();
                barrier.wait();
                let mut step = 0usize;
                let mut writer = match Memory::open(path) {
                    Ok(m) => m,
                    Err(e) => {
                        add_stats.record_err(&e);
                        return (add_stats, get_stats);
                    }
                };
                while !stop.load(Ordering::Acquire) {
                    let now = BASE_NOW + 10_000 + i64::try_from(step).unwrap_or(0);
                    let target_id = seed_ids[(step * 13 + w * 7) % seed_ids.len()];
                    match step % 3 {
                        0 => {
                            let topic = TOPICS[(step + w) % TOPICS.len()];
                            let text = format!("Concurrent writer {w} step {step}: {topic}");
                            let new = New {
                                branch: Some("feat/wal-bench"),
                                name: None,
                                kind: Kind::Fact,
                                text: &text,
                                details: Some("Concurrent benchmark write payload with FTS5 text."),
                                pinned: false,
                            };
                            let t0 = Instant::now();
                            match writer.add(&new, now) {
                                Ok(_) => add_stats.record_ok(t0.elapsed()),
                                Err(e) => add_stats.record_err(&e),
                            }
                        }
                        1 => {
                            let t0 = Instant::now();
                            match writer.get(target_id, now) {
                                Ok(_) => get_stats.record_ok(t0.elapsed()),
                                Err(e) => get_stats.record_err(&e),
                            }
                        }
                        _ => {
                            let pin_id = seed_ids[25 + ((step + w) % 20)];
                            let pinned = (step / 3).is_multiple_of(2);
                            let _ = writer.pin(pin_id, pinned);
                        }
                    }
                    writer_ops.fetch_add(1, Ordering::Relaxed);
                    step += 1;
                }
                (add_stats, get_stats)
            }));
        }

        let mut reader_handles = Vec::new();
        for r in 0..4usize {
            let barrier = Arc::clone(&start_barrier);
            reader_handles.push(scope.spawn(move || {
                let mut s_stats = LatencyStats::default();
                let mut st_stats = LatencyStats::default();
                let mut l_stats = LatencyStats::default();
                let mut i_stats = LatencyStats::default();
                barrier.wait();
                for iter in 0..80usize {
                    let query = QUERIES[(iter + r) % QUERIES.len()];
                    let t0 = Instant::now();
                    match open_reader(path).and_then(|mut m| m.search(Scope::All, query, 20, None))
                    {
                        Ok(_) => s_stats.record_ok(t0.elapsed()),
                        Err(e) => s_stats.record_err(&e),
                    }

                    let t0 = Instant::now();
                    let now = BASE_NOW + 20_000 + i64::try_from(iter).unwrap_or(0);
                    match open_reader(path).and_then(|mut m| {
                        let hits = m.search(Scope::All, query, 20, None)?;
                        if !hits.is_empty() {
                            let ids: Vec<i64> = hits.iter().map(|entry| entry.id).collect();
                            let _ = Memory::try_touch_path(path, &ids, now)?;
                        }
                        Ok(())
                    }) {
                        Ok(()) => st_stats.record_ok(t0.elapsed()),
                        Err(e) => st_stats.record_err(&e),
                    }

                    let t0 = Instant::now();
                    match open_reader(path).and_then(|m| {
                        m.list(
                            Scope::Here {
                                branch: Some("feat/wal-bench"),
                            },
                            20,
                        )
                    }) {
                        Ok(_) => l_stats.record_ok(t0.elapsed()),
                        Err(e) => l_stats.record_err(&e),
                    }

                    let t0 = Instant::now();
                    match open_reader(path).and_then(|m| m.index(Some("feat/wal-bench"), 3000)) {
                        Ok(_) => i_stats.record_ok(t0.elapsed()),
                        Err(e) => i_stats.record_err(&e),
                    }
                }
                (s_stats, st_stats, l_stats, i_stats)
            }));
        }

        for h in reader_handles {
            if let Ok((s, st, l, i)) = h.join() {
                search_stats.merge(s);
                search_touch_stats.merge(st);
                list_stats.merge(l);
                index_stats.merge(i);
            }
        }
        stop.store(true, Ordering::Release);
        for h in writer_handles {
            if let Ok((a, g)) = h.join() {
                writer_add_stats.merge(a);
                writer_get_stats.merge(g);
            }
        }
    });

    search_stats.report("read: open + search (no touch)");
    search_touch_stats.report("read: open + search + try_touch");
    list_stats.report("read: open + list");
    index_stats.report("read: open + index");
    writer_add_stats.report("concurrent writer: add");
    writer_get_stats.report("concurrent writer: get");
    println!(
        "Total concurrent writer ops completed: {}",
        writer_ops.load(Ordering::Relaxed)
    );
    Ok(())
}

fn bench_write_throughput(path: &Path, seed_ids: &[i64]) -> Result<(), Box<dyn StdError>> {
    println!("\n=== 2. Write Latency & Throughput (single writer, disk-backed) ===");
    let mut mem = Memory::open(path)?;

    let mut add_stats = LatencyStats::default();
    let add_start = Instant::now();
    for i in 0..250usize {
        let topic = TOPICS[i % TOPICS.len()];
        let text = format!("Throughput write #{i}: {topic}");
        let new = New {
            branch: None,
            name: None,
            kind: Kind::Fact,
            text: &text,
            details: Some("Benchmark write throughput entry."),
            pinned: false,
        };
        let t0 = Instant::now();
        match mem.add(&new, BASE_NOW + 50_000 + i64::try_from(i).unwrap_or(0)) {
            Ok(_) => add_stats.record_ok(t0.elapsed()),
            Err(e) => add_stats.record_err(&e),
        }
    }
    let add_elapsed = add_start.elapsed();
    let add_ops_sec = 250.0 / add_elapsed.as_secs_f64();

    let mut get_stats = LatencyStats::default();
    let get_start = Instant::now();
    for i in 0..250usize {
        let id = seed_ids[i % seed_ids.len()];
        let t0 = Instant::now();
        match mem.get(id, BASE_NOW + 60_000 + i64::try_from(i).unwrap_or(0)) {
            Ok(_) => get_stats.record_ok(t0.elapsed()),
            Err(e) => get_stats.record_err(&e),
        }
    }
    let get_elapsed = get_start.elapsed();
    let get_ops_sec = 250.0 / get_elapsed.as_secs_f64();

    add_stats.report(&format!("write: add ({add_ops_sec:.0} ops/s)"));
    get_stats.report(&format!("write: get ({get_ops_sec:.0} ops/s)"));
    Ok(())
}

fn bench_cold_open_contention() -> Result<(), Box<dyn StdError>> {
    println!(
        "\n=== 3. Multi-Thread Simultaneous Cold-Open Contention (12 threads x 25 rounds) ==="
    );
    let mut total_stats = LatencyStats::default();
    let threads = 12usize;
    let rounds = 25usize;

    for round in 0..rounds {
        let dir = tempfile::tempdir()?;
        let db_path = dir.path().join("memory").join("memory.sqlite3");
        let barrier = Arc::new(Barrier::new(threads));

        std::thread::scope(|scope| {
            let mut handles = Vec::with_capacity(threads);
            for t in 0..threads {
                let barrier = Arc::clone(&barrier);
                let db_path = db_path.as_path();
                handles.push(scope.spawn(move || {
                    let mut stats = LatencyStats::default();
                    barrier.wait();
                    let t0 = Instant::now();
                    let res = Memory::open(db_path).and_then(|mut m| {
                        if t == 0 {
                            let text = format!("cold open seed round {round}");
                            let new = New {
                                text: &text,
                                ..New::default()
                            };
                            m.add(&new, BASE_NOW).map(|_| ())
                        } else {
                            m.list(Scope::All, 10).map(|_| ())
                        }
                    });
                    match res {
                        Ok(()) => stats.record_ok(t0.elapsed()),
                        Err(e) => stats.record_err(&e),
                    }
                    stats
                }));
            }
            for h in handles {
                if let Ok(s) = h.join() {
                    total_stats.merge(s);
                }
            }
        });
    }

    total_stats.report("cold-open: 12-thread simultaneous");
    Ok(())
}

fn bench_warm_open_rw_storm(path: &Path, seed_ids: &[i64]) -> Result<(), Box<dyn StdError>> {
    println!("\n=== 4. Warm Simultaneous Open + Read/Write Storm (4R + 4W x 50 iters) ===");
    let barrier = Arc::new(Barrier::new(8));
    let mut read_stats = LatencyStats::default();
    let mut write_stats = LatencyStats::default();

    std::thread::scope(|scope| {
        let mut r_handles = Vec::new();
        let mut w_handles = Vec::new();

        for r in 0..4usize {
            let barrier = Arc::clone(&barrier);
            r_handles.push(scope.spawn(move || {
                let mut stats = LatencyStats::default();
                barrier.wait();
                for iter in 0..50usize {
                    let query = QUERIES[(iter + r) % QUERIES.len()];
                    let t0 = Instant::now();
                    let res = open_reader(path).and_then(|mut m| {
                        let _ = m.search(Scope::All, query, 10, None)?;
                        let _ = m.index(Some("feat/wal-bench"), 2000)?;
                        Ok(())
                    });
                    match res {
                        Ok(()) => stats.record_ok(t0.elapsed()),
                        Err(e) => stats.record_err(&e),
                    }
                }
                stats
            }));
        }

        for w in 0..4usize {
            let barrier = Arc::clone(&barrier);
            w_handles.push(scope.spawn(move || {
                let mut stats = LatencyStats::default();
                barrier.wait();
                for iter in 0..50usize {
                    let now = BASE_NOW + 90_000 + i64::try_from(iter * 10 + w).unwrap_or(0);
                    let t0 = Instant::now();
                    let res = Memory::open(path).and_then(|mut m| {
                        if iter.is_multiple_of(2) {
                            let text = format!("Storm write w{w} iter {iter}: sqlite wal");
                            let new = New {
                                text: &text,
                                ..New::default()
                            };
                            m.add(&new, now).map(|_| ())
                        } else {
                            let id = seed_ids[(iter * 17 + w) % seed_ids.len()];
                            m.get(id, now).map(|_| ())
                        }
                    });
                    match res {
                        Ok(()) => stats.record_ok(t0.elapsed()),
                        Err(e) => stats.record_err(&e),
                    }
                }
                stats
            }));
        }

        for h in r_handles {
            if let Ok(s) = h.join() {
                read_stats.merge(s);
            }
        }
        for h in w_handles {
            if let Ok(s) = h.join() {
                write_stats.merge(s);
            }
        }
    });

    read_stats.report("storm read: open + search + index");
    write_stats.report("storm write: open + add/get");
    Ok(())
}

fn main() -> Result<(), Box<dyn StdError>> {
    let dir = tempfile::tempdir()?;
    let db_path = dir.path().join("memory").join("memory.sqlite3");

    let t0 = Instant::now();
    let seed_ids = seed_database(&db_path)?;
    println!(
        "Seeded {} entries into {} in {:.1}ms",
        seed_ids.len(),
        db_path.display(),
        t0.elapsed().as_secs_f64() * 1_000.0
    );

    bench_reads_under_concurrent_writers(&db_path, &seed_ids)?;
    bench_write_throughput(&db_path, &seed_ids)?;
    bench_cold_open_contention()?;
    bench_warm_open_rw_storm(&db_path, &seed_ids)?;
    Ok(())
}
