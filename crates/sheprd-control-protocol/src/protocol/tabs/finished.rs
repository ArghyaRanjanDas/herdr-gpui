//! Scoped tab inspection and closing definitively finished Herdr 2 agent tabs.
use serde::{Deserialize, Serialize};
pub use sheprd_client::protocol::AgentStatus;

/// Maximum tab IDs accepted in a single `tab close-finished` request.
pub const MAX_CLOSE_FINISHED_IDS: usize = 64;

fn is_zero(value: &usize) -> bool {
    *value == 0
}

/// Authoritative process lifecycle state of a Herdr 2 pane as reported by its core.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PaneLifecycle {
    /// Core reports the terminal's program is running.
    Running,
    /// Core kept the terminal after its program was lost.
    Lost,
    /// Core reports the terminal's program exited.
    Exited,
    /// No live core report is available for this pane (disconnected or absent).
    Unknown,
}

impl PaneLifecycle {
    pub fn name(self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::Lost => "lost",
            Self::Exited => "exited",
            Self::Unknown => "unknown",
        }
    }
}

/// Authoritative per-pane agent and lifecycle snapshot for a Herdr 2 terminal tab.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TabPaneInfo {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backend: Option<String>,
    /// Stable terminal address within the tab's host core (for example `t7`).
    pub id: String,
    /// Whether this pane is the caller's own terminal.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub caller: bool,
    /// Identified or reporting agent name when a live agent is running.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
    /// Authoritative agent status reported by the core; `unknown` when absent or stale.
    pub agent_status: AgentStatus,
    /// Authoritative terminal process lifecycle state reported by the core.
    pub lifecycle: PaneLifecycle,
    /// Exit code when `lifecycle` is `exited`, if reported.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i32>,
}

/// Why a tab is skipped (or ineligible) for `tab close-finished`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SkipReason {
    /// The tab drives the caller's own terminal and is always protected.
    CallerTab,
    /// The tab is not a Herdr 2 terminal tab (for example a browser page, review, or code tab).
    NotTerminalTab,
    /// The tab is a read-only mirror rather than driving its terminals.
    MirrorTab,
    /// The tab has no panes to inspect.
    NoPanes,
    /// The host's core is disconnected or has no authoritative status for one or more panes.
    StatusUnknown,
    /// One or more panes are not running a live agent (lost or exited terminal).
    NotRunning,
    /// At least one pane's agent is currently working.
    AgentWorking,
    /// At least one pane's agent is blocked waiting on input or errored.
    AgentBlocked,
    /// At least one pane's agent is idle rather than definitively finished (`done`).
    AgentIdle,
    /// At least one pane has no known agent or unknown agent status.
    AgentUnknown,
    /// Multi-pane tab mixes finished (`done`) panes with non-finished panes.
    MixedStatus,
    /// Caller-supplied tab ID does not exist in the caller's workspace and host.
    NotInWorkspace,
}

impl SkipReason {
    pub fn name(self) -> &'static str {
        match self {
            Self::CallerTab => "caller_tab",
            Self::NotTerminalTab => "not_terminal_tab",
            Self::MirrorTab => "mirror_tab",
            Self::NoPanes => "no_panes",
            Self::StatusUnknown => "status_unknown",
            Self::NotRunning => "not_running",
            Self::AgentWorking => "agent_working",
            Self::AgentBlocked => "agent_blocked",
            Self::AgentIdle => "agent_idle",
            Self::AgentUnknown => "agent_unknown",
            Self::MixedStatus => "mixed_status",
            Self::NotInWorkspace => "not_in_workspace",
        }
    }

    pub fn message(self) -> &'static str {
        match self {
            Self::CallerTab => "caller's own tab is protected",
            Self::NotTerminalTab => "not a Herdr 2 terminal tab",
            Self::MirrorTab => "read-only mirror tab",
            Self::NoPanes => "tab has no panes",
            Self::StatusUnknown => "no authoritative live status from host core",
            Self::NotRunning => "terminal is not running a live agent",
            Self::AgentWorking => "agent is still working",
            Self::AgentBlocked => "agent is blocked waiting for input or errored",
            Self::AgentIdle => "agent is idle, not definitively finished",
            Self::AgentUnknown => "no authoritative agent status",
            Self::MixedStatus => "tab has mixed finished and non-finished panes",
            Self::NotInWorkspace => "tab is not in the caller's workspace and host",
        }
    }
}

/// Whether `tab close-finished` may close this tab now, based on authoritative lifecycle state.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TabCloseEligibility {
    pub eligible: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<SkipReason>,
}

/// One tab closed (or eligible to close in dry-run) by `tab close-finished`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClosedTab {
    pub id: u64,
    pub title: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub panes: Vec<String>,
}

/// One tab skipped by `tab close-finished`, with the authoritative reason.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkippedTab {
    pub id: u64,
    /// Omitted when the tab is outside the caller's workspace and host so foreign titles never leak.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    pub reason: SkipReason,
    pub detail: String,
}

/// Summary returned by `tab close-finished`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CloseFinishedSummary {
    pub workspace: String,
    pub host: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub dry_run: bool,
    pub closed: Vec<ClosedTab>,
    pub skipped: Vec<SkippedTab>,
    /// Tabs omitted from the summary to stay within reply size bounds.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub omitted: usize,
}
