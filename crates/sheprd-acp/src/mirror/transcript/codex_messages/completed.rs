//! Some native completed messages have no canonical response-item record.
//! Reconcile by native item ID after parsing, leaving tool indices unchanged
//! while the projection still uses them.

use std::{collections::HashMap, ops::Range};

use serde_json::Value;
use sheprd_chat_protocol::{Entry, EntryId, EntryKind};

use super::super::{BLOCKS, MAX_ID, Projection, TEXT, string};

#[derive(Default)]
pub(crate) struct Completed {
    messages: HashMap<String, Message>,
    superseded: Vec<Range<usize>>,
}

struct Message {
    anchor: EntryId,
    body: Body,
}

enum Body {
    Fallback(String),
    Canonical { entries: Range<usize> },
}

pub(super) fn native_id(item: &Value) -> Option<&str> {
    let id = item.get("id")?.as_str()?;
    (!id.is_empty()
        && id.len() <= MAX_ID
        && !id.chars().any(|ch| ch.is_control() || ch.is_whitespace()))
    .then_some(id)
}

impl Completed {
    pub(super) fn canonical(&mut self, id: &str, base: EntryId, entries: Range<usize>) {
        if entries.is_empty() {
            return;
        }
        let message = self
            .messages
            .entry(id.to_owned())
            .or_insert_with(|| Message {
                anchor: base,
                body: Body::Fallback(String::new()),
            });
        message.anchor = message.anchor.min(base);
        if let Body::Canonical { entries } =
            std::mem::replace(&mut message.body, Body::Canonical { entries })
        {
            self.superseded.push(entries);
        }
    }
}

impl Projection {
    pub(in crate::mirror::transcript) fn codex_completed(&mut self, base: EntryId, record: &Value) {
        let item = &record["payload"]["item"];
        if string(item, "type") != "AgentMessage"
            || !matches!(string(item, "phase"), "commentary" | "final_answer")
            || item
                .get("role")
                .is_some_and(|role| role.as_str() != Some("assistant"))
        {
            return;
        }
        let Some(id) = native_id(item) else {
            return;
        };
        let Some(blocks) = item["content"].as_array() else {
            return;
        };
        if blocks.len() > BLOCKS {
            self.transcript.truncated = true;
            return;
        }
        if !blocks.iter().all(|block| {
            string(block, "type") == "Text" && block.get("text").is_some_and(Value::is_string)
        }) {
            return;
        }
        let mut text = String::new();
        for block in blocks {
            let content = string(block, "text");
            if content.is_empty() {
                continue;
            }
            if !text.is_empty() && text.len() < TEXT {
                text.push('\n');
            }
            let room = TEXT.saturating_sub(text.len());
            text.push_str(&self.clip(content, room));
        }
        if text.is_empty() {
            return;
        }
        let message = self
            .completed
            .messages
            .entry(id.to_owned())
            .or_insert_with(|| Message {
                anchor: base,
                body: Body::Fallback(String::new()),
            });
        message.anchor = message.anchor.min(base);
        if matches!(message.body, Body::Fallback(_)) {
            message.body = Body::Fallback(text);
        }
    }

    pub(in crate::mirror::transcript) fn finish_codex_messages(&mut self) {
        let completed = std::mem::take(&mut self.completed);
        if completed.messages.is_empty() {
            return;
        }
        let mut discarded = vec![false; self.transcript.entries.len()];
        for range in completed.superseded {
            if let Some(entries) = discarded.get_mut(range) {
                entries.fill(true);
            }
        }
        let mut fallback = Vec::new();
        for message in completed.messages.into_values() {
            match message.body {
                Body::Fallback(text) => fallback.push(Entry {
                    id: message.anchor,
                    kind: EntryKind::Agent { text },
                }),
                Body::Canonical { entries } => {
                    if let Some(entries) = self.transcript.entries.get_mut(entries)
                        && let Some(first) = entries.first().map(|entry| entry.id)
                    {
                        for entry in entries {
                            entry.id = EntryId(message.anchor.0 + (entry.id.0 - first.0));
                        }
                    }
                }
            }
        }
        let mut index = 0;
        self.transcript.entries.retain(|_| {
            let keep = !discarded[index];
            index += 1;
            keep
        });
        self.transcript.entries.extend(fallback);
        self.transcript
            .entries
            .sort_unstable_by_key(|entry| entry.id);
    }
}
