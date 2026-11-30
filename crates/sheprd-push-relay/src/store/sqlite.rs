//! Revocations in a WAL-mode SQLite file with a dedicated writer thread and a
//! bounded pool of read-only connections.
//!
//! Writes (`revoke`, `purge`) run sequentially on one OS thread so callers
//! never contend on SQLite's write lock or occupy Tokio's blocking pool, while
//! WAL checkpointing is managed explicitly (passive on idle/size threshold,
//! nowait truncate on clean shutdown). Reads (`is_revoked`) fan out across a
//! bounded pool of dedicated `SQLITE_OPEN_READ_ONLY | SQLITE_OPEN_NO_MUTEX`
//! connections so concurrent push checks execute in parallel without waiting
//! on the writer or each other.

use super::{DEVICE_KEY_LEN, Error, Result, Revoked, Store, handle_key, write_device_key};
use crate::credential::DeviceId;
use rusqlite::{Connection, ErrorCode, OpenFlags, TransactionBehavior, params};
use std::{
    collections::VecDeque,
    num::NonZeroUsize,
    path::{Path, PathBuf},
    sync::{
        Arc, Condvar, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicUsize, Ordering},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use tokio::sync::oneshot;

const SCHEMA: &str = "
    CREATE TABLE IF NOT EXISTS revoked (
        id TEXT PRIMARY KEY NOT NULL,
        until_s INTEGER NOT NULL
    ) WITHOUT ROWID;
";

const BUSY_TIMEOUT: Duration = Duration::from_secs(10);
const WAL_OPEN_RETRY_TIMEOUT: Duration = Duration::from_secs(10);
const WAL_OPEN_RETRY_DELAY: Duration = Duration::from_millis(10);

const IDLE_CHECKPOINT_DELAY: Duration = Duration::from_millis(100);
const WAL_STAT_INTERVAL_COMMITS: u64 = 16;
const PENDING_WRAP_RETRY_COMMITS: u64 = 16;
const WAL_CHECKPOINT_BYTES: u64 = 3 * 1024 * 1024;
const CHECKPOINT_EVERY_COMMITS: u64 = 256;

const MIN_READERS: usize = 2;
/// Small bounded reader pool: more concurrent connections on a single WAL
/// `-shm` file contend on SQLite's `unixShmLock` mutex for microsecond point
/// lookups, hurting both throughput and tail latency.
const MAX_READERS: usize = 2;
const MAX_READ_BATCH: usize = 32;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
struct WalCheckpoint {
    busy: i64,
    log_frames: i64,
    checkpointed_frames: i64,
}

#[derive(Clone)]
pub struct Sqlite {
    inner: Arc<SqliteInner>,
}

struct SqliteInner {
    readers: ReaderPool,
    writer: Writer,
}

impl Drop for SqliteInner {
    fn drop(&mut self) {
        // Close every read-only connection before stopping the writer so the
        // writer's final `wal_checkpoint(TRUNCATE)` sees no local readers.
        self.readers.shutdown();
        self.writer.shutdown();
    }
}

impl Sqlite {
    /// Opens or creates the database at `path`. Blocking file I/O.
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        Self::open_with_readers(path, default_reader_count())
    }

    pub(crate) fn open_with_readers(path: impl AsRef<Path>, reader_count: usize) -> Result<Self> {
        let path = path.as_ref();
        let reader_count = reader_count.clamp(1, 8);

        let writer_connection = open_writer_connection(path)?;
        let mut reader_connections = Vec::with_capacity(reader_count);
        for _ in 0..reader_count {
            reader_connections.push(open_read_only_connection(path)?);
        }

        let readers = ReaderPool::start(reader_connections)?;
        let writer = Writer::start(writer_connection)?;
        Ok(Self {
            inner: Arc::new(SqliteInner { readers, writer }),
        })
    }

    #[cfg(test)]
    pub(crate) fn reader_count(&self) -> usize {
        self.inner.readers.workers.len()
    }
}

