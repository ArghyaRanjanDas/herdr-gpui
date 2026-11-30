//! Explicit WAL checkpoint management for the orchestrator worker thread.
//!
//! Disables `wal_autocheckpoint` on the worker's own read-write [`Store`] so
//! sync writes never unexpectedly stall on SQLite's automatic checkpoint fsync,
//! runs non-blocking `PASSIVE` checkpoints after bounded new WAL work or when
//! the worker is idle, and runs a zero-wait `TRUNCATE` checkpoint on clean
//! shutdown.

use super::{Access, Store};
use std::path::PathBuf;

/// Trigger a passive WAL checkpoint once new WAL growth since the last
/// checkpoint reaches 3 MiB.
const WAL_CHECKPOINT_BYTES: u64 = 3 * 1024 * 1024;
/// Trigger a passive WAL checkpoint after this many commits even when writes
/// reuse an already-allocated WAL file without growing it on disk.
const CHECKPOINT_EVERY_COMMITS: u64 = 32;
/// Retry passive wrap after this many commits when a reader held an older snapshot.
const RETRY_WRAP_COMMITS: u64 = 4;

#[derive(Default)]
pub(super) struct WalMaintainer {
    wal_path: Option<PathBuf>,
    last_wal_bytes: u64,
    dirty_commits: u64,
    commits_since_retry: u64,
    pending_wrap: bool,
}

impl WalMaintainer {
    /// Configures `store` for worker-managed WAL checkpointing when writable.
    pub(super) fn attach(&mut self, store: &Store) {
        self.reset();
        if store.access() != Access::ReadWrite {
            return;
        }
        if let Err(error) = store.set_wal_autocheckpoint(0) {
            tracing::warn!(%error, "Cannot disable wal_autocheckpoint on orchestrator worker");
        }
        self.wal_path = store.wal_path();
        self.last_wal_bytes = self.wal_len();
    }

    pub(super) fn mark_dirty(&mut self) {
        self.dirty_commits = self.dirty_commits.saturating_add(1);
        self.commits_since_retry = self.commits_since_retry.saturating_add(1);
    }

    /// Runs a passive checkpoint after a sync commit when new WAL growth since
    /// the last checkpoint reaches [`WAL_CHECKPOINT_BYTES`], when commit count
    /// reaches [`CHECKPOINT_EVERY_COMMITS`], or after [`RETRY_WRAP_COMMITS`]
    /// when a previous checkpoint was partially blocked by a reader.
    pub(super) fn checkpoint_if_due(&mut self, store: Option<&Store>) -> bool {
        let Some(store) = store.filter(|store| store.access() == Access::ReadWrite) else {
            return false;
        };
        if self.dirty_commits == 0 {
            return false;
        }
        let current_bytes = self.wal_len();
        if current_bytes < self.last_wal_bytes {
            // Another connection truncated the WAL since our last checkpoint.
            self.last_wal_bytes = 0;
        }
        let due = if self.pending_wrap {
            self.commits_since_retry >= RETRY_WRAP_COMMITS
        } else {
            let new_wal_bytes = current_bytes.saturating_sub(self.last_wal_bytes);
            self.dirty_commits >= CHECKPOINT_EVERY_COMMITS || new_wal_bytes >= WAL_CHECKPOINT_BYTES
        };
        if due {
            self.run_passive(store);
        }
        due
    }

    /// Runs a non-blocking passive checkpoint while the worker is idle.
    pub(super) fn checkpoint_on_idle(&mut self, store: Option<&Store>) {
        if self.dirty_commits == 0 {
            return;
        }
        let Some(store) = store.filter(|store| store.access() == Access::ReadWrite) else {
            return;
        };
        self.run_passive(store);
    }

    /// Runs a zero-wait `TRUNCATE` checkpoint (falling back to `PASSIVE`)
    /// before closing or replacing the worker's [`Store`].
    pub(super) fn checkpoint_on_shutdown(&mut self, store: Option<&Store>) {
        let Some(store) = store.filter(|store| store.access() == Access::ReadWrite) else {
            self.reset();
            return;
        };
        if let Err(error) = store.wal_checkpoint_truncate_nowait() {
            tracing::debug!(%error, "Orchestrator shutdown WAL checkpoint failed");
        }
        self.reset();
    }

    fn run_passive(&mut self, store: &Store) {
        self.commits_since_retry = 0;
        match store.wal_checkpoint_passive() {
            Ok(checkpoint) => {
                self.last_wal_bytes = self.wal_len();
                if checkpoint.checkpointed_frames >= checkpoint.log_frames {
                    self.dirty_commits = 0;
                    self.pending_wrap = false;
                } else {
                    self.pending_wrap = true;
                }
            }
            Err(error) => {
                self.pending_wrap = true;
                tracing::debug!(%error, "Orchestrator passive WAL checkpoint failed");
            }
        }
    }

    fn wal_len(&self) -> u64 {
        self.wal_path
            .as_ref()
            .and_then(|path| std::fs::metadata(path).ok())
            .map_or(0, |meta| meta.len())
    }

    fn reset(&mut self) {
        self.wal_path = None;
        self.last_wal_bytes = 0;
        self.dirty_commits = 0;
        self.commits_since_retry = 0;
        self.pending_wrap = false;
    }
}
