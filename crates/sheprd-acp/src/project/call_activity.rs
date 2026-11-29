//! Activity carried by ordinary ACP tool calls. Bridge and child-session
//! reports take precedence because they can follow a job beyond its call.

use std::collections::HashMap;

use acp::v1 as wire;
use serde_json::Value;
use sheprd_chat_protocol::{ActivityKind, ActivityState, Change, MAX_ACTIVITY_TEXT, Transcript};

use super::{MAX_ACTIVITIES_TRACKED, MAX_ENTRY_TEXT, Report, Tag, activity};

#[derive(Clone, Copy, Debug, PartialEq)]
enum Lifetime {
    Invocation,
    AcrossTurns,
    UntilTurnEnds,
}

#[derive(Debug)]
struct Call {
    antigravity_command: bool,
    kind: ActivityKind,
    lifetime: Lifetime,
}

#[derive(Debug, Default)]
pub(super) struct Calls(HashMap<String, Call>);

impl Calls {
    pub(super) fn tag(
        &mut self,
        transcript: &Transcript,
        id: &str,
        tag: Tag,
        fields: &wire::ToolCallUpdateFields,
    ) -> Tag {
        if tag != Tag::default() {
            self.0.remove(id);
            return tag;
        }
        if !self.0.contains_key(id) {
            if transcript.activity(id).is_some()
                || id.len() > MAX_ACTIVITY_TEXT
                || self.0.len() >= MAX_ACTIVITIES_TRACKED
                || matches!(
                    fields.status,
                    Some(wire::ToolCallStatus::Failed | wire::ToolCallStatus::Completed)
                )
            {
                return tag;
            }
            let Some(kind) = kind(fields) else { return tag };
            self.0.insert(
                id.to_owned(),
                Call {
                    kind,
                    lifetime: Lifetime::Invocation,
                    antigravity_command: fields.name.as_deref() == Some("run_command")
                        || transcript.agent.eq_ignore_ascii_case("antigravity"),
                },
            );
        }
        let Some(call) = self.0.get_mut(id) else {
            return tag;
        };
        let decoded = fields.raw_output.as_ref().and_then(decode_output);
        let output = decoded.as_ref().or(fields.raw_output.as_ref());
        let exit = output
            .and_then(|v| v.get("exit_code"))
            .and_then(Value::as_i64);
        if let Some(data) = output
            && data.get("execution_state").and_then(Value::as_str) == Some("background_running")
            && data.get("work_id").and_then(Value::as_str).is_some()
        {
            // Muse keeps sending its launch receipt on the final update.
            // ACP status follows the actual job, even after the prompt returns.
            call.lifetime = Lifetime::AcrossTurns;
        }
        if call.antigravity_command && fields.content.as_deref().is_some_and(background_receipt) {
            call.lifetime = Lifetime::UntilTurnEnds;
        }
        let state = match fields.status {
            Some(wire::ToolCallStatus::Failed) => ActivityState::Failed,
            Some(wire::ToolCallStatus::Completed) if exit.is_some_and(|code| code != 0) => {
                ActivityState::Failed
            }
            Some(wire::ToolCallStatus::Completed)
                if exit.is_some() || call.lifetime != Lifetime::UntilTurnEnds =>
            {
                ActivityState::Finished
            }
            _ => ActivityState::Running,
        };
        let mut report = Report::new(call.kind, state);
        if let Some(input) = &fields.raw_input {
            report.label = ["CommandLine", "command", "cmd", "description", "Role"]
                .iter()
                .find_map(|key| input.get(*key)?.as_str())
                .map(activity::clip);
        }
        if state != ActivityState::Running {
            self.0.remove(id);
        }
        Tag::activity(report)
    }

    pub(super) fn turn_ended(
        &mut self,
        transcript: &Transcript,
        now: u64,
        completed: bool,
    ) -> Vec<Change> {
        let mut changes = Vec::new();
        self.0.retain(|id, call| {
            if call.lifetime == Lifetime::AcrossTurns {
                return true;
            }
            let state = if call.lifetime == Lifetime::UntilTurnEnds && completed {
                ActivityState::Finished
            } else {
                ActivityState::Killed
            };
            changes.extend(activity::record(
                transcript,
                id,
                id,
                Report::new(call.kind, state),
                now,
            ));
            false
        });
        changes
    }
}

fn decode_output(output: &Value) -> Option<Value> {
    let text = output.as_str()?;
    (text.len() <= MAX_ENTRY_TEXT && text.trim_start().starts_with('{'))
        .then(|| serde_json::from_str(text).ok())
        .flatten()
}

fn background_receipt(content: &[wire::ToolCallContent]) -> bool {
    let [wire::ToolCallContent::Content(block)] = content else {
        return false;
    };
    let wire::ContentBlock::Text(text) = &block.content else {
        return false;
    };
    text.text
        .trim()
        .strip_prefix("Tool is running as a background task with task id: ")
        .is_some_and(|id| !id.is_empty() && !id.contains(char::is_whitespace))
}

fn kind(fields: &wire::ToolCallUpdateFields) -> Option<ActivityKind> {
    Some(match fields.name.as_deref() {
        Some("monitor" | "Monitor") => ActivityKind::Monitor,
        Some("Agent")
            if fields.raw_input.as_ref().is_some_and(|input| {
                input.get("prompt").is_some_and(Value::is_string)
                    && input.get("run_in_background").and_then(Value::as_bool) != Some(true)
            }) =>
        {
            ActivityKind::Subagent
        }
        Some("invoke_subagent") => ActivityKind::Subagent,
        Some("workflow" | "run_workflow") => ActivityKind::Other,
        Some("bash_input" | "write_stdin") => return None,
        Some(
            "bash" | "Shell" | "run_shell_command" | "shell_command" | "exec_command"
            | "run_command",
        ) if fields.kind.unwrap_or_default() == wire::ToolKind::Other => ActivityKind::Shell,
        _ if fields.kind == Some(wire::ToolKind::Execute) => ActivityKind::Shell,
        _ => return None,
    })
}