impl Store for Sqlite {
    async fn revoke(&self, what: &Revoked, until_s: u64) -> Result<()> {
        let key = what.key();
        let until_s = i64::try_from(until_s).unwrap_or(i64::MAX);
        let (reply_tx, reply_rx) = oneshot::channel();
        self.inner.writer.enqueue(WriteOp::Revoke {
            key,
            until_s,
            reply: reply_tx,
        })?;
        reply_rx.await.map_err(|_| Error::SqliteClosed)?
    }

    async fn is_revoked(&self, device: DeviceId, handle: &str) -> Result<bool> {
        let handle_key = handle_key(handle);
        let (reply_tx, reply_rx) = oneshot::channel();
        self.inner.readers.enqueue(ReadTask {
            device,
            handle_key,
            reply: reply_tx,
        })?;
        reply_rx.await.map_err(|_| Error::SqliteClosed)?
    }

    async fn purge(&self, now_s: u64) -> Result<usize> {
        let now_s = i64::try_from(now_s).unwrap_or(i64::MAX);
        let (reply_tx, reply_rx) = oneshot::channel();
        self.inner.writer.enqueue(WriteOp::Purge {
            now_s,
            reply: reply_tx,
        })?;
        reply_rx.await.map_err(|_| Error::SqliteClosed)?
    }
}

fn default_reader_count() -> usize {
    thread::available_parallelism()
        .map(NonZeroUsize::get)
        .unwrap_or(4)
        .clamp(MIN_READERS, MAX_READERS)
}

fn lock_unpoisoned<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn is_busy(error: &rusqlite::Error) -> bool {
    matches!(
        error.sqlite_error_code(),
        Some(ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked)
    )
}

/// Enable WAL mode without failing on simultaneous first-open races, where
/// SQLite returns `SQLITE_BUSY` immediately instead of waiting `busy_timeout`.
fn enable_wal(connection: &Connection) -> rusqlite::Result<()> {
    let deadline = Instant::now() + WAL_OPEN_RETRY_TIMEOUT;
    loop {
        match connection.pragma_query_value::<String, _>(None, "journal_mode", |row| row.get(0)) {
            Ok(mode) if mode.eq_ignore_ascii_case("wal") => return Ok(()),
            Ok(_) => {}
            Err(error) if is_busy(&error) && Instant::now() < deadline => {
                thread::sleep(WAL_OPEN_RETRY_DELAY);
                continue;
            }
            Err(error) => return Err(error),
        }
        match connection.pragma_update(None, "journal_mode", "WAL") {
            Ok(()) => return Ok(()),
            Err(error) if is_busy(&error) && Instant::now() < deadline => {
                thread::sleep(WAL_OPEN_RETRY_DELAY);
            }
            Err(error) => return Err(error),
        }
    }
}

fn open_writer_connection(path: &Path) -> Result<Connection> {
    let mut connection = Connection::open(path)?;
    // Acquire the write reservation up front so concurrent openers/writers
    // wait on `busy_timeout` instead of hitting un-retryable WAL snapshot
    // upgrades.
    connection.set_transaction_behavior(TransactionBehavior::Immediate);
    connection.busy_timeout(BUSY_TIMEOUT)?;
    enable_wal(&connection)?;
    connection.pragma_update(None, "synchronous", "NORMAL")?;
    // The dedicated writer thread owns WAL checkpointing so commits never
    // stall unexpectedly on an automatic checkpoint fsync.
    connection.pragma_update(None, "wal_autocheckpoint", 0i64)?;
    let tx = connection.transaction()?;
    tx.execute_batch(SCHEMA)?;
    tx.commit()?;
    Ok(connection)
}

fn open_read_only_connection(path: &Path) -> Result<Connection> {
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let mut connection = Connection::open_with_flags(path, flags)?;
    connection.set_transaction_behavior(TransactionBehavior::Deferred);
    connection.busy_timeout(BUSY_TIMEOUT)?;
    connection.pragma_update(None, "query_only", "ON")?;
    Ok(connection)
}

fn wal_checkpoint(connection: &Connection, mode: &str) -> rusqlite::Result<WalCheckpoint> {
    let sql = format!("PRAGMA wal_checkpoint({mode})");
    connection.query_row(&sql, [], |row| {
        Ok(WalCheckpoint {
            busy: row.get(0)?,
            log_frames: row.get(1)?,
            checkpointed_frames: row.get(2)?,
        })
    })
}

