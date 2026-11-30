//! Reproducible async concurrency benchmark for `sheprd_push_relay::store::Sqlite`.
//!
//! Seeds a disk-backed temporary SQLite database with 10,000 revocation rows,
//! then measures concurrent `is_revoked` read latency/throughput alongside
//! continuous background `revoke` and `purge` writes across multiple reader
//! concurrency levels.
//!
//! Run with:
//! `cargo run --release --locked -p sheprd-push-relay --example sqlite_bench`

use rusqlite::{Connection, params};
use sheprd_push_relay::{
    credential::DeviceId,
    store::{Revoked, Sqlite, Store},
};
use std::{
    error::Error,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

const SEED_DEVICES: u64 = 5_000;
const SEED_HANDLES: u64 = 5_000;
const BASE_NOW_S: u64 = 1_790_000_000;
const LONG_TTL_S: u64 = 30 * 24 * 60 * 60;
const WARMUP: Duration = Duration::from_millis(300);
const MEASURE: Duration = Duration::from_secs(3);
const PURGE_EVERY_REVOKES: u64 = 25;

#[derive(Debug, Default)]
struct LatencyStats {
    count: usize,
    p50_us: f64,
    p95_us: f64,
    p99_us: f64,
    max_us: f64,
    ops_per_sec: f64,
}

fn summarize(mut samples_ns: Vec<u64>, elapsed: Duration) -> LatencyStats {
    if samples_ns.is_empty() {
        return LatencyStats::default();
    }
    samples_ns.sort_unstable();
    let count = samples_ns.len();
    let pct = |p: f64| -> f64 {
        let last = count.saturating_sub(1);
        let idx = ((last as f64) * p).round() as usize;
        samples_ns[idx.min(last)] as f64 / 1_000.0
    };
    let max_us = samples_ns[count.saturating_sub(1)] as f64 / 1_000.0;
    let secs = elapsed.as_secs_f64().max(f64::EPSILON);
    LatencyStats {
        count,
        p50_us: pct(0.50),
        p95_us: pct(0.95),
        p99_us: pct(0.99),
        max_us,
        ops_per_sec: count as f64 / secs,
    }
}

fn device_id(n: u64) -> DeviceId {
    let mut id = [0u8; 16];
    id[..8].copy_from_slice(&n.to_be_bytes());
    id[8..].copy_from_slice(&(n.wrapping_mul(0x9e37_79b9_7f4a_7c15)).to_be_bytes());
    id
}

fn device_key(n: u64) -> String {
    let id = device_id(n);
    let hex: String = id.iter().map(|b| format!("{b:02x}")).collect();
    format!("device:{hex}")
}

fn handle_id(n: u64) -> String {
    format!("{n:016x}{:016x}", n.wrapping_mul(0x517c_c1b7_2722_0a95))
}

fn seed_database(path: &Path) -> Result<(), Box<dyn Error + Send + Sync>> {
    let mut conn = Connection::open(path)?;
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS revoked (
            id TEXT PRIMARY KEY NOT NULL,
            until_s INTEGER NOT NULL
        ) WITHOUT ROWID;",
    )?;
    let tx = conn.transaction()?;
    {
        let mut stmt = tx.prepare("INSERT INTO revoked (id, until_s) VALUES (?1, ?2)")?;
        let until = (BASE_NOW_S + LONG_TTL_S) as i64;
        for i in 0..SEED_DEVICES {
            stmt.execute(params![device_key(i), until])?;
        }
        for i in 0..SEED_HANDLES {
            let key = format!("handle:{}", handle_id(i));
            stmt.execute(params![key, until])?;
        }
    }
    tx.commit()?;
    Ok(())
}

struct ScenarioResult {
    label: String,
    readers: usize,
    writers_active: bool,
    read: LatencyStats,
    revoke: LatencyStats,
    purge: LatencyStats,
}

