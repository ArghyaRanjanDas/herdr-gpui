//! Worktree notes, and the work flows that end in a dialog of the app's own:
//! restoring a checkpoint, running a worktree script, teleporting, and
//! fanning a prompt out. A command opens the flow already pointed at the
//! caller's checkout; the user still confirms it in the app.
use serde::{Deserialize, Serialize};

pub mod remote;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum WorkOp {
    /// List the app-kept worktrees on the caller's host.
    KeptList {},
    ProjectGroups {},
    /// Open the new-worktree dialog; the user confirms creation.
    KeptCreate {
        branch: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        backend: Option<sheprd_backend::WorktreeBackend>,
    },
    /// Open the existing-checkout picker for the caller's repository.
    KeptOpen {},
    /// Open the caller's checkout deletion dialog.
    KeptDelete {},
    /// Every worktree note, most recently edited first.
    Notes,
    /// The note on the caller's checkout.
    Note,
    /// Replace the caller's checkout's note; empty text clears it.
    SetNote {
        text: String,
    },
    /// Whether the caller's workspace is muted.
    MuteStatus,
    /// Mute or unmute the caller's workspace.
    Mute {
        muted: bool,
    },
    /// Open the checkpoints of the caller's checkout, with `id` chosen to
    /// restore once the user confirms.
    Restore {
        #[serde(default)]
        id: Option<String>,
    },
    /// Run one of the caller's repository's worktree scripts in a new tab.
    /// An untrusted script still asks the user first.
    Script {
        kind: Script,
    },
    /// Open the teleport dialog for the caller's worktree, reviewing `host`.
    Teleport {
        host: String,
    },
    /// Open the fan-out dialog with this prompt and these agents.
    FanOut(FanOutRequest),
    /// Read-only listing of tabs strictly in the caller's workspace and host.
    Tabs {},
    /// Close only Herdr 2 terminal tabs in the caller's workspace and host
    /// proven definitively finished by authoritative lifecycle state.
    CloseFinishedTabs {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ids: Option<Vec<u64>>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        dry_run: bool,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Script {
    Setup,
    Run,
    Archive,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FanOutRequest {
    pub prompt: String,
    /// Agent kinds by name (`claude`, `codex`, ...), each with how many.
    pub agents: Vec<(String, u8)>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoteInfo {
    pub host: String,
    pub repository: String,
    pub branch: String,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectGroupInfo {
    pub id: String,
    pub name: String,
    pub folded: bool,
}

/// The caller's workspace's mute.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MuteInfo {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backend: Option<String>,
    pub host: String,
    pub workspace: String,
    /// The workspace itself is muted.
    pub muted: bool,
    /// Its whole host is muted, which silences it either way.
    pub host_muted: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Reply {
    ProjectGroups {
        groups: Vec<ProjectGroupInfo>,
    },
    Worktrees {
        worktrees: Vec<WorktreeInfo>,
    },
    /// The most recent notes that fit one answer; `omitted` older ones did not.
    Notes {
        notes: Vec<NoteInfo>,
        #[serde(default)]
        omitted: usize,
    },
    Note {
        note: Option<NoteInfo>,
    },
    Mute {
        mute: MuteInfo,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorktreeInfo {
    pub host: String,
    pub workspace: String,
    pub path: String,
    pub branch: Option<String>,
    pub linked: bool,
    /// On a main checkout another workspace already works in: `checkout`,
    /// or `contended` while agents work in both at once. Absent otherwise,
    /// and from older apps.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shared_checkout: Option<String>,
}

#[cfg(test)]
mod tests;
