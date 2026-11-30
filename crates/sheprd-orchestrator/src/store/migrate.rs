//! Schema definition, read-only schema probes, and transactional migrations.

use super::{Access, BUSY_TIMEOUT, Result, SCHEMA_VERSION, wal};
use rusqlite::{Connection, TransactionBehavior};

/// Version 0: agent-launcher's schema before the shared-state contract,
/// verbatim, so a database either application creates is complete.
pub const SCHEMA_V0: &str = r#"
CREATE TABLE IF NOT EXISTS event_log (
    seq INTEGER PRIMARY KEY NOT NULL,
    at_unix_ms INTEGER NOT NULL,
    level TEXT NOT NULL,
    message TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS away_state (
    id INTEGER PRIMARY KEY NOT NULL CHECK (id = 1),
    state_json TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS issues (
    canonical_key TEXT PRIMARY KEY NOT NULL,
    source TEXT NOT NULL,
    provider TEXT NOT NULL,
    host TEXT NOT NULL,
    repository TEXT NOT NULL,
    native_id TEXT NOT NULL,
    identifier TEXT NOT NULL,
    title TEXT NOT NULL,
    description TEXT,
    state TEXT NOT NULL,
    url TEXT,
    author TEXT,
    labels_json TEXT NOT NULL,
    parent_id TEXT,
    blocked_by_json TEXT NOT NULL,
    priority INTEGER,
    created_at TEXT,
    updated_at TEXT,
    pull_request_json TEXT,
    activity_json TEXT
);

CREATE INDEX IF NOT EXISTS issues_source_idx ON issues(source);

CREATE TABLE IF NOT EXISTS source_checkpoints (
    source TEXT PRIMARY KEY NOT NULL,
    checkpoint_json TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS security_advisory_cache (
    source TEXT PRIMARY KEY NOT NULL,
    issues_json TEXT NOT NULL,
    checkpoint_json TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS runs (
    id TEXT PRIMARY KEY NOT NULL,
    issue_key TEXT NOT NULL,
    workspace_json TEXT,
    agent TEXT NOT NULL,
    model TEXT,
    state_json TEXT NOT NULL,
    message TEXT,
    session_id TEXT,
    started_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS runs_updated_idx ON runs(updated_at, id);

CREATE TABLE IF NOT EXISTS events (
    run_id TEXT NOT NULL,
    sequence INTEGER NOT NULL CHECK (sequence >= 0),
    timestamp TEXT NOT NULL,
    payload_json TEXT NOT NULL,
    PRIMARY KEY (run_id, sequence)
);

CREATE TABLE IF NOT EXISTS herdr_activity_samples (
    sampled_at_unix_ms INTEGER PRIMARY KEY NOT NULL,
    counts_json TEXT,
    expected_endpoints INTEGER NOT NULL CHECK (expected_endpoints >= 0),
    fresh_endpoints INTEGER NOT NULL CHECK (fresh_endpoints >= 0),
    stale_endpoints INTEGER NOT NULL CHECK (stale_endpoints >= 0),
    never_observed_endpoints INTEGER NOT NULL CHECK (never_observed_endpoints >= 0),
    failed_endpoints INTEGER NOT NULL CHECK (failed_endpoints >= 0),
    excluded_endpoints INTEGER NOT NULL CHECK (excluded_endpoints >= 0),
    inventory_complete INTEGER NOT NULL,
    completeness_json TEXT NOT NULL
);
"#;

const HERDR_SESSIONS_V1: &str = "CREATE TABLE IF NOT EXISTS herdr_sessions (
    run_id TEXT PRIMARY KEY NOT NULL,
    host TEXT,
    session TEXT,
    workspace_id TEXT NOT NULL,
    pane_id TEXT NOT NULL,
    agent_name TEXT NOT NULL,
    updated_at TEXT NOT NULL
)";

/// Version 2: each open pull request's last read review and checks.
const PULL_REQUEST_STATUS_V2: &str = "CREATE TABLE IF NOT EXISTS pull_request_status (
    repository TEXT NOT NULL,
    number INTEGER NOT NULL,
    status_json TEXT NOT NULL,
    PRIMARY KEY (repository, number)
)";

/// Brings the schema to [`SCHEMA_VERSION`], or reports that it is newer.
///
/// Ordinary opens against an already-current WAL database return without
/// acquiring a write lock.
pub(super) fn migrate(connection: &mut Connection) -> Result<Access> {
    let version = wal::retry_busy(BUSY_TIMEOUT, || user_version_raw(connection))?;
    if version > SCHEMA_VERSION {
        enforce_read_only(connection)?;
        return Ok(Access::ReadOnly { found: version });
    }
    wal::enable_wal(connection, BUSY_TIMEOUT)?;
    if version == SCHEMA_VERSION && has_column(connection, "herdr_sessions", "terminal")? {
        return Ok(Access::ReadWrite);
    }
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    // Another application or opener may have migrated while this one waited.
    let version = user_version(&transaction)?;
    if version > SCHEMA_VERSION {
        drop(transaction);
        enforce_read_only(connection)?;
        return Ok(Access::ReadOnly { found: version });
    }
    if version == SCHEMA_VERSION && has_column(&transaction, "herdr_sessions", "terminal")? {
        return Ok(Access::ReadWrite);
    }
    transaction.execute_batch(SCHEMA_V0)?;
    // agent-launcher's own column additions, in its order.
    if !has_column(&transaction, "issues", "pull_request_json")? {
        transaction.execute("ALTER TABLE issues ADD COLUMN pull_request_json TEXT", [])?;
        // Legacy GitHub checkpoints cover issues only; force a full PR bootstrap.
        transaction.execute(
            "DELETE FROM source_checkpoints WHERE source GLOB 'github:*'",
            [],
        )?;
    }
    if !has_column(&transaction, "issues", "activity_json")? {
        transaction.execute("ALTER TABLE issues ADD COLUMN activity_json TEXT", [])?;
    }
    if !has_column(&transaction, "runs", "model")? {
        transaction.execute("ALTER TABLE runs ADD COLUMN model TEXT", [])?;
    }
    if version < 1 {
        if !has_column(&transaction, "runs", "owner")? {
            transaction.execute(
                "ALTER TABLE runs ADD COLUMN owner TEXT NOT NULL DEFAULT 'agent-launcher'",
                [],
            )?;
        }
        transaction.execute(HERDR_SESSIONS_V1, [])?;
    }
    // Added without a new version: older builds name their columns, so
    // they read and write sessions as before, and see a Herdr 2 session as
    // one whose Herdr 1 pane is gone.
    if !has_column(&transaction, "herdr_sessions", "terminal")? {
        transaction.execute("ALTER TABLE herdr_sessions ADD COLUMN terminal TEXT", [])?;
    }
    if version < 2 {
        transaction.execute(PULL_REQUEST_STATUS_V2, [])?;
    }
    if version < 3 {
        // Empty until each bead's next sync fills them in.
        for column in ["assignee", "acceptance"] {
            if !has_column(&transaction, "issues", column)? {
                transaction.execute(&format!("ALTER TABLE issues ADD COLUMN {column} TEXT"), [])?;
            }
        }
    }
    if version < 4 {
        if !has_column(&transaction, "herdr_sessions", "target_json")? {
            transaction.execute_batch("ALTER TABLE herdr_sessions ADD COLUMN target_json TEXT;")?;
        }
        if !has_column(&transaction, "herdr_sessions", "pending")? {
            transaction.execute(
                "ALTER TABLE herdr_sessions ADD COLUMN pending INTEGER NOT NULL DEFAULT 0",
                [],
            )?;
        }
    }
    if version < 5 {
        transaction.execute_batch("CREATE TABLE IF NOT EXISTS run_prompts (run_id TEXT PRIMARY KEY NOT NULL, prompt TEXT NOT NULL)")?;
    }
    if version < 6 && !has_column(&transaction, "herdr_sessions", "adopted_json")? {
        transaction.execute_batch("ALTER TABLE herdr_sessions ADD COLUMN adopted_json TEXT")?;
    }
    if version < 7 && !has_column(&transaction, "herdr_sessions", "checkout_token")? {
        transaction.execute_batch("ALTER TABLE herdr_sessions ADD COLUMN checkout_token TEXT")?;
    }
    if version < SCHEMA_VERSION {
        transaction.execute_batch(&format!("PRAGMA user_version = {SCHEMA_VERSION}"))?;
    }
    transaction.commit()?;
    Ok(Access::ReadWrite)
}

fn enforce_read_only(connection: &mut Connection) -> Result<()> {
    connection.set_transaction_behavior(TransactionBehavior::Deferred);
    connection.pragma_update(None, "query_only", "ON")?;
    Ok(())
}

pub(super) fn user_version(connection: &Connection) -> Result<i64> {
    Ok(user_version_raw(connection)?)
}

fn user_version_raw(connection: &Connection) -> rusqlite::Result<i64> {
    connection.query_row("PRAGMA user_version", [], |row| row.get(0))
}

pub(super) fn has_column(connection: &Connection, table: &str, column: &str) -> Result<bool> {
    let mut statement = connection.prepare(&format!("PRAGMA table_info({table})"))?;
    let names = statement.query_map([], |row| row.get::<_, String>(1))?;
    for name in names {
        if name? == column {
            return Ok(true);
        }
    }
    Ok(false)
}
