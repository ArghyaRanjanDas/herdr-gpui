//! Single prioritized writer thread for `traces.sqlite3`.
//!
//! Inside a running application process, [`StoreWriter`] owns the sole
//! read-write [`Store`] connection so in-process threads never contend on
//! SQLite's write lock. Interactive mutations (such as device-tag publishes)
//! run on the `write_high` lane, which always drains ahead of background
//! `write_low` batches (session scans and peer replication).
//!
//! Every committed write increments a monotonic [`AtomicU64`] generation and
//! notifies registered commit subscribers. Between idle or low-lane batch
//! boundaries the writer runs non-blocking `PRAGMA wal_checkpoint(PASSIVE)` to
//! keep WAL growth bounded, and on clean shutdown it runs
//! `PRAGMA wal_checkpoint(TRUNCATE)` without waiting on readers.

use crate::{Error, Result, Store, WalCheckpoint};
use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

/// Wait this long after going idle before running a non-blocking WAL checkpoint.
const IDLE_CHECKPOINT_DELAY: Duration = Duration::from_millis(100);
/// Inspect the WAL file size every few low-lane commits (`stat` ~1 us).
const WAL_STAT_INTERVAL_COMMITS: u64 = 4;
/// Trigger a passive WAL checkpoint once the WAL file grows by or reaches this
/// size (3 MiB), keeping WAL growth bounded without thrashing on every commit
/// after a passive wrap leaves the file's allocated length at ~3 MiB.
const WAL_CHECKPOINT_BYTES: u64 = 3 * 1024 * 1024;
/// Hard WAL cap (8 MiB): if continuous reader saturation prevents passive
/// checkpoints from wrapping the WAL to frame 0, run a brief bounded `RESTART`
/// checkpoint on the low-priority lane to reclaim the WAL cleanly.
const WAL_HARD_CAP_BYTES: u64 = 8 * 1024 * 1024;
/// Maximum wait for a bounded `RESTART` checkpoint when above `WAL_HARD_CAP_BYTES`.
const RESTART_CHECKPOINT_TIMEOUT: Duration = Duration::from_millis(25);
/// Approximate page frame threshold matching `WAL_CHECKPOINT_BYTES` (4 KiB pages).
const WAL_CHECKPOINT_FRAMES: i64 = 768;
/// Minimum dirty commits before re-running a passive checkpoint against an
/// already-wrapped WAL file of size >= `WAL_CHECKPOINT_BYTES`.
const CHECKPOINT_MIN_DIRTY_COMMITS: u64 = 32;
/// Commits to wait before retrying a passive checkpoint after a reader pinned
/// an earlier snapshot.
const PENDING_WRAP_RETRY_COMMITS: u64 = 4;
/// Fallback commit threshold when the database has no file path (in-memory).
const CHECKPOINT_EVERY_COMMITS: u64 = 256;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Priority {
    High,
    Low,
}

type TaskFn = Box<dyn FnOnce(&mut Store, &State) -> bool + Send>;

struct Task {
    /// Returns true if the operation committed (`Ok`), advancing the generation
    /// and notifying subscribers before replying to the caller.
    run: TaskFn,
}

struct Queues {
    high: VecDeque<Task>,
    low: VecDeque<Task>,
    stopped: bool,
    finished: bool,
}

type Subscriber = Arc<dyn Fn(u64) + Send + Sync>;

struct State {
    queues: Mutex<Queues>,
    wake: Condvar,
    done: Condvar,
    generation: AtomicU64,
    subscribers: Mutex<Vec<(u64, Subscriber)>>,
    next_subscriber: AtomicU64,
}

/// Owns the single in-process read-write [`Store`] worker thread.
///
/// Dropping [`StoreWriter`] drops queued low-priority writes, drains queued
/// high-priority writes, executes a clean `PRAGMA wal_checkpoint(TRUNCATE)`
/// (falling back to `PASSIVE` if a reader is active), and joins the worker.
pub struct StoreWriter {
    state: Arc<State>,
    worker: Option<JoinHandle<()>>,
}

