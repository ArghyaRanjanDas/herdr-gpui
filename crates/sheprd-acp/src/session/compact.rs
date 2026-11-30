//! Shrinks old tool output before the transcript drops whole entries.
//!
//! Some agents, such as Antigravity, return every command's full output, so
//! a long turn fills the text budget with tool results within a few hundred
//! steps. Dropping the oldest entries then removes the person's prompts
//! first, and with them the turns clients group the conversation into.
//! Clipping finished tools' text keeps the conversation's shape for much
//! longer; whole entries are dropped only once that is not enough.

use std::collections::BTreeSet;

use sheprd_chat_protocol::{
    Change, Entry, EntryId, EntryKind, ToolContent, ToolStatus, Transcript,
};

use super::{MAX_ENTRIES, MAX_TRANSCRIPT_TEXT, entry_size};

/// The most bytes of one text block a finished tool keeps once the
/// transcript is over its text budget.
pub(super) const COMPACT_TOOL_TEXT: usize = 4 * 1024;
const CLIPPED: &str = "\n… (truncated)";

/// The oldest finished tool entries with their text output clipped, as many
/// as bring the transcript within its text budget, or every one that can be
/// clipped. The newest entry, and entries past [`MAX_ENTRIES`] that are
/// dropped anyway, are left alone; so are diffs, which clients total.
pub(super) fn compacted(entries: &[Entry]) -> Vec<Entry> {
    let window = &entries[entries.len().saturating_sub(MAX_ENTRIES)..];
    let mut text: usize = window.iter().map(entry_size).sum();
    let mut clipped = Vec::new();
    let Some((_, older)) = window.split_last() else {
        return clipped;
    };
    for entry in older {
        if text <= MAX_TRANSCRIPT_TEXT {
            break;
        }
        if let Some(smaller) = clip_tool(entry) {
            text -= entry_size(entry) - entry_size(&smaller);
            clipped.push(smaller);
        }
    }
    clipped
}

/// `entry` with each long text block clipped, when it is a finished tool
/// that has one.
fn clip_tool(entry: &Entry) -> Option<Entry> {
    let EntryKind::Tool(tool) = &entry.kind else {
        return None;
    };
    if !matches!(tool.status, ToolStatus::Completed | ToolStatus::Failed) {
        return None;
    }
    let long = |content: &ToolContent| matches!(content, ToolContent::Text { text } if text.len() > COMPACT_TOOL_TEXT);
    if !tool.content.iter().any(long) {
        return None;
    }
    let mut tool = tool.clone();
    for content in &mut tool.content {
        if let ToolContent::Text { text } = content
            && text.len() > COMPACT_TOOL_TEXT
        {
            let mut cut = COMPACT_TOOL_TEXT - CLIPPED.len();
            while !text.is_char_boundary(cut) {
                cut -= 1;
            }
            text.truncate(cut);
            text.push_str(CLIPPED);
        }
    }
    Some(Entry {
        id: entry.id,
        kind: EntryKind::Tool(tool),
    })
}

/// The entries whose output only the transcript holds clipped; the kept
/// thread wrote them whole before they were clipped.
#[derive(Debug, Default)]
pub(super) struct Clipped(BTreeSet<EntryId>);

impl Clipped {
    pub(super) fn insert(&mut self, id: EntryId) {
        self.0.insert(id);
    }

    /// Forgets entries the transcript dropped.
    pub(super) fn forget_before(&mut self, before: EntryId) {
        self.0 = self.0.split_off(&before);
    }

    /// Whether the kept thread should save `change`, about to apply to
    /// `transcript`. An update that leaves a clipped call's output as it
    /// is, such as a later status or title, is not saved: it would write
    /// the clipped copy over the whole output. One that brings new output
    /// makes the call whole again.
    pub(super) fn keeps(&mut self, change: &Change, transcript: &Transcript) -> bool {
        let Change::Replace { entry } = change else {
            return true;
        };
        if !self.0.contains(&entry.id) {
            return true;
        }
        let content = |entry: &Entry| match &entry.kind {
            EntryKind::Tool(tool) => Some(tool.content.clone()),
            _ => None,
        };
        let unchanged = transcript
            .entry(entry.id)
            .is_some_and(|old| content(old) == content(entry));
        if !unchanged {
            self.0.remove(&entry.id);
        }
        !unchanged
    }
}
