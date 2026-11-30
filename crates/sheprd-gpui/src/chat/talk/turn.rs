//! The answer to a prompt said aloud, followed as the transcript changes:
//! the person's message is the first one after `after`, the entry that was
//! last when it was sent, and the answer is the agent's text after it.
//! What it has seen stays, as a long turn may push the prompt and early
//! answer out of the transcript's kept entries before the turn ends. The
//! phone follows its answers the same way (`SpokenTurn.swift`).

use sheprd_chat_protocol::{EntryId, EntryKind, Status, Transcript};
use std::collections::BTreeMap;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct SpokenTurn {
    /// The entry that was last when the prompt went; none in an empty chat.
    after: Option<EntryId>,
    /// The person's message, once it reached the chat.
    prompt: Option<EntryId>,
    /// The agent's messages by id, kept when the transcript drops them.
    said: BTreeMap<EntryId, String>,
    /// What the agent is doing now, while it has said nothing.
    doing: Option<String>,
    /// The turn ended, or the chat stopped: no more words come.
    over: bool,
    /// Whether the chat was seen working after the prompt arrived, so an
    /// idle chat then means the turn ended even when its end was dropped.
    worked: bool,
}

impl SpokenTurn {
    pub(crate) fn new(after: Option<EntryId>) -> Self {
        Self {
            after,
            ..Self::default()
        }
    }

    pub(crate) fn arrived(&self) -> bool {
        self.prompt.is_some()
    }

    pub(crate) fn over(&self) -> bool {
        self.over
    }

    pub(crate) fn doing(&self) -> Option<&str> {
        self.doing.as_deref()
    }

    /// The agent's words so far, its messages a paragraph apart.
    pub(crate) fn answer(&self) -> String {
        let said: Vec<&str> = self.said.values().map(String::as_str).collect();
        said.join("\n\n")
    }

    /// Takes in the transcript as it is now.
    pub(crate) fn update(&mut self, transcript: &Transcript) {
        if self.over {
            return;
        }
        let entries = &transcript.entries;
        if self.prompt.is_none() {
            self.prompt = entries
                .iter()
                .find(|entry| {
                    matches!(entry.kind, EntryKind::User { .. })
                        && self.after.is_none_or(|after| entry.id > after)
                })
                .map(|entry| entry.id);
        }
        let Some(prompt) = self.prompt else {
            self.over = matches!(
                transcript.status,
                Status::Failed { .. } | Status::Exited { .. }
            );
            return;
        };
        for entry in entries.iter().filter(|entry| entry.id > prompt) {
            match &entry.kind {
                EntryKind::Agent { text } => {
                    if self.said.get(&entry.id) != Some(text) {
                        self.said.insert(entry.id, text.clone());
                    }
                    self.doing = None;
                }
                EntryKind::Tool(tool) => self.doing = Some(tool.title.clone()),
                // The turn ended, or a later prompt started another.
                EntryKind::Turn(_) | EntryKind::User { .. } => {
                    self.over = true;
                    break;
                }
                _ => {}
            }
        }
        match transcript.status {
            Status::Working => self.worked = true,
            Status::Idle => self.over |= self.worked,
            Status::Starting => {}
            Status::Failed { .. } | Status::Exited { .. } => self.over = true,
        }
    }
}

#[cfg(test)]
mod tests;