/// Cloneable handle for submitting prioritized writes to [`StoreWriter`].
#[derive(Clone)]
pub struct StoreWriterHandle {
    state: Arc<State>,
}

impl std::fmt::Debug for StoreWriter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StoreWriter")
            .field("generation", &self.generation())
            .finish()
    }
}

impl std::fmt::Debug for StoreWriterHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StoreWriterHandle")
            .field("generation", &self.generation())
            .finish()
    }
}

impl StoreWriter {
    /// Opens `path` (running any pending schema migrations and enabling WAL
    /// mode synchronously) and moves the connection onto the dedicated writer
    /// thread.
    pub fn start(path: &Path) -> Result<Self> {
        let store = Store::open(path)?;
        Self::from_store(store)
    }

    /// Moves an already-opened read-write [`Store`] onto a dedicated writer
    /// thread.
    pub fn from_store(store: Store) -> Result<Self> {
        let state = Arc::new(State {
            queues: Mutex::new(Queues {
                high: VecDeque::new(),
                low: VecDeque::new(),
                stopped: false,
                finished: false,
            }),
            wake: Condvar::new(),
            done: Condvar::new(),
            generation: AtomicU64::new(0),
            subscribers: Mutex::new(Vec::new()),
            next_subscriber: AtomicU64::new(1),
        });
        let worker_state = Arc::clone(&state);
        let worker = thread::Builder::new()
            .name("sheprd-traces-writer".into())
            .spawn(move || run_writer(store, &worker_state))
            .map_err(|source| Error::Io {
                path: PathBuf::from("sheprd-traces-writer"),
                source,
            })?;
        Ok(Self {
            state,
            worker: Some(worker),
        })
    }

    /// Clones a handle that can submit high- or low-priority writes from any
    /// thread.
    pub fn handle(&self) -> StoreWriterHandle {
        StoreWriterHandle {
            state: Arc::clone(&self.state),
        }
    }

    /// Monotonic commit generation incremented after every successful write.
    pub fn generation(&self) -> u64 {
        self.state.generation.load(Ordering::Acquire)
    }

    /// Explicitly drains high-priority writes, checkpoints the WAL, and stops
    /// the worker.
    pub fn shutdown(mut self) {
        self.stop_and_join();
    }

    /// Bounded shutdown that drops queued `write_low` work immediately, lets
    /// queued `write_high` mutations and a zero-wait WAL checkpoint finish up
    /// to `timeout`, and then detaches so app quit never hangs on slow I/O.
    pub fn shutdown_fast(&mut self, timeout: Duration) {
        let mut queues = self
            .state
            .queues
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        queues.stopped = true;
        queues.low.clear();
        self.state.wake.notify_all();
        let deadline = Instant::now() + timeout;
        while !queues.finished {
            let Some(remaining) = deadline.checked_duration_since(Instant::now()) else {
                break;
            };
            let (guard, wait) = self
                .state
                .done
                .wait_timeout(queues, remaining)
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            queues = guard;
            if wait.timed_out() {
                break;
            }
        }
        let finished = queues.finished;
        drop(queues);
        if let Some(worker) = self.worker.take()
            && finished
        {
            let _ = worker.join();
        }
        // When `finished` is false, `worker` was taken and dropped above
        // (detaching the thread) so a subsequent `Drop` cannot block past `timeout`.
    }

