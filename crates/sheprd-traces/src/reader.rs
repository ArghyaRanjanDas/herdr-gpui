//! Persistent pool of strictly read-only [`Store`] connections.
//!
//! UI panels and background snapshot/sync readers reuse warm read-only SQLite
//! connections (keeping their page cache and `prepare_cached` statements alive)
//! instead of reopening the database and running setup PRAGMAs on every click.
//! Connections are checked out without holding the pool mutex across queries so
//! concurrent readers execute in parallel, and idle connections hold no active
//! transaction so WAL checkpointing is never blocked.

use crate::{Result, Store};
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

const DEFAULT_MAX_IDLE: usize = 4;

struct Inner {
    path: PathBuf,
    max_idle: usize,
    idle: Mutex<Vec<Store>>,
}

/// Cloneable pool of persistent strictly read-only [`Store`] handles.
///
/// Construction performs no disk I/O and is safe on a UI thread.
#[derive(Clone)]
pub struct StoreReadPool {
    inner: Arc<Inner>,
}

impl std::fmt::Debug for StoreReadPool {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StoreReadPool")
            .field("path", &self.inner.path)
            .finish()
    }
}

impl StoreReadPool {
    /// Creates a read-only pool targeting `path` with the default idle capacity.
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self::with_capacity(path, DEFAULT_MAX_IDLE)
    }

    /// Creates a read-only pool targeting `path`, retaining at most `max_idle`
    /// open read-only connections.
    pub fn with_capacity(path: impl Into<PathBuf>, max_idle: usize) -> Self {
        Self {
            inner: Arc::new(Inner {
                path: path.into(),
                max_idle,
                idle: Mutex::new(Vec::new()),
            }),
        }
    }

    /// Path of the SQLite index this pool reads.
    pub fn path(&self) -> &Path {
        &self.inner.path
    }

    /// Runs `op` on a pooled read-only [`Store`], opening one via
    /// [`Store::open_read_only`] when the pool is empty.
    ///
    /// Returns `Ok(None)` without taking any write lock when the index has not
    /// yet been created or migrated to [`crate::SCHEMA_VERSION`]. Connections
    /// that encounter an error are discarded rather than returned to the pool.
    pub fn with_read_only<T>(&self, op: impl FnOnce(&Store) -> Result<T>) -> Result<Option<T>> {
        let store = {
            let mut idle = self
                .inner
                .idle
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            idle.pop()
        };
        let store = match store {
            Some(store) => store,
            None => match Store::open_read_only(&self.inner.path)? {
                Some(store) => store,
                None => return Ok(None),
            },
        };
        let result = op(&store);
        if result.is_ok() {
            let mut idle = self
                .inner
                .idle
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if idle.len() < self.inner.max_idle {
                idle.push(store);
            }
        }
        result.map(Some)
    }

    /// Drops all idle pooled connections.
    pub fn clear(&self) {
        let mut idle = self
            .inner
            .idle
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        idle.clear();
    }
}
