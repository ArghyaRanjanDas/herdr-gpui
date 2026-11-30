//! The app's cache database, `cache/cache.sqlite3` in its state directory,
//! in a folder of its own that only this user may enter: what
//! the last run found that spans repositories or comes before one is known,
//! such as which repository a checkout holds and the Security section's
//! read, so a restart shows it at once while the sections' own timers read
//! it again. Each kind keeps one JSON value per key; a value that no longer
//! decodes is a miss, not a failure. Every call blocks on disk I/O, so it
//! runs on a worker or background thread, never on the UI thread.

use rusqlite::{Connection, OpenFlags, OptionalExtension, TransactionBehavior, params};
use serde::{Serialize, de::DeserializeOwned};
use std::{
    path::{Path, PathBuf},
    time::Duration,
};

const FILE: &str = "cache.sqlite3";
const SCHEMA_VERSION: i64 = 1;
/// How long a write waits for another window's or process's transaction.
const BUSY_TIMEOUT: Duration = Duration::from_secs(5);

const SCHEMA: &str = "CREATE TABLE IF NOT EXISTS entries (
    kind TEXT NOT NULL,
    key TEXT NOT NULL,
    value_json TEXT NOT NULL,
    saved_at TEXT NOT NULL,
    PRIMARY KEY (kind, key)
)";

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("Cache database failed: {0}")]
    Database(#[from] rusqlite::Error),
    #[error("Cannot store a cache entry: {0}")]
    Json(#[from] serde_json::Error),
    #[error("No state directory is available for the cache")]
    NoStateDirectory,
    #[error(transparent)]
    Private(#[from] crate::private_file::Error),
}

pub type Result<T> = std::result::Result<T, Error>;

/// What an entry holds; each names its own keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A checkout's repository, keyed by its host and folder.
    Repository,
    /// The Security section's read, keyed by the logins it was read as.
    Security,
    /// A kept workspace's Git identity and upstream counts, keyed by its host and folder.
    Checkout,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Self::Repository => "repository",
            Self::Security => "security",
            Self::Checkout => "checkout",
        }
    }
}

/// An entry and when it was saved.
#[derive(Debug, PartialEq, Eq)]
pub struct Entry<T> {
    pub value: T,
    pub saved_at: chrono::DateTime<chrono::Utc>,
}

pub struct Cache {
    connection: Connection,
}

fn configure_connection(connection: &mut Connection, read_only: bool) -> Result<()> {
    connection.set_transaction_behavior(if read_only {
        TransactionBehavior::Deferred
    } else {
        TransactionBehavior::Immediate
    });
    connection.busy_timeout(BUSY_TIMEOUT)?;
    let pragmas = if read_only {
        "PRAGMA temp_store = MEMORY; PRAGMA query_only = ON;"
    } else {
        "PRAGMA temp_store = MEMORY; PRAGMA synchronous = NORMAL;"
    };
    connection.execute_batch(pragmas)?;
    Ok(())
}

impl Cache {
    pub fn open_at(path: &Path) -> Result<Self> {
        crate::private_file::prepare(path)?;
        let mut connection = Connection::open(path)?;
        configure_connection(&mut connection, false)?;
        crate::store::wal::enable_wal(&connection, BUSY_TIMEOUT)?;
        let version: i64 = crate::store::wal::retry_busy(BUSY_TIMEOUT, || {
            connection.query_row("PRAGMA user_version", [], |row| row.get(0))
        })?;
        if version < SCHEMA_VERSION {
            let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let version: i64 = tx.query_row("PRAGMA user_version", [], |row| row.get(0))?;
            if version < SCHEMA_VERSION {
                tx.execute(SCHEMA, [])?;
                tx.pragma_update(None, "user_version", SCHEMA_VERSION)?;
            }
            tx.commit()?;
        }
        Ok(Self { connection })
    }