    fn stop_and_join(&mut self) {
        {
            let mut queues = self
                .state
                .queues
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            queues.stopped = true;
            queues.low.clear();
        }
        self.state.wake.notify_all();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

impl Drop for StoreWriter {
    fn drop(&mut self) {
        self.stop_and_join();
    }
}

impl StoreWriterHandle {
    /// Submits an interactive mutation on the strict high-priority lane.
    ///
    /// Always drained ahead of queued `write_low` tasks.
    pub fn write_high<T, F>(&self, op: F) -> Result<T>
    where
        T: Send + 'static,
        F: FnOnce(&mut Store) -> Result<T> + Send + 'static,
    {
        self.submit(Priority::High, op)
    }

    /// Submits a bounded background write batch on the low-priority lane.
    pub fn write_low<T, F>(&self, op: F) -> Result<T>
    where
        T: Send + 'static,
        F: FnOnce(&mut Store) -> Result<T> + Send + 'static,
    {
        self.submit(Priority::Low, op)
    }

    /// Requests a non-blocking passive WAL checkpoint on the low-priority lane.
    pub fn wal_checkpoint_passive(&self) -> Result<WalCheckpoint> {
        self.write_low(|store| store.wal_checkpoint_passive())
    }

    /// Current monotonic commit generation.
    pub fn generation(&self) -> u64 {
        self.state.generation.load(Ordering::Acquire)
    }

    /// Registers a wake callback invoked with the new generation after each
    /// successful commit. Returns a subscription token for [`Self::unsubscribe`].
    pub fn subscribe(&self, callback: impl Fn(u64) + Send + Sync + 'static) -> u64 {
        let id = self.state.next_subscriber.fetch_add(1, Ordering::Relaxed);
        let mut subscribers = self
            .state
            .subscribers
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        subscribers.push((id, Arc::new(callback)));
        id
    }

    /// Removes a previously registered commit subscriber.
    pub fn unsubscribe(&self, id: u64) {
        let mut subscribers = self
            .state
            .subscribers
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        subscribers.retain(|(entry_id, _)| *entry_id != id);
    }

    fn submit<T, F>(&self, priority: Priority, op: F) -> Result<T>
    where
        T: Send + 'static,
        F: FnOnce(&mut Store) -> Result<T> + Send + 'static,
    {
        let (reply_tx, reply_rx) = mpsc::sync_channel(1);
        let task = Task {
            run: Box::new(move |store: &mut Store, state: &State| {
                let result = op(store);
                let ok = result.is_ok();
                if ok {
                    let generation = state.generation.fetch_add(1, Ordering::AcqRel) + 1;
                    notify_subscribers(state, generation);
                }
                let _ = reply_tx.send(result);
                ok
            }),
        };
        {
            let mut queues = self
                .state
                .queues
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if queues.stopped {
                return Err(Error::WriterStopped);
            }
            match priority {
                Priority::High => queues.high.push_back(task),
                Priority::Low => queues.low.push_back(task),
            }
        }
        self.state.wake.notify_one();
        reply_rx.recv().map_err(|_| Error::WriterStopped)?
    }
}

struct ExitGuard<'a>(&'a State);

impl Drop for ExitGuard<'_> {
    fn drop(&mut self) {
        let mut queues = self
            .0
            .queues
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        queues.stopped = true;
        queues.high.clear();
        queues.low.clear();
        queues.finished = true;
        drop(queues);
        self.0.done.notify_all();
    }
}

