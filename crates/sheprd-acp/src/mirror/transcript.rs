//! Bounded, pure projections of native Codex rollout and Claude JSONL records.
//! Logs are data: no links, tool calls, permissions, or files in them are run.

use std::collections::{HashMap, HashSet};

use serde_json::Value;
use sheprd_chat_protocol::{
    Author, ConfigOption, Entry, EntryId, EntryKind, OptionCategory, OptionKind, SessionInfo, Tool,
    ToolContent, ToolStatus, Transcript, Usage,
};

#[cfg(test)]
use super::Error;
use super::Result;
use crate::agents::Agent;
#[cfg(test)]
use crate::session::keep_from;
use crate::session::{MAX_ENTRIES, MAX_TRANSCRIPT_TEXT};

mod activities;
mod codex_messages;
mod commands;
mod notices;
mod question_replies;
mod source;
pub(crate) use source::Source;
mod tool_activity;
mod tool_metadata;

use question_replies::QuestionKey;

const TAIL: u64 = 8 * 1024 * 1024;
const RECORD: usize = 1024 * 1024;
const TEXT: usize = 128 * 1024;
const BLOCKS: usize = 1024;
/// The longest session, record, or tool call id kept.
const MAX_ID: usize = 512;
/// The longest tool title or reported option value kept.
const MAX_TITLE: usize = 256;
/// The longest working directory kept.
const MAX_CWD: usize = 4096;

/// The agents whose native logs can be projected.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum TranscriptAgent {
    Claude,
    Codex,
}

impl From<TranscriptAgent> for Agent {
    fn from(agent: TranscriptAgent) -> Self {
        match agent {
            TranscriptAgent::Claude => Self::Claude,
            TranscriptAgent::Codex => Self::Codex,
        }
    }
}

impl TryFrom<Agent> for TranscriptAgent {
    /// The agent itself, which keeps no log this module reads.
    type Error = Agent;

    fn try_from(agent: Agent) -> Result<Self, Self::Error> {
        match agent {
            Agent::Claude => Ok(Self::Claude),
            Agent::Codex => Ok(Self::Codex),
            Agent::Antigravity
            | Agent::Copilot
            | Agent::Gemini
            | Agent::Kimi
            | Agent::Muse
            | Agent::Opencode
            | Agent::Pi => Err(agent),
        }
    }
}

/// Who wrote a message record, read once from its native role or channel.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Role {
    User,
    Agent,
    Thought,
}

impl Role {
    /// The author of a native `user` or `assistant` record; other roles,
    /// such as system or developer messages, are not shown.
    fn of(role: &str) -> Option<Self> {
        match role {
            "user" => Some(Self::User),
            "assistant" => Some(Self::Agent),
            _ => None,
        }
    }

    fn author(self) -> Option<Author> {
        match self {
            Self::User => Some(Author::User),
            Self::Agent => Some(Author::Agent),
            Self::Thought => None,
        }
    }
}

/// A Codex `session_meta` payload's session id. The observer verifies a file
/// with this same reader, so both always agree on which session it holds.
pub(crate) fn codex_session(payload: &Value) -> Option<&str> {
    payload
        .get("id")
        .or_else(|| payload.get("session_id"))
        .and_then(Value::as_str)
}

fn limited(text: &str, limit: usize) -> String {
    let end = text.floor_char_boundary(limit.min(text.len()));
    text[..end].to_owned()
}

fn string<'a>(value: &'a Value, key: &str) -> &'a str {
    value.get(key).and_then(Value::as_str).unwrap_or_default()
}

/// The content block types whose `text` is shown as the message's words.
const TEXT_BLOCKS: [&str; 4] = ["text", "input_text", "output_text", "summary_text"];

fn text_block(block: &Value) -> bool {
    TEXT_BLOCKS.contains(&string(block, "type"))
}

#[derive(Default)]
struct Projection {
    activity: tool_activity::Activity,
    answered: HashMap<QuestionKey, sheprd_chat_protocol::QuestionAnswer>,
    /// Claude Code's sub-agents and background shells in the log.
    background: crate::claude::background::Background,
    /// The Claude compaction notice still waiting for the summary Claude
    /// writes after it, by its index in the entries.
    compacted: Option<usize>,
    completed: codex_messages::Completed,
    /// The tool each call ran, by call id.
    names: HashMap<String, String>,
    transcript: Transcript,
    tools: HashMap<String, usize>,
}