    /// Opens an existing cache for reads without taking a write lock or running
    /// DDL; returns `Ok(None)` when no initialized cache exists at `path`.
    pub fn open_read_only(path: &Path) -> Result<Option<Self>> {
        if !path.is_file() {
            return Ok(None);
        }
        let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
        let mut connection = match Connection::open_with_flags(path, flags) {
            Ok(connection) => connection,
            Err(rusqlite::Error::SqliteFailure(error, _))
                if error.code == rusqlite::ErrorCode::CannotOpen =>
            {
                return Ok(None);
            }
            Err(error) => return Err(error.into()),
        };
        configure_connection(&mut connection, true)?;
        let has_table: bool = crate::store::wal::retry_busy(BUSY_TIMEOUT, || {
            connection.query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'entries')",
                [],
                |row| row.get(0),
            )
        })?;
        if !has_table {
            return Ok(None);
        }
        Ok(Some(Self { connection }))
    }

    /// `key`'s entry of `kind`, or `None` when there is none or it no
    /// longer decodes as `T`.
    pub fn get<T: DeserializeOwned>(&self, kind: Kind, key: &str) -> Result<Option<Entry<T>>> {
        let mut statement = self.connection.prepare_cached(
            "SELECT value_json, saved_at FROM entries WHERE kind = ?1 AND key = ?2",
        )?;
        let row: Option<(String, String)> = statement
            .query_row(params![kind.name(), key], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })
            .optional()?;
        Ok(row.and_then(decode_entry))
    }

    /// Every decodable entry of `kind`, read in one query.
    pub fn get_all<T: DeserializeOwned>(&self, kind: Kind) -> Result<Vec<(String, Entry<T>)>> {
        let mut statement = self
            .connection
            .prepare_cached("SELECT key, value_json, saved_at FROM entries WHERE kind = ?1")?;
        let rows = statement.query_map([kind.name()], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
            ))
        })?;
        let mut entries = Vec::new();
        for row in rows {
            let (key, json, saved_at) = row?;
            if let Some(entry) = decode_entry((json, saved_at)) {
                entries.push((key, entry));
            }
        }
        Ok(entries)
    }

    /// Up to `limit` most recent decodable entries of `kind` no older than `max_age`.
    pub fn get_recent<T: DeserializeOwned>(
        &self,
        kind: Kind,
        max_age: Duration,
        limit: usize,
    ) -> Result<Vec<(String, Entry<T>)>> {
        let cutoff = cutoff_rfc3339(chrono::Utc::now(), max_age);
        let limit = i64::try_from(limit).unwrap_or(i64::MAX);
        let mut statement = self.connection.prepare_cached(
            "SELECT key, value_json, saved_at FROM entries \
             WHERE kind = ?1 AND saved_at >= ?2 \
             ORDER BY saved_at DESC, key ASC LIMIT ?3",
        )?;
        let rows = statement.query_map(params![kind.name(), cutoff, limit], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
            ))
        })?;
        let mut entries = Vec::new();
        for row in rows {
            let (key, json, saved_at) = row?;
            if let Some(entry) = decode_entry((json, saved_at)) {
                entries.push((key, entry));
            }
        }
        Ok(entries)
    }

    pub fn put(&self, kind: Kind, key: &str, value: &impl Serialize) -> Result<()> {
        let json = serde_json::to_string(value)?;
        let now = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
        let mut statement = self.connection.prepare_cached(
            "INSERT INTO entries (kind, key, value_json, saved_at) VALUES (?1, ?2, ?3, ?4) \
             ON CONFLICT (kind, key) DO UPDATE SET value_json = ?3, saved_at = ?4",
        )?;
        statement.execute(params![kind.name(), key, json, now])?;
        Ok(())
    }

    /// Writes many entries of `kind` in a single transaction.
    pub fn put_many<T: Serialize>(&mut self, kind: Kind, entries: &[(&str, &T)]) -> Result<()> {
        if entries.is_empty() {
            return Ok(());
        }
        let now = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        {
            let mut statement = tx.prepare_cached(
                "INSERT INTO entries (kind, key, value_json, saved_at) VALUES (?1, ?2, ?3, ?4) \
                 ON CONFLICT (kind, key) DO UPDATE SET value_json = ?3, saved_at = ?4",
            )?;
            for (key, value) in entries {
                let json = serde_json::to_string(value)?;
                statement.execute(params![kind.name(), *key, json, now])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// Applies `updates` and `remove` for `kind` and enforces `max_age` and
    /// `max_entries` retention bounds in a single transaction.
    pub fn sync_kind<T: Serialize>(
        &mut self,
        kind: Kind,
        updates: &[(&str, &T)],
        remove: &[&str],
        max_age: Duration,
        max_entries: usize,
    ) -> Result<()> {
        if updates.is_empty() && remove.is_empty() {
            return Ok(());
        }
        let now_dt = chrono::Utc::now();
        let now = now_dt.to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
        let cutoff = cutoff_rfc3339(now_dt, max_age);
        let limit = i64::try_from(max_entries).unwrap_or(i64::MAX);
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        {
            if !updates.is_empty() {
                let mut upsert = tx.prepare_cached(
                    "INSERT INTO entries (kind, key, value_json, saved_at) VALUES (?1, ?2, ?3, ?4) \
                     ON CONFLICT (kind, key) DO UPDATE SET value_json = ?3, saved_at = ?4",
                )?;
                for (key, value) in updates {
                    let json = serde_json::to_string(value)?;
                    upsert.execute(params![kind.name(), *key, json, now])?;
                }
            }
            if !remove.is_empty() {
                let mut delete =
                    tx.prepare_cached("DELETE FROM entries WHERE kind = ?1 AND key = ?2")?;
                for key in remove {
                    delete.execute(params![kind.name(), *key])?;
                }
            }
            let mut prune = tx.prepare_cached(
                "DELETE FROM entries WHERE kind = ?1 AND (\
                    saved_at < ?2 OR key NOT IN (\
                        SELECT key FROM entries WHERE kind = ?1 \
                        ORDER BY saved_at DESC, key ASC LIMIT ?3\
                    )\
                )",
            )?;
            prune.execute(params![kind.name(), cutoff, limit])?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn remove(&self, kind: Kind, key: &str) -> Result<()> {
        let mut statement = self
            .connection
            .prepare_cached("DELETE FROM entries WHERE kind = ?1 AND key = ?2")?;
        statement.execute(params![kind.name(), key])?;
        Ok(())
    }

    /// Begins an exclusive write transaction so tests can verify callers do
    /// not block UI updates on cache lock contention.
    #[cfg(any(test, feature = "test-support"))]
    pub fn lock_exclusive_for_test(&self) -> Result<()> {
        self.connection.execute_batch("BEGIN EXCLUSIVE")?;
        Ok(())
    }

    /// Commits a transaction started by [`Self::lock_exclusive_for_test`].
    #[cfg(any(test, feature = "test-support"))]
    pub fn unlock_for_test(&self) -> Result<()> {
        self.connection.execute_batch("COMMIT")?;
        Ok(())
    }
}

fn cutoff_rfc3339(now: chrono::DateTime<chrono::Utc>, max_age: Duration) -> String {
    let delta = chrono::Duration::from_std(max_age).unwrap_or(chrono::Duration::MAX);
    (now - delta).to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

fn decode_entry<T: DeserializeOwned>((json, saved_at): (String, String)) -> Option<Entry<T>> {
    Some(Entry {
        value: serde_json::from_str(&json).ok()?,
        saved_at: chrono::DateTime::parse_from_rfc3339(&saved_at)
            .ok()?
            .to_utc(),
    })
}

/// The cache's file in the app's state directory.
pub fn path() -> Result<PathBuf> {
    let state = sheprd_client::local_path::state_dir().ok_or(Error::NoStateDirectory)?;
    Ok(path_in(&state))
}

pub fn path_in(state: &Path) -> PathBuf {
    state.join("cache").join(FILE)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