fn run_passive_checkpoint(connection: &Connection) -> Option<WalCheckpoint> {
    match wal_checkpoint(connection, "PASSIVE") {
        Ok(checkpoint) => Some(checkpoint),
        Err(error) => {
            tracing::warn!(%error, "SQLite writer passive WAL checkpoint failed");
            None
        }
    }
}

/// Run `PRAGMA wal_checkpoint(TRUNCATE)` without waiting on `busy_timeout`.
///
/// If an external reader is mid-query during shutdown, returns immediately and
/// falls back to a non-blocking `PASSIVE` checkpoint so shutdown never stalls.
fn wal_checkpoint_truncate_nowait(connection: &Connection) -> rusqlite::Result<WalCheckpoint> {
    let _ = connection.busy_timeout(Duration::ZERO);
    let result = wal_checkpoint(connection, "TRUNCATE");
    let _ = connection.busy_timeout(BUSY_TIMEOUT);
    match result {
        Ok(cp) if cp.busy == 0 => Ok(cp),
        Ok(_) | Err(_) => wal_checkpoint(connection, "PASSIVE"),
    }
}

enum WriteOp {
    Revoke {
        key: String,
        until_s: i64,
        reply: oneshot::Sender<Result<()>>,
    },
    Purge {
        now_s: i64,
        reply: oneshot::Sender<Result<usize>>,
    },
}

struct WriterQueue {
    pending: VecDeque<WriteOp>,
    idle: bool,
    stopped: bool,
}

struct WriterState {
    queue: Mutex<WriterQueue>,
    wake: Condvar,
}

struct Writer {
    state: Arc<WriterState>,
    handle: Option<JoinHandle<()>>,
}

impl Writer {
    fn start(connection: Connection) -> Result<Self> {
        let state = Arc::new(WriterState {
            queue: Mutex::new(WriterQueue {
                pending: VecDeque::new(),
                idle: false,
                stopped: false,
            }),
            wake: Condvar::new(),
        });
        let worker_state = state.clone();
        let handle = thread::Builder::new()
            .name("push-relay-sqlite-writer".to_owned())
            .spawn(move || run_writer(connection, &worker_state))
            .map_err(Error::SqliteWorkerSpawn)?;
        Ok(Self {
            state,
            handle: Some(handle),
        })
    }

    fn enqueue(&self, op: WriteOp) -> Result<()> {
        let should_wake = {
            let mut queue = lock_unpoisoned(&self.state.queue);
            if queue.stopped {
                return Err(Error::SqliteClosed);
            }
            queue.pending.push_back(op);
            queue.idle
        };
        if should_wake {
            self.state.wake.notify_one();
        }
        Ok(())
    }

