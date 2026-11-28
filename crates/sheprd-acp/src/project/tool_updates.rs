//! A tool start carries a complete set of fields. Subsequent updates only
//! replace the fields present on the wire.

use super::{MAX_SKIPPED, Projector, Tag, activity, apply_fields, claude_code, subagents, todos};
use acp::v1 as wire;
use sheprd_chat_protocol::{Change, EntryKind, Transcript};

impl Projector {
    pub(super) fn project_tool(
        &mut self,
        transcript: &Transcript,
        update: wire::ToolCallUpdate,
        now: u64,
    ) -> Vec<Change> {
        let id = update.tool_call_id.0.as_ref();
        let meta = update.meta.as_ref();
        let fields = update.fields;
        let input = fields.raw_input.as_ref();
        let tag = Tag::read(meta)
            .or_else(|| claude_code::tag(meta, input, fields.status))
            .or_else(|| self.direct_tag(id, meta, input, fields.status));
        let previous = self.tools.get(id).and_then(|key| transcript.entry(*key));
        let child = subagents::from_child(meta)
            || self.skipped.contains_key(id)
            || previous.is_some_and(
                |entry| matches!(&entry.kind, EntryKind::Tool(tool) if tool.parent.is_some()),
            );
        let tag = if child {
            tag
        } else {
            self.calls.tag(transcript, id, tag, &fields)
        };
        let ended = matches!(
            fields.status,
            Some(wire::ToolCallStatus::Completed | wire::ToolCallStatus::Failed)
        );
        if self.todos.contains(id) {
            let stays = tag == Tag::default() && todos::stays_tool(fields.kind, input);
            if !stays || ended {
                self.todos.remove(id);
            }
            if stays {
                return self.todo_plan(input);
            }
        } else if tag == Tag::default()
            && previous.is_none()
            && !child
            && self.todos.len() < MAX_SKIPPED
            && todos::is_tool(
                fields.name.as_deref(),
                fields.title.as_deref().unwrap_or_default(),
                fields.kind.unwrap_or_default(),
                input,
            )
        {
            if !ended {
                self.todos.insert(id.to_owned());
            }
            return self.todo_plan(input);
        }
        // A late report for a card evicted from the transcript only updates
        // its rail row. It cannot bring back a bare card.
        if previous.is_none()
            && let Some(report) = tag.activity.clone()
            && let Some(known) = transcript.activity(id)
        {
            return activity::record(transcript, id, &known.label, report, now)
                .into_iter()
                .collect();
        }
        self.tagged(transcript, id, &tag, now, |tool| apply_fields(tool, fields))
    }
}
