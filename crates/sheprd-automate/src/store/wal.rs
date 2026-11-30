//! SQLite WAL configuration, cold-open retry logic, and checkpoint helpers.

use crate::Result;
use rusqlite::{Connection, TransactionBehavior};
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

pub(super) const BUSY_TIMEOUT: Duration = Duration::from_secs(5);
const WAL_RETRY_TIMEOUT: Duration = Duration::from_secs(10);
const WAL_RETRY_MIN: Duration = Duration::from_millis(2);
const WAL_RETRY_MAX: Duration = Duration::from_millis(20);

/// Result of a SQLite `PRAGMA wal_checkpoint(...)` call.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct WalCheckpoint {
    /// Non-zero when a reader prevented all frames from being checkpointed.
    pub busy: i64,
    /// Total frames currently in the WAL file.
    pub log_frames: i64,
    /// Frames successfully moved from the WAL back into the database file.
    pub checkpointed_frames: i64,
}

pub(super) fn is_busy(error: &rusqlite::Error) -> bool {
    matches!(
        error.sqlite_error_code(),
        Some(rusqlite::ErrorCode::DatabaseBusy | rusqlite::ErrorCode::DatabaseLocked)
    )
}

pub(super) fn configure_read_write(connection: &mut Connection) -> Result<()> {
    // Acquire the write reservation up front so concurrent daemon/CLI writers
    // never hit un-retryable WAL snapshot upgrade errors (SQLITE_BUSY_SNAPSHOT).
    connection.set_transaction_behavior(TransactionBehavior::Immediate);
    connection.busy_timeout(BUSY_TIMEOUT)?;
    connection.execute_batch(
        "PRAGMA temp_store = MEMORY;
         PRAGMA synchronous = NORMAL;
         PRAGMA cache_size = -4000;",
    )?;
    Ok(())
}

pub(super) fn configure_read_only(connection: &mut Connection) -> Result<()> {
    // Read-only connections use DEFERRED transactions and query_only so they
    // never queue behind or block writers.
    connection.set_transaction_behavior(TransactionBehavior::Deferred);
    connection.busy_timeout(BUSY_TIMEOUT)?;
    connection.execute_batch(
        "PRAGMA temp_store = MEMORY;
         PRAGMA query_only = ON;",
    )?;
    Ok(())
}

/// Enables WAL mode without failing on simultaneous cold-open races, where
/// SQLite returns `SQLITE_BUSY` immediately instead of honoring `busy_timeout`.
pub(super) fn enable_wal(connection: &Connection) -> rusqlite::Result<()> {
    let deadline = Instant::now() + WAL_RETRY_TIMEOUT;
    let mut backoff = WAL_RETRY_MIN;
    loop {
        match connection.pragma_query_value::<String, _>(None, "journal_mode", |row| row.get(0)) {
            Ok(mode) if mode.eq_ignore_ascii_case("wal") => return Ok(()),
            Ok(_) => {}
            Err(error) if is_busy(&error) && Instant::now() < deadline => {
                std::thread::sleep(backoff);
                backoff = (backoff * 2).min(WAL_RETRY_MAX);
                continue;
            }
            Err(error) => return Err(error),
        }
        match connection.pragma_update(None, "journal_mode", "WAL") {
            Ok(()) => return Ok(()),
            Err(error) if is_busy(&error) && Instant::now() < deadline => {
                std::thread::sleep(backoff);
                backoff = (backoff * 2).min(WAL_RETRY_MAX);
            }
            Err(error) => return Err(error),
        }
    }
}

pub(super) fn wal_checkpoint_passive(connection: &Connection) -> Result<WalCheckpoint> {
    wal_checkpoint(connection, "PASSIVE")
}

pub(super) fn wal_checkpoint_truncate(connection: &Connection) -> Result<WalCheckpoint> {
    wal_checkpoint(connection, "TRUNCATE")
}

/// Runs `PRAGMA wal_checkpoint(TRUNCATE)` without waiting on `busy_timeout`,
/// falling back to a non-blocking `PASSIVE` checkpoint if a reader is active.
pub(super) fn wal_checkpoint_truncate_nowait(connection: &Connection) -> Result<WalCheckpoint> {
    let _ = connection.busy_timeout(Duration::ZERO);
    let result = wal_checkpoint(connection, "TRUNCATE");
    let _ = connection.busy_timeout(BUSY_TIMEOUT);
    match result {
        Ok(checkpoint) if checkpoint.busy == 0 => Ok(checkpoint),
        Ok(_) | Err(_) => wal_checkpoint_passive(connection),
    }
}

fn wal_checkpoint(connection: &Connection, mode: &str) -> Result<WalCheckpoint> {
    let sql = format!("PRAGMA wal_checkpoint({mode})");
    let checkpoint = connection.query_row(&sql, [], |row| {
        Ok(WalCheckpoint {
            busy: row.get(0)?,
            log_frames: row.get(1)?,
            checkpointed_frames: row.get(2)?,
        })
    })?;
    Ok(checkpoint)
}

/// Current size in bytes of this database's `-wal` file, or `0` if absent or in-memory.
pub(super) fn wal_size(connection: &Connection) -> u64 {
    let Some(path) = connection.path().filter(|path| !path.is_empty()) else {
        return 0;
    };
    let wal_path = PathBuf::from(format!("{path}-wal"));
    std::fs::metadata(wal_path)
        .map(|meta| meta.len())
        .unwrap_or(0)
}