impl Projection {
    /// `text` cut to `limit` bytes, noting in the transcript when it was cut.
    fn clip(&mut self, text: &str, limit: usize) -> String {
        self.transcript.truncated |= text.len() > limit;
        limited(text, limit)
    }

    /// A record's words, a string or its text blocks one per line, within
    /// [`TEXT`].
    fn text(&mut self, value: &Value) -> String {
        if let Some(value) = value.as_str() {
            return self.clip(value, TEXT);
        }
        let Some(blocks) = value.as_array() else {
            return String::new();
        };
        self.transcript.truncated |= blocks.len() > BLOCKS;
        let mut out = String::new();
        for block in blocks.iter().take(BLOCKS).filter(|block| text_block(block)) {
            if out.len() >= TEXT {
                self.transcript.truncated = true;
                break;
            }
            if !out.is_empty() {
                out.push('\n');
            }
            let room = TEXT.saturating_sub(out.len());
            out.push_str(&self.clip(string(block, "text"), room));
        }
        out
    }

    fn push(&mut self, id: EntryId, kind: EntryKind) {
        self.transcript.entries.push(Entry { id, kind });
    }

    fn message(&mut self, id: EntryId, role: Role, text: String) {
        if text.is_empty() {
            return;
        }
        let kind = match role {
            Role::User => EntryKind::User {
                guest: None,
                text: crate::project::shown(&text).to_owned(),
                files: 0,
                note: None,
            },
            Role::Agent => EntryKind::Agent { text },
            Role::Thought => EntryKind::Thought { text },
        };
        self.push(id, kind);
    }

    fn tool(&mut self, id: EntryId, call: &str, name: &str, input: &Value) {
        if call.is_empty() || name.is_empty() || call.len() > MAX_ID {
            return;
        }
        let index = self.transcript.entries.len();
        self.activity.record(index, name, input);
        let described = tool_metadata::describe(name, input);
        let input = input
            .as_str()
            .map_or_else(|| input.to_string(), str::to_owned);
        let tool = Tool {
            call_id: call.to_owned(),
            content: vec![ToolContent::Text {
                text: self.clip(&input, TEXT),
            }],
            kind: described.kind,
            locations: described.locations,
            parent: None,
            started_ms: None,
            status: ToolStatus::Pending,
            title: described.title,
        };
        self.tools
            .insert(call.to_owned(), self.transcript.entries.len());
        self.push(id, EntryKind::Tool(tool));
    }

    fn output(&mut self, call: &str, output: &Value, status: ToolStatus) {
        let Some(&index) = self.tools.get(call) else {
            return;
        };
        let content = if output.is_object() {
            self.clip(&output.to_string(), TEXT)
        } else {
            self.text(output)
        };
        self.activity.output(
            index,
            output,
            &content,
            status == ToolStatus::Failed,
            &mut self.transcript.entries,
        );
        let EntryKind::Tool(tool) = &mut self.transcript.entries[index].kind else {
            return;
        };
        if !content.is_empty() {
            tool.content.truncate(1);
            tool.content.push(ToolContent::Text { text: content });
        }
    }

    fn codex(&mut self, id: EntryId, record: &Value) {
        let payload = &record["payload"];
        match string(record, "type") {
            "session_meta" => {
                let session = codex_session(payload).unwrap_or_default();
                self.session(session, string(payload, "cwd"));
            }
            "turn_context" => {
                self.reported_option(OptionCategory::Model, "model", string(payload, "model"));
                self.reported_option(
                    OptionCategory::ThoughtLevel,
                    "thinking",
                    string(payload, "effort"),
                );
            }
            "compacted" => {
                let message = string(payload, "message");
                self.transcript.truncated |= message.len() > TEXT;
                self.push(id, notices::compacted(message));
                if let Some(answers) = payload["retained_context"]["verified_answers"].as_array() {
                    self.transcript.truncated |= answers.len() >= BLOCKS;
                    for (index, answer) in answers.iter().take(BLOCKS - 1).enumerate() {
                        if let Some(notice) = self.retained_answer(answer, "order") {
                            self.push(EntryId(id.0 + index as u64 + 1), notice);
                        }
                    }
                }
            }
            "retained_context" if string(payload, "type") == "verified_answer" => {
                if let Some(notice) = self.retained_answer(payload, "acceptance_order") {
                    self.push(id, notice);
                }
            }
            "event_msg" if string(payload, "type") == "item_completed" => {
                self.codex_completed(id, record);
            }
            "event_msg" if string(payload, "type") == "token_count" => {
                let info = &payload["info"];
                if let (Some(size), Some(used)) = (
                    info["model_context_window"]
                        .as_u64()
                        .filter(|size| *size > 0),
                    info["last_token_usage"]["total_tokens"].as_u64(),
                ) {
                    self.transcript.usage = Some(Usage {
                        cost: None,
                        size,
                        used,
                    });
                }
            }
            "response_item" => match string(payload, "type") {
                "message" => self.codex_message(id, record),
                "reasoning" => {
                    let summary = self.text(&payload["summary"]);
                    self.message(id, Role::Thought, summary);
                }
                "function_call" => self.tool(
                    id,
                    string(payload, "call_id"),
                    string(payload, "name"),
                    &payload["arguments"],
                ),
                "custom_tool_call" => self.tool(
                    id,
                    string(payload, "call_id"),
                    string(payload, "name"),
                    &payload["input"],
                ),
                "function_call_output" | "custom_tool_call_output" => self.output(
                    string(payload, "call_id"),
                    &payload["output"],
                    ToolStatus::Completed,
                ),
                _ => {}
            },
            // event_msg often repeats response_item text. Read one canonical
            // representation, never turn historical approval events into UI.
            _ => {}
        }
    }

