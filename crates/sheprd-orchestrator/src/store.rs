//! The per-repository database, the app's own (`location`). Its schema began
//! as agent-launcher's, whose file [`Store::import`] carries over once.
//! Opening it creates or migrates the schema to [`SCHEMA_VERSION`]; a newer
//! schema opens read-only. Every call blocks on disk I/O, so it runs on the
//! orchestrator's worker thread, never on the UI thread.

use super::{
    Checkpoint, Error, HerdrSession, Item, ItemKey, Owner, Provider, Result, Run, SourceKey,
    model::{Activity, Pane, PullRequest, Workspace},
    review::PrStatus,
};
use chrono::{DateTime, SecondsFormat, Utc};
use rusqlite::{
    Connection, OpenFlags, OptionalExtension, Row, Transaction, TransactionBehavior, params,
};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    time::Duration,
};

#[cfg(test)]
pub(crate) mod faults;
mod migrate;
pub(crate) mod wal;

pub use migrate::SCHEMA_V0;
pub use wal::WalCheckpoint;

/// The newest schema this build reads and writes.
pub const SCHEMA_VERSION: i64 = 7;

/// How long a write waits for the other application's transaction.
const BUSY_TIMEOUT: Duration = Duration::from_secs(5);

macro_rules! item_columns {
    () => {
        "provider, host, repository, native_id, identifier, title, \
         description, state, url, author, labels_json, parent_id, blocked_by_json, priority, \
         created_at, updated_at, pull_request_json, activity_json, assignee, acceptance"
    };
}

macro_rules! run_columns {
    () => {
        "id, issue_key, workspace_json, agent, model, state_json, message, \
         session_id, started_at, updated_at, owner"
    };
}

const SELECT_ITEMS_SQL: &str = concat!("SELECT ", item_columns!(), " FROM issues");
const INSERT_ITEM_SQL: &str = concat!(
    "INSERT INTO issues (canonical_key, source, ",
    item_columns!(),
    ") VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, \
     ?18, ?19, ?20, ?21, ?22) \
     ON CONFLICT(canonical_key) DO UPDATE SET source = excluded.source, \
     provider = excluded.provider, host = excluded.host, \
     repository = excluded.repository, native_id = excluded.native_id, \
     identifier = excluded.identifier, title = excluded.title, \
     description = excluded.description, state = excluded.state, url = excluded.url, \
     author = excluded.author, labels_json = excluded.labels_json, \
     parent_id = excluded.parent_id, blocked_by_json = excluded.blocked_by_json, \
     priority = excluded.priority, created_at = excluded.created_at, \
     updated_at = excluded.updated_at, pull_request_json = excluded.pull_request_json, \
     activity_json = excluded.activity_json, assignee = excluded.assignee, \
     acceptance = excluded.acceptance"
);
const SELECT_RUNS_SQL: &str = concat!(
    "SELECT ",
    run_columns!(),
    " FROM runs ORDER BY started_at DESC, id"
);
const UPSERT_RUN_SQL: &str = concat!(
    "INSERT INTO runs (",
    run_columns!(),
    ") VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11) \
     ON CONFLICT(id) DO UPDATE SET \
     workspace_json = excluded.workspace_json, agent = excluded.agent, \
     model = excluded.model, state_json = excluded.state_json, \
     message = excluded.message, session_id = excluded.session_id, \
     started_at = excluded.started_at, updated_at = excluded.updated_at"
);
const SELECT_SESSIONS_SQL: &str = "SELECT run_id, host, session, workspace_id, pane_id, terminal, agent_name, \
     updated_at, target_json, pending, adopted_json, checkout_token FROM herdr_sessions";
const UPSERT_SESSION_SQL: &str = "INSERT INTO herdr_sessions (run_id, host, session, workspace_id, pane_id, \
     terminal, agent_name, updated_at, target_json, pending, adopted_json, checkout_token) \
     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12) \
     ON CONFLICT(run_id) DO UPDATE SET host = excluded.host, \
     session = excluded.session, workspace_id = excluded.workspace_id, \
     pane_id = excluded.pane_id, terminal = excluded.terminal, \
     agent_name = excluded.agent_name, updated_at = excluded.updated_at, \
     target_json = excluded.target_json, pending = excluded.pending, \
     adopted_json = excluded.adopted_json, checkout_token = excluded.checkout_token";

