use crate::i18n::fl;
use sheprd_chat_protocol::{ActivityState, ToolStatus};

/// Where a tool call's card says it stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ToolState {
    Done,
    Failed,
    Pending,
    Running,
    Stopped,
}

impl ToolState {
    /// The word the card shows.
    pub(super) fn label(self) -> String {
        match self {
            Self::Done => fl!("chat-tool-state-done"),
            Self::Failed => fl!("chat-tool-state-failed"),
            Self::Pending => fl!("chat-tool-state-pending"),
            Self::Running => fl!("chat-tool-state-running"),
            Self::Stopped => fl!("chat-tool-state-stopped"),
        }
    }
}

/// Where a tool call's card says it stands: what it started when it
/// started something, which can outlive the call, else the call.
pub(super) fn tool_state(activity: Option<ActivityState>, status: ToolStatus) -> ToolState {
    match (activity, status) {
        (Some(ActivityState::Running), _) | (None, ToolStatus::InProgress) => ToolState::Running,
        (Some(ActivityState::Finished), _) | (None, ToolStatus::Completed) => ToolState::Done,
        (Some(ActivityState::Failed), _) | (None, ToolStatus::Failed) => ToolState::Failed,
        (Some(ActivityState::Killed), _) => ToolState::Stopped,
        (None, ToolStatus::Pending) => ToolState::Pending,
    }
}