    fn session(&mut self, id: &str, cwd: &str) {
        if id.is_empty() {
            return;
        }
        self.transcript.session = Some(SessionInfo {
            can_steer: false,
            continued: None,
            id: limited(id, MAX_ID),
            cwd: (!cwd.is_empty()).then(|| limited(cwd, MAX_CWD)),
            title: None,
        });
    }

    fn reported_option(&mut self, category: OptionCategory, id: &str, value: &str) {
        if value.is_empty() {
            return;
        }
        let option = ConfigOption {
            category,
            description: None,
            id: id.into(),
            // Empty choices expose only the reported value, never a setter.
            kind: OptionKind::Select {
                choices: Vec::new(),
                current: limited(value, MAX_TITLE),
            },
            name: id.into(),
        };
        if let Some(existing) = self
            .transcript
            .options
            .iter_mut()
            .find(|item| item.id == id)
        {
            *existing = option;
        } else {
            self.transcript.options.push(option);
        }
    }

    fn claude(&mut self, base: EntryId, record: &Value) {
        if record["isSidechain"] == true {
            return;
        }
        if string(record, "type") == "system" && string(record, "subtype") == "compact_boundary" {
            self.compacted = Some(self.transcript.entries.len());
            self.push(base, notices::compacted(""));
            return;
        }
        let Some(role) = Role::of(string(record, "type")) else {
            return;
        };
        self.session(string(record, "sessionId"), string(record, "cwd"));
        if role == Role::Agent {
            self.reported_option(
                OptionCategory::Model,
                "model",
                string(&record["message"], "model"),
            );
        }
        let content = &record["message"]["content"];
        if let Some(content) = content.as_str() {
            self.claude_message(base, role, record, content);
            return;
        }
        let Some(blocks) = content.as_array() else {
            return;
        };
        if blocks.len() > BLOCKS {
            self.transcript.truncated = true;
        }
        for (index, block) in blocks.iter().take(BLOCKS).enumerate() {
            let id = EntryId(base.0 + index as u64);
            match string(block, "type") {
                "text" => self.claude_message(id, role, record, string(block, "text")),
                "thinking" if role == Role::Agent => {
                    let thought = self.clip(string(block, "thinking"), TEXT);
                    self.message(id, Role::Thought, thought);
                }
                "tool_use" if role == Role::Agent => {
                    let (call, name) = (string(block, "id"), string(block, "name"));
                    self.tool(id, call, name, &block["input"]);
                    self.activity_started(call, name, &block["input"], record);
                }
                "tool_result" if role == Role::User => {
                    let call = string(block, "tool_use_id");
                    let failed = block["is_error"] == true;
                    self.output(
                        call,
                        &block["content"],
                        if failed {
                            ToolStatus::Failed
                        } else {
                            ToolStatus::Completed
                        },
                    );
                    self.activity_result(call, failed, &block["content"], blocks.len(), record);
                }
                _ => {}
            }
        }
    }

