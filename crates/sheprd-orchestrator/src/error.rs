//! Orchestrator failures keep their typed causes and the path or column they
//! concern until they are shown.

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("The run's checkout and receipt were retained for inspection: {source}")]
    Retained {
        #[source]
        source: Box<Error>,
    },
    #[error(transparent)]
    ActionLock(#[from] crate::actions::lock::Error),
    #[error(transparent)]
    OwnedAgent(#[from] sheprd_remote::work::owned_agent::Error),
    #[error("No state directory is available for orchestrator state")]
    NoDataDirectory,
    #[error(transparent)]
    Private(#[from] crate::private_file::Error),
    #[error("Orchestrator database failed: {0}")]
    Database(#[from] rusqlite::Error),
    #[error("Stored {column} is not valid JSON: {source}")]
    Json {
        column: &'static str,
        #[source]
        source: serde_json::Error,
    },
    #[error("Stored {column} is not a valid time: {value:?}")]
    Time {
        column: &'static str,
        value: String,
        #[source]
        source: chrono::ParseError,
    },
    #[error("Unknown issue provider {0:?}")]
    Provider(String),
    #[error("Not an item key: {0:?}")]
    ItemKey(String),
    #[error("Unknown run owner {0:?}")]
    Owner(String),
    #[error(
        "Shared data is schema {found}; this sheprd understands up to {known}. Read-only until updated."
    )]
    NewerSchema { found: i64, known: i64 },
    #[error("Run {0} belongs to another application")]
    NotOwner(String),
    #[error("Run {0} was not found")]
    RunNotFound(String),
    #[error("{operation} failed: {source}")]
    Script {
        operation: &'static str,
        #[source]
        source: sheprd_client::Error,
    },
    /// Reading a local repository with gix.
    #[error("{operation} failed: {source}")]
    Git {
        operation: &'static str,
        #[source]
        source: Box<dyn std::error::Error + Send + Sync>,
    },
    #[error("{operation} returned unexpected output")]
    Output { operation: &'static str },
    #[error("{operation} returned invalid JSON: {source}")]
    OutputJson {
        operation: &'static str,
        #[source]
        source: serde_json::Error,
    },
    #[error("This host cannot run the orchestrator's scripts")]
    UnsupportedHost,
    #[error("A saved Orchestrator tab names a folder that is not an absolute path")]
    InvalidCheckout,
    #[error("This folder is not inside a Git repository")]
    NotARepository,
    #[error("Remote URL {0:?} names no repository")]
    RemoteUrl(String),
    #[error("Beads is not installed on this host (bd was not found)")]
    BeadsMissing,
    #[error("Bead id {0:?} is not one bd accepts")]
    BeadId(String),
    #[error(transparent)]
    Azure(#[from] super::azure::Error),
    #[error(transparent)]
    Claim(#[from] crate::beads::claim::Error),
    /// Shown as GitHub's own failure, which already names GitHub and why.
    #[error("{0}")]
    Github(#[source] Box<sheprd_github::Error>),
    #[error(transparent)]
    Gitlab(#[from] super::gitlab::Error),
    #[error("Cancelled")]
    Cancelled,
    #[error("Could not start the orchestrator's worker: {0}")]
    Worker(#[source] std::io::Error),
    #[error("Several actions are already running; try again when one finishes")]
    Busy,
    #[error("This run has no Herdr workspace to show")]
    NothingToOpen,
    #[error("This run's workspace is closed")]
    WorkspaceClosed,
    #[error("Close the open menu first")]
    MenuOpen,
    #[error("Only web addresses open here")]
    NotWebAddress,
    #[error("Show this repository's host to dispatch elsewhere")]
    HostNotShown,
    #[error("That host cannot take this repository")]
    HostCannotTake,
    #[error("Setting up the other host failed: {0}")]
    Teleport(#[source] sheprd_remote::teleport::Error),
    #[error("The pull request changed since you confirmed; look at it again before merging")]
    PullRequestChanged,
    /// A dispatched agent started, then refused its model at its first
    /// answer; `detail` is the agent's own line, cleaned and cut short.
    #[error("{}", refused_model(agent, model.as_deref(), detail))]
    ModelRefused {
        agent: String,
        model: Option<String>,
        detail: String,
    },
    /// A dispatched agent did not take its prompt, even sent again.
    #[error(
        "{agent} started but has not taken its prompt, even sent again; it is waiting in its pane. Open it and send the task there."
    )]
    PromptNotTaken { agent: String },
    /// A worktree or agent of a Herdr 2 dispatch; a cancel is [`Self::Cancelled`].
    #[error(transparent)]
    Work(sheprd_remote::work::Error),
}

impl From<sheprd_remote::work::Error> for Error {
    fn from(error: sheprd_remote::work::Error) -> Self {
        match error {
            sheprd_remote::work::Error::Cancelled => Self::Cancelled,
            error => Self::Work(error),
        }
    }
}

/// [`Error::ModelRefused`]'s text, naming the model when one was asked for.
fn refused_model(agent: &str, model: Option<&str>, detail: &str) -> String {
    match model {
        Some(model) => format!(
            "{agent} started but refused the model {model}: {detail} Pick another in the dispatch dialog, or switch models in the agent's pane."
        ),
        None => format!(
            "{agent} started but refused its own default model: {detail} Pick a model in the dispatch dialog, or switch models in the agent's pane."
        ),
    }
}

/// `map_err` adapter naming the host script that failed.
pub fn script(operation: &'static str) -> impl FnOnce(sheprd_client::Error) -> Error {
    move |source| match source {
        sheprd_client::Error::ScriptCancelled => Error::Cancelled,
        source => Error::Script { operation, source },
    }
}

pub type Result<T, E = Error> = std::result::Result<T, E>;