    fn shutdown(&mut self) {
        {
            let mut queue = lock_unpoisoned(&self.state.queue);
            queue.stopped = true;
        }
        self.state.wake.notify_all();
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for Writer {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn run_writer(mut connection: Connection, state: &WriterState) {
    let wal_path = connection
        .path()
        .filter(|path| !path.is_empty())
        .map(|path| PathBuf::from(format!("{path}-wal")));
    let mut dirty_commits = 0u64;
    let mut commits_since_stat = 0u64;
    let mut pending_wrap = false;

    loop {
        let next = {
            let mut queue = lock_unpoisoned(&state.queue);
            loop {
                if let Some(op) = queue.pending.pop_front() {
                    queue.idle = false;
                    break Some(op);
                }
                if queue.stopped {
                    queue.idle = false;
                    break None;
                }
                queue.idle = true;
                if dirty_commits > 0 {
                    let (guard, timeout) = state
                        .wake
                        .wait_timeout(queue, IDLE_CHECKPOINT_DELAY)
                        .unwrap_or_else(PoisonError::into_inner);
                    queue = guard;
                    if timeout.timed_out() && queue.pending.is_empty() && !queue.stopped {
                        queue.idle = false;
                        drop(queue);
                        if let Some(cp) = run_passive_checkpoint(&connection) {
                            if cp.checkpointed_frames >= cp.log_frames && cp.busy == 0 {
                                dirty_commits = 0;
                                commits_since_stat = 0;
                                pending_wrap = false;
                            } else {
                                dirty_commits = 0;
                                pending_wrap = true;
                            }
                        } else {
                            dirty_commits = 0;
                        }
                        queue = lock_unpoisoned(&state.queue);
                    }
                } else {
                    queue = state
                        .wake
                        .wait(queue)
                        .unwrap_or_else(PoisonError::into_inner);
                }
            }
        };

        let Some(op) = next else {
            break;
        };

        let committed = execute_write(&mut connection, op);
        if committed {
            dirty_commits += 1;
            commits_since_stat += 1;
        }

        let should_checkpoint = if let Some(path) = &wal_path {
            if pending_wrap && commits_since_stat >= PENDING_WRAP_RETRY_COMMITS {
                commits_since_stat = 0;
                true
            } else if commits_since_stat >= WAL_STAT_INTERVAL_COMMITS {
                commits_since_stat = 0;
                std::fs::metadata(path).is_ok_and(|meta| meta.len() >= WAL_CHECKPOINT_BYTES)
            } else {
                false
            }
        } else {
            dirty_commits >= CHECKPOINT_EVERY_COMMITS
        };

        if should_checkpoint && let Some(cp) = run_passive_checkpoint(&connection) {
            if cp.checkpointed_frames >= cp.log_frames && cp.busy == 0 {
                dirty_commits = 0;
                pending_wrap = false;
            } else {
                pending_wrap = true;
            }
        }
    }

    if let Err(error) = wal_checkpoint_truncate_nowait(&connection) {
        tracing::warn!(%error, "SQLite writer shutdown WAL truncate checkpoint failed");
    }
}

fn execute_write(connection: &mut Connection, op: WriteOp) -> bool {
    match op {
        WriteOp::Revoke {
            key,
            until_s,
            reply,
        } => {
            let result = execute_revoke(connection, &key, until_s);
            let committed = result.is_ok();
            let _ = reply.send(result);
            committed
        }
        WriteOp::Purge { now_s, reply } => {
            let result = execute_purge(connection, now_s);
            let committed = result.is_ok();
            let _ = reply.send(result);
            committed
        }
    }
}

fn execute_revoke(connection: &mut Connection, key: &str, until_s: i64) -> Result<()> {
    let tx = connection.transaction()?;
    {
        let mut stmt = tx.prepare_cached(
            "INSERT INTO revoked (id, until_s) VALUES (?1, ?2)
             ON CONFLICT (id) DO UPDATE SET until_s = max(until_s, ?2)",
        )?;
        stmt.execute(params![key, until_s])?;
    }
    tx.commit()?;
    Ok(())
}

fn execute_purge(connection: &mut Connection, now_s: i64) -> Result<usize> {
    let tx = connection.transaction()?;
    let removed = {
        let mut stmt = tx.prepare_cached("DELETE FROM revoked WHERE until_s <= ?1")?;
        stmt.execute(params![now_s])?
    };
    tx.commit()?;
    Ok(removed)
}

struct ReadTask {
    device: DeviceId,
    handle_key: String,
    reply: oneshot::Sender<Result<bool>>,
}

struct ReaderQueue {
    pending: VecDeque<ReadTask>,
    idle: bool,
    stopped: bool,
}

struct ReaderWorkerState {
    queue: Mutex<ReaderQueue>,
    wake: Condvar,
}

struct ReaderWorker {
    state: Arc<ReaderWorkerState>,
    handle: Option<JoinHandle<()>>,
}

struct ReaderPool {
    workers: Vec<ReaderWorker>,
    next: AtomicUsize,
}

impl ReaderPool {
    fn start(connections: Vec<Connection>) -> Result<Self> {
        let mut pool = Self {
            workers: Vec::with_capacity(connections.len()),
            next: AtomicUsize::new(0),
        };
        for (idx, connection) in connections.into_iter().enumerate() {
            let state = Arc::new(ReaderWorkerState {
                queue: Mutex::new(ReaderQueue {
                    pending: VecDeque::new(),
                    idle: false,
                    stopped: false,
                }),
                wake: Condvar::new(),
            });
            let worker_state = state.clone();
            let handle = thread::Builder::new()
                .name(format!("push-relay-sqlite-reader-{idx}"))
                .spawn(move || run_reader(connection, &worker_state))
                .map_err(Error::SqliteWorkerSpawn)?;
            pool.workers.push(ReaderWorker {
                state,
                handle: Some(handle),
            });
        }
        Ok(pool)
    }

    fn enqueue(&self, task: ReadTask) -> Result<()> {
        let idx = self.next.fetch_add(1, Ordering::Relaxed) % self.workers.len();
        let worker = &self.workers[idx];
        let should_wake = {
            let mut queue = lock_unpoisoned(&worker.state.queue);
            if queue.stopped {
                return Err(Error::SqliteClosed);
            }
            queue.pending.push_back(task);
            queue.idle
        };
        if should_wake {
            worker.state.wake.notify_one();
        }
        Ok(())
    }

    fn shutdown(&mut self) {
        for worker in &self.workers {
            let mut queue = lock_unpoisoned(&worker.state.queue);
            queue.stopped = true;
            worker.state.wake.notify_all();
        }
        for worker in &mut self.workers {
            if let Some(handle) = worker.handle.take() {
                let _ = handle.join();
            }
        }
    }
}

impl Drop for ReaderPool {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn run_reader(mut connection: Connection, state: &ReaderWorkerState) {
    let mut device_key = String::with_capacity(DEVICE_KEY_LEN);
    let mut batch = Vec::with_capacity(MAX_READ_BATCH);
    loop {
        batch.clear();
        {
            let mut queue = lock_unpoisoned(&state.queue);
            loop {
                while batch.len() < MAX_READ_BATCH
                    && let Some(task) = queue.pending.pop_front()
                {
                    if !task.reply.is_closed() {
                        batch.push(task);
                    }
                }
                if !batch.is_empty() {
                    queue.idle = false;
                    break;
                }
                if queue.stopped {
                    queue.idle = false;
                    return;
                }
                queue.idle = true;
                queue = state
                    .wake
                    .wait(queue)
                    .unwrap_or_else(PoisonError::into_inner);
            }
        }

        if batch.len() == 1 {
            if let Some(task) = batch.pop() {
                device_key.clear();
                write_device_key(task.device, &mut device_key);
                let result = query_is_revoked(&connection, &device_key, &task.handle_key);
                let _ = task.reply.send(result);
            }
            continue;
        }

        // All tasks in `batch` were enqueued before this `DEFERRED` read
        // transaction begins, so sharing one short snapshot preserves strict
        // read-after-write visibility while amortizing WAL-index read locks.
        if run_read_batch(&mut connection, &mut batch, &mut device_key).is_ok() {
            continue;
        }

        // Fall back to individual queries so each caller receives the real
        // typed `rusqlite::Error`.
        for task in batch.drain(..) {
            if task.reply.is_closed() {
                continue;
            }
            device_key.clear();
            write_device_key(task.device, &mut device_key);
            let result = query_is_revoked(&connection, &device_key, &task.handle_key);
            let _ = task.reply.send(result);
        }
    }
}

fn run_read_batch(
    connection: &mut Connection,
    batch: &mut Vec<ReadTask>,
    device_key: &mut String,
) -> rusqlite::Result<()> {
    let tx = connection.transaction()?;
    {
        let mut stmt =
            tx.prepare_cached("SELECT EXISTS (SELECT 1 FROM revoked WHERE id IN (?1, ?2))")?;
        for task in batch.drain(..) {
            if task.reply.is_closed() {
                continue;
            }
            device_key.clear();
            write_device_key(task.device, device_key);
            let result = stmt
                .query_row(params![device_key.as_str(), task.handle_key], |row| {
                    row.get(0)
                })
                .map_err(Error::from);
            let _ = task.reply.send(result);
        }
    }
    tx.commit()
}

fn query_is_revoked(connection: &Connection, device_key: &str, handle_key: &str) -> Result<bool> {
    let mut stmt =
        connection.prepare_cached("SELECT EXISTS (SELECT 1 FROM revoked WHERE id IN (?1, ?2))")?;
    let revoked = stmt.query_row(params![device_key, handle_key], |row| row.get(0))?;
    Ok(revoked)
}