/// What this build may do with the database.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    ReadWrite,
    /// The other application migrated past [`SCHEMA_VERSION`].
    ReadOnly {
        found: i64,
    },
}

pub(crate) struct ReadSnapshot {
    pub(crate) data_version: i64,
    pub(crate) items: Vec<Item>,
    pub(crate) runs: Vec<Run>,
    pub(crate) sessions: Vec<HerdrSession>,
}

pub struct Store {
    connection: Connection,
    access: Access,
}

impl Store {
    /// Opens `path`, creating the private directory and file when missing,
    /// ensures WAL mode is active, and migrates it to [`SCHEMA_VERSION`].
    pub fn open(path: &Path) -> Result<Self> {
        crate::private_file::prepare(path)?;
        let mut connection = Connection::open(path)?;
        configure_connection(&mut connection, false)?;
        let access = migrate::migrate(&mut connection)?;
        Ok(Self { connection, access })
    }

    /// Opens an existing database for reads without taking a write lock or
    /// running migrations. Returns `Ok(None)` when the database does not exist
    /// or has an older schema that still needs migration.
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
        let found = wal::retry_busy(BUSY_TIMEOUT, || {
            connection.query_row("PRAGMA user_version", [], |row| row.get::<_, i64>(0))
        })?;
        let current = found > SCHEMA_VERSION
            || (found == SCHEMA_VERSION
                && migrate::has_column(&connection, "herdr_sessions", "terminal")?);
        if !current {
            return Ok(None);
        }
        Ok(Some(Self {
            connection,
            access: Access::ReadOnly { found },
        }))
    }

    /// Opens an existing database for reads without taking a write lock when
    /// its schema is already current, falling back to [`Self::open`] so older
    /// databases are migrated before reading.
    pub fn open_for_read(path: &Path) -> Result<Self> {
        if let Some(store) = Self::open_read_only(path)? {
            return Ok(store);
        }
        Self::open(path)
    }

    /// Copies agent-launcher's database at `legacy` to `path`, where none is
    /// yet, so its items and runs come along. The copy is written to a
    /// private file of its own beside `path` and only then moved there,
    /// never over a file: when another window opens the same repository at
    /// once, the first copy in place stays and the other is dropped. A
    /// failed copy leaves no file behind.
    pub fn import(legacy: &Path, path: &Path) -> Result<()> {
        let staging = staging_path(path);
        let copied = copy(legacy, &staging).and_then(|()| match publish(&staging, path) {
            Ok(()) => Ok(()),
            // Another window's copy is in place: it came from the same file.
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => Ok(()),
            Err(source) => Err(Error::Private(crate::private_file::Error::Prepare {
                path: path.to_owned(),
                source,
            })),
        });
        // Gone once published; what a failure or a lost race leaves.
        match std::fs::remove_file(&staging) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => tracing::debug!(%error, "Cannot remove a staged import"),
        }
        copied
    }

    pub fn access(&self) -> Access {
        self.access
    }

    /// Configures SQLite's `PRAGMA wal_autocheckpoint` page threshold on this
    /// connection. Dedicated writers may pass `0` to prevent automatic
    /// checkpoint stalls on interactive commits and manage checkpoints
    /// explicitly with [`Self::wal_checkpoint_passive`] and
    /// [`Self::wal_checkpoint_truncate_nowait`].
    pub fn set_wal_autocheckpoint(&self, pages: i64) -> Result<()> {
        self.writable()?;
        wal::set_autocheckpoint(&self.connection, pages)?;
        Ok(())
    }

    /// Runs a non-blocking `PRAGMA wal_checkpoint(PASSIVE)` on this connection.
    pub fn wal_checkpoint_passive(&self) -> Result<WalCheckpoint> {
        self.writable()?;
        Ok(wal::checkpoint_passive(&self.connection)?)
    }

    /// Runs `PRAGMA wal_checkpoint(TRUNCATE)` on this connection.
    pub fn wal_checkpoint_truncate(&self) -> Result<WalCheckpoint> {
        self.writable()?;
        Ok(wal::checkpoint_truncate(&self.connection)?)
    }

    /// Runs `PRAGMA wal_checkpoint(TRUNCATE)` without waiting on `busy_timeout`,
    /// falling back to a non-blocking `PASSIVE` checkpoint if another reader
    /// holds a snapshot so shutdown never stalls.
    pub fn wal_checkpoint_truncate_nowait(&self) -> Result<WalCheckpoint> {
        self.writable()?;
        Ok(wal::checkpoint_truncate_nowait(
            &self.connection,
            BUSY_TIMEOUT,
        )?)
    }

    pub(crate) fn wal_path(&self) -> Option<PathBuf> {
        self.connection
            .path()
            .filter(|path| !path.is_empty())
            .map(|path| PathBuf::from(format!("{path}-wal")))
    }

    #[cfg(test)]
    pub(crate) fn pragma_i64(&self, name: &str) -> Result<i64> {
        Ok(self
            .connection
            .pragma_query_value(None, name, |row| row.get(0))?)
    }

    fn writable(&self) -> Result<()> {
        match self.access {
            Access::ReadWrite => Ok(()),
            Access::ReadOnly { found } => Err(Error::NewerSchema {
                found,
                known: SCHEMA_VERSION,
            }),
        }
    }

    /// Changes whenever another connection commits, so an unchanged value
    /// means there is nothing new to read.
    pub fn data_version(&self) -> Result<i64> {
        Ok(self
            .connection
            .query_row("PRAGMA data_version", [], |row| row.get(0))?)
    }

    /// Reads `data_version`, items, runs, and sessions from one consistent
    /// `DEFERRED` read snapshot without taking a write lock.
    pub(crate) fn read_snapshot(&self) -> Result<ReadSnapshot> {
        let transaction =
            Transaction::new_unchecked(&self.connection, TransactionBehavior::Deferred)?;
        let data_version: i64 =
            transaction.query_row("PRAGMA data_version", [], |row| row.get(0))?;
        let items = read_items(&transaction)?;
        let runs = read_runs(&transaction)?;
        let sessions = read_sessions(&transaction)?;
        transaction.commit()?;
        Ok(ReadSnapshot {
            data_version,
            items,
            runs,
            sessions,
        })
    }

    /// Every cached item, of every source.
    pub fn items(&self) -> Result<Vec<Item>> {
        read_items(&self.connection)
    }

    pub fn checkpoint(&self, source: &SourceKey) -> Result<Option<Checkpoint>> {
        let mut statement = self
            .connection
            .prepare_cached("SELECT checkpoint_json FROM source_checkpoints WHERE source = ?1")?;
        statement
            .query_row([source.canonical()], |row| row.get::<_, String>(0))
            .optional()?
            .map(|json| decode("checkpoint_json", &json))
            .transpose()
    }

    /// Replaces every item of `source` and its checkpoint in one transaction:
    /// a full sync. Only a complete listing may be written this way.
    pub fn replace_items(
        &mut self,
        source: &SourceKey,
        items: &[Item],
        checkpoint: &Checkpoint,
    ) -> Result<()> {
        self.writable()?;
        let key = source.canonical();
        let transaction = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        {
            let mut delete = transaction.prepare_cached("DELETE FROM issues WHERE source = ?1")?;
            delete.execute([&key])?;
        }
        {
            let mut insert = transaction.prepare_cached(INSERT_ITEM_SQL)?;
            for item in items {
                insert_item(&mut insert, &key, item)?;
            }
        }
        {
            let mut upsert = transaction.prepare_cached(
                "INSERT INTO source_checkpoints (source, checkpoint_json) VALUES (?1, ?2) \
                 ON CONFLICT(source) DO UPDATE SET checkpoint_json = excluded.checkpoint_json",
            )?;
            upsert.execute(params![key, encode("checkpoint_json", checkpoint)?])?;
        }
        transaction.commit()?;
        Ok(())
    }

    /// Leaves `current` the only Beads source on disk: forgets what any other
    /// listed, and moves this app's runs to it, so a task keeps its runs when
    /// its source moves. A `.beads/redirect` moves one, as does this build's
    /// keying of a redirected project by its database. Another application's
    /// runs stay as it wrote them. With no `current`, the project has no
    /// Beads, and runs stay too.
    pub fn settle_beads(&mut self, current: Option<&SourceKey>) -> Result<()> {
        self.writable()?;
        let kept = current.map(SourceKey::canonical).unwrap_or_default();
        let provider = Provider::Beads.as_str();
        let transaction = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        transaction.execute(
            "DELETE FROM issues WHERE provider = ?1 AND source <> ?2",
            params![provider, kept],
        )?;
        transaction.execute(
            "DELETE FROM source_checkpoints WHERE source LIKE ?1 AND source <> ?2",
            params![format!("{provider}:%"), kept],
        )?;
        if let Some(current) = current {
            move_runs(&transaction, current)?;
        }
        transaction.commit()?;
        Ok(())
    }

    /// The last read review and checks of every open pull request, by
    /// repository and number.
    pub fn pr_statuses(&self) -> Result<HashMap<(String, u64), PrStatus>> {
        let mut statement = self
            .connection
            .prepare_cached("SELECT repository, number, status_json FROM pull_request_status")?;
        let rows = statement.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, String>(2)?,
            ))
        })?;
        let mut statuses = HashMap::new();
        for row in rows {
            let (repository, number, json) = row?;
            let Ok(number) = u64::try_from(number) else {
                continue;
            };
            statuses.insert((repository, number), decode("status_json", &json)?);
        }
        Ok(statuses)
    }

    /// Replaces `repository`'s statuses with the ones just read.
    pub fn replace_pr_statuses(
        &mut self,
        repository: &str,
        statuses: &HashMap<u64, PrStatus>,
    ) -> Result<()> {
        self.writable()?;
        let transaction = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        {
            let mut delete = transaction
                .prepare_cached("DELETE FROM pull_request_status WHERE repository = ?1")?;
            delete.execute([repository])?;
        }
        {
            let mut insert = transaction.prepare_cached(
                "INSERT INTO pull_request_status (repository, number, status_json) \
                 VALUES (?1, ?2, ?3)",
            )?;
            for (number, status) in statuses {
                let Ok(number) = i64::try_from(*number) else {
                    continue;
                };
                insert.execute(params![repository, number, encode("status_json", status)?])?;
            }
        }
        transaction.commit()?;
        Ok(())
    }

    pub fn runs(&self) -> Result<Vec<Run>> {
        read_runs(&self.connection)
    }

    pub fn sessions(&self) -> Result<Vec<HerdrSession>> {
        read_sessions(&self.connection)
    }

    /// Writes a run Sheprd dispatched, with its Herdr session, in one
    /// transaction. Inserts or updates; a run owned elsewhere is refused.
    /// Only a new run is saved this way; later writes use [`Self::update_run`].
    pub fn save_run(&mut self, run: &Run, session: Option<&HerdrSession>) -> Result<()> {
        self.write_run(run, session, false)
    }

    /// Writes a run that already exists, as [`Self::save_run`] does, but
    /// refuses one removed since it was read, so an action finishing late
    /// never brings a removed run and its session back.
    pub fn update_run(&mut self, run: &Run, session: Option<&HerdrSession>) -> Result<()> {
        #[cfg(test)]
        if session.is_some() {
            faults::before_session_update()?;
        }
        self.write_run(run, session, true)
    }

    pub(crate) fn save_prompt(&self, run: &str, prompt: &str) -> Result<()> {
        self.writable()?;
        let mut statement = self
            .connection
            .prepare_cached("INSERT INTO run_prompts(run_id, prompt) VALUES (?1, ?2)")?;
        statement.execute(params![run, prompt])?;
        Ok(())
    }

    pub(crate) fn prompt(&self, run: &str) -> Result<String> {
        let mut statement = self
            .connection
            .prepare_cached("SELECT prompt FROM run_prompts WHERE run_id = ?1")?;
        statement
            .query_row([run], |row| row.get(0))
            .optional()?
            .ok_or(Error::NothingToOpen)
    }

    /// A restart may launch only once, even across windows. The winning
    /// intent remains pending after a crash; absence never permits replay.
    pub(crate) fn claim_restart(&self, run: &str, previous: &str, next: &str) -> Result<()> {
        self.writable()?;
        let mut statement = self.connection.prepare_cached(
            "UPDATE herdr_sessions SET agent_name = ?3, terminal = NULL, pending = 1 \
             WHERE run_id = ?1 AND agent_name = ?2",
        )?;
        let changed = statement.execute(params![run, previous, next])?;
        if changed != 1 {
            return Err(Error::Busy);
        }
        Ok(())
    }

    fn write_run(
        &mut self,
        run: &Run,
        session: Option<&HerdrSession>,
        existing: bool,
    ) -> Result<()> {
        self.writable()?;
        if run.owner != Owner::Sheprd {
            return Err(Error::NotOwner(run.id.clone()));
        }
        let transaction = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        refuse_foreign(&transaction, &run.id)?;
        if existing {
            let mut check =
                transaction.prepare_cached("SELECT EXISTS(SELECT 1 FROM runs WHERE id = ?1)")?;
            let found: bool = check.query_row([&run.id], |row| row.get(0))?;
            if !found {
                return Err(Error::RunNotFound(run.id.clone()));
            }
        }
        let workspace = run
            .workspace
            .as_ref()
            .map(|workspace| encode("workspace_json", workspace))
            .transpose()?;
        // A run's task is set once: `issue_key` stays out of the update, so
        // an action that read the run before `settle_beads` moved it cannot
        // write the old key back.
        {
            let mut upsert = transaction.prepare_cached(UPSERT_RUN_SQL)?;
            upsert.execute(params![
                run.id,
                run.item_key,
                workspace,
                run.agent,
                run.model,
                encode("state_json", &run.state)?,
                run.message,
                run.session_id,
                time(run.started_at),
                time(run.updated_at),
                run.owner.as_str(),
            ])?;
        }
        match session {
            Some(session) => {
                // A Herdr 2 session leaves Herdr 1's columns empty, which
                // they cannot be null for, and names its terminal instead.
                let (workspace_id, pane_id, terminal) = match &session.pane {
                    Pane::Pending => ("", "", None),
                    Pane::Herdr1 {
                        workspace_id,
                        pane_id,
                    } => (workspace_id.as_str(), pane_id.as_str(), None),
                    Pane::Herdr2 { terminal } => ("", "", Some(terminal.as_str())),
                };
                let target = session
                    .target
                    .as_ref()
                    .map(|target| encode("target_json", target))
                    .transpose()?;
                let adopted = session
                    .adopted
                    .as_ref()
                    .map(|receipt| encode("adopted_json", receipt))
                    .transpose()?;
                let mut upsert = transaction.prepare_cached(UPSERT_SESSION_SQL)?;
                upsert.execute(params![
                    run.id,
                    session.host,
                    session.session,
                    workspace_id,
                    pane_id,
                    terminal,
                    session.agent_name,
                    time(session.updated_at),
                    target,
                    matches!(session.pane, Pane::Pending),
                    adopted,
                    session.checkout_token,
                ])?;
            }
            None => {
                let mut delete =
                    transaction.prepare_cached("DELETE FROM herdr_sessions WHERE run_id = ?1")?;
                delete.execute([&run.id])?;
            }
        }
        transaction.commit()?;
        Ok(())
    }

    /// Deletes a run Sheprd owns, with its events and session.
    pub fn delete_run(&mut self, id: &str) -> Result<()> {
        self.writable()?;
        let transaction = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        refuse_foreign(&transaction, id)?;
        {
            let mut delete = transaction.prepare_cached("DELETE FROM runs WHERE id = ?1")?;
            let deleted = delete.execute([id])?;
            if deleted == 0 {
                return Err(Error::RunNotFound(id.to_owned()));
            }
        }
        for sql in [
            "DELETE FROM events WHERE run_id = ?1",
            "DELETE FROM herdr_sessions WHERE run_id = ?1",
            "DELETE FROM run_prompts WHERE run_id = ?1",
        ] {
            let mut statement = transaction.prepare_cached(sql)?;
            statement.execute([id])?;
        }
        transaction.commit()?;
        Ok(())
    }
}

