//! SQLite WAL activation (with cold-open busy retry) and explicit checkpointing.

use rusqlite::Connection;
use std::time::{Duration, Instant};

const WAL_RETRY_SLEEP: Duration = Duration::from_millis(10);

/// Result of a SQLite `PRAGMA wal_checkpoint(...)` call.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WalCheckpoint {
    /// Non-zero when a reader prevented all frames from being checkpointed.
    pub busy: i64,
    /// Total frames currently in the WAL file.
    pub log_frames: i64,
    /// Frames successfully moved from the WAL back into the database file.
    pub checkpointed_frames: i64,
}

pub(crate) fn is_busy(error: &rusqlite::Error) -> bool {
    matches!(
        error.sqlite_error_code(),
        Some(rusqlite::ErrorCode::DatabaseBusy | rusqlite::ErrorCode::DatabaseLocked)
    )
}

/// Retries a short read/probe that can hit `SQLITE_BUSY` during a simultaneous
/// cold-open WAL transition, when SQLite does not wait on `busy_timeout`.
pub(crate) fn retry_busy<T>(
    timeout: Duration,
    mut op: impl FnMut() -> rusqlite::Result<T>,
) -> rusqlite::Result<T> {
    let deadline = Instant::now() + timeout;
    loop {
        match op() {
            Ok(value) => return Ok(value),
            Err(error) if is_busy(&error) && Instant::now() < deadline => {
                std::thread::sleep(WAL_RETRY_SLEEP);
            }
            Err(error) => return Err(error),
        }
    }
}

/// Ensures WAL mode is active without taking a write lock when it is already
/// enabled, and retries `SQLITE_BUSY` during simultaneous cold-open races where
/// SQLite returns immediately instead of waiting `busy_timeout`.
pub(crate) fn enable_wal(connection: &Connection, timeout: Duration) -> rusqlite::Result<()> {
    let deadline = Instant::now() + timeout;
    loop {
        match connection.pragma_query_value::<String, _>(None, "journal_mode", |row| row.get(0)) {
            Ok(mode) if mode.eq_ignore_ascii_case("wal") => return Ok(()),
            Ok(_) => {}
            Err(error) if is_busy(&error) && Instant::now() < deadline => {
                std::thread::sleep(WAL_RETRY_SLEEP);
                continue;
            }
            Err(error) => return Err(error),
        }
        match connection.pragma_update(None, "journal_mode", "WAL") {
            Ok(()) => return Ok(()),
            Err(error) if is_busy(&error) && Instant::now() < deadline => {
                std::thread::sleep(WAL_RETRY_SLEEP);
            }
            Err(error) => return Err(error),
        }
    }
}

pub(crate) fn set_autocheckpoint(connection: &Connection, pages: i64) -> rusqlite::Result<()> {
    connection.pragma_update(None, "wal_autocheckpoint", pages)
}

pub(crate) fn checkpoint_passive(connection: &Connection) -> rusqlite::Result<WalCheckpoint> {
    checkpoint(connection, "PASSIVE")
}

pub(crate) fn checkpoint_truncate(connection: &Connection) -> rusqlite::Result<WalCheckpoint> {
    checkpoint(connection, "TRUNCATE")
}

/// Runs `PRAGMA wal_checkpoint(TRUNCATE)` without waiting on `busy_timeout`.
/// If another reader holds a snapshot, restores `restore_busy_timeout` and
/// falls back to a non-blocking `PASSIVE` checkpoint so shutdown never stalls.
pub(crate) fn checkpoint_truncate_nowait(
    connection: &Connection,
    restore_busy_timeout: Duration,
) -> rusqlite::Result<WalCheckpoint> {
    let _ = connection.busy_timeout(Duration::ZERO);
    let result = checkpoint(connection, "TRUNCATE");
    let _ = connection.busy_timeout(restore_busy_timeout);
    match result {
        Ok(checkpoint) if checkpoint.busy == 0 => Ok(checkpoint),
        Ok(_) | Err(_) => checkpoint_passive(connection),
    }
}

fn checkpoint(connection: &Connection, mode: &str) -> rusqlite::Result<WalCheckpoint> {
    let sql = format!("PRAGMA wal_checkpoint({mode})");
    connection.query_row(&sql, [], |row| {
        Ok(WalCheckpoint {
            busy: row.get(0)?,
            log_frames: row.get(1)?,
            checkpointed_frames: row.get(2)?,
        })
    })
}