fn run_writer(mut store: Store, state: &State) {
    let _exit = ExitGuard(state);
    // StoreWriter owns WAL checkpointing so an interactive `write_high`
    // commit never unexpectedly triggers SQLite's automatic checkpoint fsync.
    let _ = store
        .connection
        .pragma_update(None, "wal_autocheckpoint", 0i64);
    let wal_path = store
        .connection
        .path()
        .filter(|path| !path.is_empty())
        .map(|path| PathBuf::from(format!("{path}-wal")));
    let mut dirty_commits = 0u64;
    let mut commits_since_stat = 0u64;
    let mut commits_since_checkpoint = 0u64;
    let mut wal_baseline_bytes = wal_path
        .as_deref()
        .and_then(|path| std::fs::metadata(path).ok())
        .map_or(0, |meta| meta.len());
    let mut pending_wrap = false;

    loop {
        let next = {
            let mut queues = state
                .queues
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            loop {
                if let Some(task) = queues.high.pop_front() {
                    break Some((Priority::High, task));
                }
                if queues.stopped {
                    queues.low.clear();
                    break None;
                }
                if let Some(task) = queues.low.pop_front() {
                    break Some((Priority::Low, task));
                }
                if dirty_commits > 0 {
                    let (guard, timeout) = state
                        .wake
                        .wait_timeout(queues, IDLE_CHECKPOINT_DELAY)
                        .unwrap_or_else(|poisoned| poisoned.into_inner());
                    queues = guard;
                    if timeout.timed_out() && queues.high.is_empty() && queues.low.is_empty() {
                        drop(queues);
                        if let Ok(cp) = store.wal_checkpoint_truncate_nowait() {
                            if cp.checkpointed_frames >= cp.log_frames {
                                dirty_commits = 0;
                                pending_wrap = false;
                            } else {
                                pending_wrap = true;
                            }
                            commits_since_checkpoint = 0;
                            wal_baseline_bytes = wal_path
                                .as_deref()
                                .and_then(|path| std::fs::metadata(path).ok())
                                .map_or(0, |meta| meta.len());
                        }
                        queues = state
                            .queues
                            .lock()
                            .unwrap_or_else(|poisoned| poisoned.into_inner());
                    }
                } else {
                    queues = state
                        .wake
                        .wait(queues)
                        .unwrap_or_else(|poisoned| poisoned.into_inner());
                }
            }
        };

        let Some((priority, task)) = next else {
            break;
        };

        let committed = (task.run)(&mut store, state);

        if committed {
            dirty_commits += 1;
            commits_since_stat += 1;
            commits_since_checkpoint += 1;
        }

        let wal_len = if let Some(path) = &wal_path
            && (commits_since_stat >= WAL_STAT_INTERVAL_COMMITS
                || (pending_wrap && commits_since_checkpoint >= PENDING_WRAP_RETRY_COMMITS))
        {
            commits_since_stat = 0;
            std::fs::metadata(path).ok().map(|meta| meta.len())
        } else {
            None
        };

        let should_checkpoint = if wal_path.is_some() {
            if pending_wrap && commits_since_checkpoint >= PENDING_WRAP_RETRY_COMMITS {
                true
            } else if let Some(len) = wal_len {
                len >= wal_baseline_bytes.saturating_add(WAL_CHECKPOINT_BYTES)
                    || (dirty_commits >= CHECKPOINT_MIN_DIRTY_COMMITS
                        && len >= WAL_CHECKPOINT_BYTES)
            } else {
                false
            }
        } else {
            dirty_commits >= CHECKPOINT_EVERY_COMMITS
        };

        if should_checkpoint && priority == Priority::Low {
            let high_waiting = {
                let queues = state
                    .queues
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                !queues.high.is_empty()
            };
            if !high_waiting {
                let over_hard_cap = wal_len.is_some_and(|len| len >= WAL_HARD_CAP_BYTES);
                let checkpoint = if over_hard_cap {
                    store.wal_checkpoint_restart_bounded(RESTART_CHECKPOINT_TIMEOUT)
                } else {
                    store.wal_checkpoint_passive()
                };
                if let Ok(cp) = checkpoint {
                    commits_since_checkpoint = 0;
                    let wrapped = cp.busy == 0
                        && cp.checkpointed_frames >= cp.log_frames
                        && (over_hard_cap || cp.log_frames <= WAL_CHECKPOINT_FRAMES);
                    if wrapped {
                        dirty_commits = 0;
                        pending_wrap = false;
                        wal_baseline_bytes = wal_path
                            .as_deref()
                            .and_then(|path| std::fs::metadata(path).ok())
                            .map_or(0, |meta| meta.len());
                    } else {
                        // A short-lived reader held an earlier snapshot; retry soon so
                        // the WAL wraps back to frame 0 instead of growing unboundedly.
                        pending_wrap = true;
                    }
                }
            }
        }
    }

    let _ = store.wal_checkpoint_truncate_nowait();
}

fn notify_subscribers(state: &State, generation: u64) {
    let callbacks: Vec<Subscriber> = {
        let subscribers = state
            .subscribers
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        subscribers.iter().map(|(_, cb)| Arc::clone(cb)).collect()
    };
    for callback in callbacks {
        callback(generation);
    }
}