async fn run_scenario(
    label: &str,
    readers: usize,
    writers_active: bool,
) -> Result<ScenarioResult, Box<dyn Error + Send + Sync>> {
    let dir = tempfile::tempdir()?;
    let db_path = dir.path().join("relay.sqlite");
    seed_database(&db_path)?;

    let store = Sqlite::open(&db_path)?;
    let recording = Arc::new(AtomicBool::new(false));
    let stop = Arc::new(AtomicBool::new(false));

    let mut reader_tasks = Vec::with_capacity(readers);
    for task_idx in 0..readers {
        let store = store.clone();
        let recording = recording.clone();
        let stop = stop.clone();
        reader_tasks.push(tokio::spawn(async move {
            let mut samples = Vec::with_capacity(16_384);
            let mut step = (task_idx as u64).wrapping_mul(1_009);
            while !stop.load(Ordering::Relaxed) {
                step = step.wrapping_add(1);
                // ~10% hits (revoked), ~90% misses (valid devices/handles).
                let (dev, handle) = if step.is_multiple_of(10) {
                    let idx = step % SEED_DEVICES;
                    (device_id(idx), handle_id(SEED_HANDLES + idx))
                } else {
                    let miss = SEED_DEVICES + (step % 100_000);
                    (device_id(miss), handle_id(miss))
                };
                let start = Instant::now();
                let revoked = store.is_revoked(dev, &handle).await?;
                let elapsed_ns = start.elapsed().as_nanos() as u64;
                if step.is_multiple_of(10) && !revoked {
                    return Err(Box::<dyn Error + Send + Sync>::from(std::io::Error::other(
                        "expected seeded device to be revoked",
                    )));
                }
                if recording.load(Ordering::Relaxed) {
                    samples.push(elapsed_ns);
                }
            }
            Ok::<Vec<u64>, Box<dyn Error + Send + Sync>>(samples)
        }));
    }

    let writer_task = if writers_active {
        let store = store.clone();
        let recording = recording.clone();
        let stop = stop.clone();
        Some(tokio::spawn(async move {
            let mut revoke_samples = Vec::with_capacity(4_096);
            let mut purge_samples = Vec::with_capacity(512);
            let mut seq = 0u64;
            while !stop.load(Ordering::Relaxed) {
                seq = seq.wrapping_add(1);
                // Write transient revocations that expire at `BASE_NOW_S + seq` so
                // periodic `purge` always has real rows to delete without touching
                // the long-lived seeded dataset.
                let what = if seq.is_multiple_of(2) {
                    Revoked::Handle(format!("bench-transient-{seq:016x}"))
                } else {
                    Revoked::Device(device_id(1_000_000 + seq))
                };
                let until_s = BASE_NOW_S + seq;

                let start = Instant::now();
                store.revoke(&what, until_s).await?;
                let elapsed_ns = start.elapsed().as_nanos() as u64;
                if recording.load(Ordering::Relaxed) {
                    revoke_samples.push(elapsed_ns);
                }

                if seq.is_multiple_of(PURGE_EVERY_REVOKES) {
                    let cutoff = BASE_NOW_S + seq.saturating_sub(PURGE_EVERY_REVOKES / 2);
                    let p_start = Instant::now();
                    let _ = store.purge(cutoff).await?;
                    let p_elapsed_ns = p_start.elapsed().as_nanos() as u64;
                    if recording.load(Ordering::Relaxed) {
                        purge_samples.push(p_elapsed_ns);
                    }
                }
            }
            Ok::<(Vec<u64>, Vec<u64>), Box<dyn Error + Send + Sync>>((
                revoke_samples,
                purge_samples,
            ))
        }))
    } else {
        None
    };

    tokio::time::sleep(WARMUP).await;
    let measure_start = Instant::now();
    recording.store(true, Ordering::Release);
    tokio::time::sleep(MEASURE).await;
    stop.store(true, Ordering::Release);
    let measure_elapsed = measure_start.elapsed();

    let mut all_reads = Vec::new();
    for handle in reader_tasks {
        let samples = handle.await??;
        all_reads.extend(samples);
    }

    let (revoke_samples, purge_samples) = match writer_task {
        Some(handle) => handle.await??,
        None => (Vec::new(), Vec::new()),
    };

    drop(store);

    Ok(ScenarioResult {
        label: label.to_owned(),
        readers,
        writers_active,
        read: summarize(all_reads, measure_elapsed),
        revoke: summarize(revoke_samples, measure_elapsed),
        purge: summarize(purge_samples, measure_elapsed),
    })
}

fn print_result(r: &ScenarioResult) {
    println!(
        "=== {} (readers={}, writers={}) ===",
        r.label,
        r.readers,
        if r.writers_active {
            "continuous revoke+purge"
        } else {
            "none"
        }
    );
    println!(
        "  is_revoked : {:>8} ops | {:>10.1} reads/s | p50 {:>8.1} us | p95 {:>8.1} us | p99 {:>8.1} us | max {:>8.1} us",
        r.read.count,
        r.read.ops_per_sec,
        r.read.p50_us,
        r.read.p95_us,
        r.read.p99_us,
        r.read.max_us,
    );
    if r.writers_active {
        println!(
            "  revoke     : {:>8} ops | {:>10.1} ops/s   | p50 {:>8.1} us | p95 {:>8.1} us | p99 {:>8.1} us | max {:>8.1} us",
            r.revoke.count,
            r.revoke.ops_per_sec,
            r.revoke.p50_us,
            r.revoke.p95_us,
            r.revoke.p99_us,
            r.revoke.max_us,
        );
        println!(
            "  purge      : {:>8} ops | {:>10.1} ops/s   | p50 {:>8.1} us | p95 {:>8.1} us | p99 {:>8.1} us | max {:>8.1} us",
            r.purge.count,
            r.purge.ops_per_sec,
            r.purge.p50_us,
            r.purge.p95_us,
            r.purge.p99_us,
            r.purge.max_us,
        );
    }
    println!();
}

#[tokio::main(flavor = "multi_thread")]
async fn main() -> Result<(), Box<dyn Error + Send + Sync>> {
    println!(
        "sheprd-push-relay SQLite WAL concurrency benchmark (seeded={} rows, warmup={:?}, measure={:?})\n",
        SEED_DEVICES + SEED_HANDLES,
        WARMUP,
        MEASURE,
    );

    let scenarios = [
        ("read-only-32", 32, false),
        ("mixed-16", 16, true),
        ("mixed-32", 32, true),
        ("mixed-64", 64, true),
    ];

    for (label, readers, writers) in scenarios {
        let result = run_scenario(label, readers, writers).await?;
        print_result(&result);
    }

    Ok(())
}
