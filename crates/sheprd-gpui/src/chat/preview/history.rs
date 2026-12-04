//! Synthetic history controls and a blocked original editor; no peer is contacted.

use super::PANE;
use crate::SheprdWindow;
use sheprd_chat_protocol::{Entry, EntryId, EntryKind, HistoryCursor, HistoryPage, Transcript};
use sheprd_client::protocol::AgentStatus;

pub(super) fn apply(transcript: &mut Transcript) {
    let epoch = uuid::Uuid::nil();
    transcript.history = Some(HistoryPage {
        older: Some(HistoryCursor { epoch, offset: 100 }),
        newer: Some(HistoryCursor { epoch, offset: 200 }),
        is_live: false,
    });
    transcript.entries = vec![Entry {
        id: EntryId(100),
        kind: EntryKind::Agent {
            text: "## Earlier conversation\n\nThis is a bounded historical page. Older and newer pages are available; Latest returns to the live conversation.\n\nThe original terminal editor stays below the reader.".into(), // i18n: data
        },
    }];
}

pub(super) fn blocked(view: &mut SheprdWindow) {
    if let Some(snapshot) = &mut view.live.snapshot {
        let snapshot = std::sync::Arc::make_mut(snapshot);
        if let Some(agent) = snapshot
            .agents
            .iter_mut()
            .find(|agent| agent.pane_id == PANE)
        {
            agent.agent_status = AgentStatus::Blocked;
        }
    }
    view.endpoints[0].live = view.live.clone();
}