    fn claude_message(&mut self, id: EntryId, role: Role, record: &Value, content: &str) {
        if role == Role::User {
            self.activity_notified(record, content);
        }
        if role == Role::User && record["isCompactSummary"] == true {
            self.compact_summary(id, content);
            return;
        }
        if role == Role::User
            && let Some(command) = commands::command(content)
        {
            self.transcript.truncated |= content.len() > TEXT;
            if let commands::Command::Show(notice) = command {
                self.push(id, notice);
            }
            return;
        }
        if role == Role::User
            && let Some(notice) = notices::project(record, content)
        {
            self.transcript.truncated |= content.len() > TEXT;
            self.push(id, notice);
        } else {
            let content = self.clip(content, TEXT);
            self.message(id, role, content);
        }
    }
}

impl Projection {
    /// The summary Claude carries a compacted conversation on with. It is
    /// written as the person's message, but they never typed it: it goes in
    /// the details of the compaction notice before it, or of its own.
    fn compact_summary(&mut self, id: EntryId, content: &str) {
        self.transcript.truncated |= content.len() > TEXT;
        let waiting = self
            .compacted
            .take()
            .and_then(|index| self.transcript.entries.get_mut(index));
        if let Some(Entry {
            kind:
                EntryKind::Notice {
                    details: details @ None,
                    ..
                },
            ..
        }) = waiting
        {
            *details = Some(notices::details(content));
            return;
        }
        self.push(id, notices::compacted(content));
    }

    fn new(agent: TranscriptAgent, offset: u64) -> Self {
        Self {
            transcript: Transcript {
                agent: Agent::from(agent).display_name().to_owned(),
                read_only: true,
                truncated: offset > 0,
                ..Transcript::default()
            },
            ..Projection::default()
        }
    }

    fn records(&mut self, agent: TranscriptAgent, bytes: &[u8], mut offset: u64, neighbors: bool) {
        let mut seen = HashSet::new();
        for line in bytes.split_inclusive(|byte| *byte == b'\n') {
            let start = offset;
            offset = offset.saturating_add(line.len() as u64);
            // A writer may be halfway through its final JSON record.
            if line.last() != Some(&b'\n') {
                break;
            }
            let record_limit = match agent {
                TranscriptAgent::Codex => TAIL as usize,
                TranscriptAgent::Claude => RECORD,
            };
            if line.len() > record_limit {
                self.transcript.truncated = true;
                continue;
            }
            // Neighbor probes inspect only candidate assistant messages. In
            // particular, tool arguments and outputs are never projected here.
            if neighbors
                && ![b"\"AgentMessage\"".as_slice(), b"\"assistant\"".as_slice()]
                    .iter()
                    .any(|token| line.windows(token.len()).any(|part| part == *token))
            {
                continue;
            }
            let Ok(record) = serde_json::from_slice::<Value>(line) else {
                self.transcript.truncated |= line.len() > RECORD;
                continue;
            };
            if line.len() > RECORD && !codex_messages::image_record(&record) {
                self.transcript.truncated = true;
                continue;
            }
            let Some(base) = start
                .checked_add(1)
                .and_then(|offset| offset.checked_mul(BLOCKS as u64))
            else {
                break;
            };
            if neighbors {
                let payload = &record["payload"];
                match string(&record, "type") {
                    "event_msg" if string(payload, "type") == "item_completed" => {
                        self.codex_completed(EntryId(base), &record)
                    }
                    "response_item"
                        if string(payload, "type") == "message"
                            && string(payload, "role") == "assistant" =>
                    {
                        self.codex_message(EntryId(base), &record)
                    }
                    _ => {}
                }
                continue;
            }
            match agent {
                TranscriptAgent::Codex => self.codex(EntryId(base), &record),
                TranscriptAgent::Claude => {
                    let uuid = string(&record, "uuid");
                    if uuid.is_empty() || seen.insert(limited(uuid, MAX_ID)) {
                        self.claude(EntryId(base), &record);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
fn project(agent: TranscriptAgent, bytes: &[u8], offset: u64) -> Transcript {
    let mut projection = Projection::new(agent, offset);
    projection.records(agent, bytes, offset, false);
    projection.finish_codex_messages();
    projection.transcript
}

#[cfg(test)]
fn parse(agent: TranscriptAgent, bytes: &[u8], offset: u64) -> Transcript {
    let mut transcript = project(agent, bytes, offset);
    let keep = keep_from(&transcript.entries);
    if keep > 0 {
        transcript.entries.drain(..keep);
        transcript.truncated = true;
    }
    transcript
}

#[cfg(test)]
mod tests;