fn read_items(connection: &Connection) -> Result<Vec<Item>> {
    let mut statement = connection.prepare_cached(SELECT_ITEMS_SQL)?;
    let rows = statement.query_map([], |row| Ok(item_from_row(row)))?;
    rows.map(|row| row?).collect()
}

fn read_runs(connection: &Connection) -> Result<Vec<Run>> {
    let mut statement = connection.prepare_cached(SELECT_RUNS_SQL)?;
    let rows = statement.query_map([], |row| Ok(run_from_row(row)))?;
    rows.map(|row| row?).collect()
}

fn read_sessions(connection: &Connection) -> Result<Vec<HerdrSession>> {
    let mut statement = connection.prepare_cached(SELECT_SESSIONS_SQL)?;
    let rows = statement.query_map([], |row| Ok(session_from_row(row)))?;
    rows.map(|row| row?).collect()
}

/// Points this app's runs of any other Beads source at the same bead of
/// `current`. A key that does not parse is not a bead's.
fn move_runs(transaction: &Transaction<'_>, current: &SourceKey) -> Result<()> {
    let moved: Vec<(String, String)> = {
        let mut statement =
            transaction.prepare_cached("SELECT id, issue_key FROM runs WHERE owner = ?1")?;
        let rows = statement.query_map([Owner::Sheprd.as_str()], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
        rows.collect::<rusqlite::Result<Vec<_>>>()?
            .into_iter()
            .filter_map(|(id, key)| {
                let key = key.parse::<ItemKey>().ok()?;
                (key.source.provider == Provider::Beads && key.source != *current).then(|| {
                    let moved = ItemKey {
                        source: current.clone(),
                        native_id: key.native_id,
                    };
                    (id, moved.canonical())
                })
            })
            .collect()
    };
    let mut update = transaction.prepare_cached("UPDATE runs SET issue_key = ?1 WHERE id = ?2")?;
    for (id, key) in moved {
        update.execute(params![key, id])?;
    }
    Ok(())
}

/// Fails when a run with `id` exists and another application owns it.
fn refuse_foreign(transaction: &Transaction<'_>, id: &str) -> Result<()> {
    let mut statement = transaction.prepare_cached("SELECT owner FROM runs WHERE id = ?1")?;
    let owner = statement
        .query_row([id], |row| row.get::<_, String>(0))
        .optional()?;
    match owner.map(|owner| owner.parse::<Owner>()).transpose()? {
        Some(Owner::AgentLauncher | Owner::Branch) => Err(Error::NotOwner(id.to_owned())),
        Some(Owner::Sheprd) | None => Ok(()),
    }
}

fn configure_connection(connection: &mut Connection, read_only: bool) -> Result<()> {
    connection.set_transaction_behavior(if read_only {
        TransactionBehavior::Deferred
    } else {
        TransactionBehavior::Immediate
    });
    connection.busy_timeout(BUSY_TIMEOUT)?;
    let pragmas = if read_only {
        "PRAGMA temp_store = MEMORY; PRAGMA cache_size = -4000; PRAGMA query_only = ON;"
    } else {
        "PRAGMA temp_store = MEMORY; PRAGMA cache_size = -4000; PRAGMA synchronous = NORMAL;"
    };
    connection.execute_batch(pragmas)?;
    Ok(())
}

fn insert_item(
    statement: &mut rusqlite::CachedStatement<'_>,
    source: &str,
    item: &Item,
) -> Result<()> {
    let key = &item.key;
    statement.execute(params![
        key.canonical(),
        source,
        key.source.provider.as_str(),
        key.source.host,
        key.source.repository,
        key.native_id,
        item.identifier,
        item.title,
        item.description,
        item.state,
        item.url,
        item.author,
        encode("labels_json", &item.labels)?,
        item.parent_id,
        encode("blocked_by_json", &item.blocked_by)?,
        item.priority,
        item.created_at.map(time),
        item.updated_at.map(time),
        item.pull_request
            .as_ref()
            .map(|pr| encode("pull_request_json", pr))
            .transpose()?,
        item.activity
            .as_ref()
            .map(|activity| encode("activity_json", activity))
            .transpose()?,
        item.assignee,
        item.acceptance,
    ])?;
    Ok(())
}

fn item_from_row(row: &Row<'_>) -> Result<Item> {
    let provider: String = row.get(0)?;
    Ok(Item {
        key: ItemKey {
            source: SourceKey {
                provider: provider.parse()?,
                host: row.get(1)?,
                repository: row.get(2)?,
            },
            native_id: row.get(3)?,
        },
        identifier: row.get(4)?,
        title: row.get(5)?,
        description: row.get(6)?,
        state: row.get(7)?,
        url: row.get(8)?,
        author: row.get(9)?,
        labels: decode("labels_json", &row.get::<_, String>(10)?)?,
        parent_id: row.get(11)?,
        blocked_by: decode("blocked_by_json", &row.get::<_, String>(12)?)?,
        priority: row.get(13)?,
        created_at: optional_time(row, 14, "created_at")?,
        updated_at: optional_time(row, 15, "updated_at")?,
        pull_request: optional_json::<PullRequest>(row, 16, "pull_request_json")?,
        activity: optional_json::<Activity>(row, 17, "activity_json")?,
        assignee: row.get(18)?,
        acceptance: row.get(19)?,
    })
}

fn run_from_row(row: &Row<'_>) -> Result<Run> {
    Ok(Run {
        id: row.get(0)?,
        item_key: row.get(1)?,
        workspace: optional_json::<Workspace>(row, 2, "workspace_json")?,
        agent: row.get(3)?,
        model: row.get(4)?,
        state: decode("state_json", &row.get::<_, String>(5)?)?,
        message: row.get(6)?,
        session_id: row.get(7)?,
        started_at: parse_time("started_at", row.get(8)?)?,
        updated_at: parse_time("updated_at", row.get(9)?)?,
        owner: row.get::<_, String>(10)?.parse()?,
    })
}

fn session_from_row(row: &Row<'_>) -> Result<HerdrSession> {
    Ok(HerdrSession {
        run_id: row.get(0)?,
        host: row.get(1)?,
        session: row.get(2)?,
        pane: if row.get::<_, bool>(9)? {
            Pane::Pending
        } else {
            match row.get::<_, Option<String>>(5)? {
                Some(terminal) => Pane::Herdr2 { terminal },
                None => Pane::Herdr1 {
                    workspace_id: row.get(3)?,
                    pane_id: row.get(4)?,
                },
            }
        },
        agent_name: row.get(6)?,
        updated_at: parse_time("updated_at", row.get(7)?)?,
        target: optional_json(row, 8, "target_json")?,
        adopted: optional_json(row, 10, "adopted_json")?,
        checkout_token: row.get(11)?,
    })
}

fn encode(column: &'static str, value: &impl serde::Serialize) -> Result<String> {
    serde_json::to_string(value).map_err(|source| Error::Json { column, source })
}

fn decode<T: serde::de::DeserializeOwned>(column: &'static str, json: &str) -> Result<T> {
    serde_json::from_str(json).map_err(|source| Error::Json { column, source })
}

fn optional_json<T: serde::de::DeserializeOwned>(
    row: &Row<'_>,
    index: usize,
    column: &'static str,
) -> Result<Option<T>> {
    row.get::<_, Option<String>>(index)?
        .map(|json| decode(column, &json))
        .transpose()
}

/// Times as agent-launcher's SQLite driver writes them: RFC 3339 with `+00:00`.
fn time(value: DateTime<Utc>) -> String {
    value.to_rfc3339_opts(SecondsFormat::AutoSi, false)
}

fn parse_time(column: &'static str, value: String) -> Result<DateTime<Utc>> {
    match DateTime::parse_from_rfc3339(&value) {
        Ok(time) => Ok(time.with_timezone(&Utc)),
        Err(source) => Err(Error::Time {
            column,
            value,
            source,
        }),
    }
}

fn optional_time(
    row: &Row<'_>,
    index: usize,
    column: &'static str,
) -> Result<Option<DateTime<Utc>>> {
    row.get::<_, Option<String>>(index)?
        .map(|value| parse_time(column, value))
        .transpose()
}

/// A name beside `path` no other import uses: this process's id and a
/// count of its imports.
fn staging_path(path: &Path) -> PathBuf {
    static IMPORTS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let count = IMPORTS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let mut name = path.file_name().unwrap_or_default().to_owned();
    name.push(format!(".import-{}-{count}", std::process::id()));
    path.with_file_name(name)
}

/// `legacy`, whole and consistent, into a new private file at `staging`.
fn copy(legacy: &Path, staging: &Path) -> Result<()> {
    let Some(target) = staging.to_str() else {
        return Err(Error::Database(rusqlite::Error::InvalidPath(
            staging.to_owned(),
        )));
    };
    crate::private_file::prepare(staging)?;
    let source = Connection::open_with_flags(legacy, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    source.busy_timeout(BUSY_TIMEOUT)?;
    source.execute("VACUUM INTO ?1", [target])?;
    Ok(())
}

/// Moves `staging` to `path` unless a file is there, in one step.
#[cfg(any(target_os = "macos", target_os = "linux"))]
fn publish(staging: &Path, path: &Path) -> std::io::Result<()> {
    use rustix::fs::{CWD, RenameFlags, renameat_with};
    renameat_with(CWD, staging, CWD, path, RenameFlags::NOREPLACE).map_err(std::io::Error::from)
}

/// Links `staging` at `path`, which fails when a file is there; the caller
/// removes `staging`. Unlike a rename it never replaces one.
#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn publish(staging: &Path, path: &Path) -> std::io::Result<()> {
    std::fs::hard_link(staging, path)
}
