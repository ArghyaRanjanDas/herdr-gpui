//! Scripted ACP peer for recording real chat sessions with a test build.
use std::{
    collections::HashMap,
    fs::File,
    io::{Read, Write},
    path::Path,
    time::{Duration, Instant},
};

use acp::v1::RequestId;
use anyhow::{Context, Result, ensure};
use crossbeam_channel::{Receiver, RecvTimeoutError, bounded};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::rpc::Inbound;

const MAX_SCRIPT: u64 = 1024 * 1024;
const SESSION: &str = "mockup-session";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Script {
    name: Option<String>,
    tokens_per_second: u16,
    replies: HashMap<String, String>,
}

impl Script {
    fn load(path: &Path) -> Result<Self> {
        let mut bytes = Vec::new();
        File::open(path)?
            .take(MAX_SCRIPT + 1)
            .read_to_end(&mut bytes)?;
        ensure!(bytes.len() as u64 <= MAX_SCRIPT, "script exceeds 1 MiB");
        let script: Self = serde_json::from_slice(&bytes)?;
        ensure!(
            (1..=240).contains(&script.tokens_per_second),
            "tokens_per_second must be 1..=240"
        );
        ensure!(
            !script.replies.is_empty(),
            "replies must contain at least one prompt"
        );
        Ok(script)
    }
}

pub(super) fn launch(path: &Path, headless: bool) -> Result<()> {
    // Fail before entering the terminal UI so a bad recording script is easy to fix.
    let script = Script::load(path).with_context(|| format!("reading {}", path.display()))?;
    let mut options = crate::cli::Options::command(
        std::env::current_exe()?.into_os_string(),
        vec!["mockup-serve".into(), path.canonicalize()?.into_os_string()],
    );
    options.headless = headless;
    options.name = Some(script.name.unwrap_or_else(|| "Mockup".into()));
    crate::app::run(options)
}

pub(super) fn serve(path: &Path) -> Result<()> {
    let script = Script::load(path).with_context(|| format!("reading {}", path.display()))?;
    let (sender, receiver) = bounded(16);
    crate::rpc::spawn_reader(std::io::stdin(), move |message| {
        sender.send(message).is_ok()
    })?;
    play(&script, &receiver, &mut std::io::stdout().lock())
}

struct Turn<'a> {
    id: RequestId,
    remaining: &'a str,
    next: Instant,
}

impl Turn<'_> {
    /// Emit one simulated token. A completed turn also resolves the pending prompt.
    fn tick(&mut self, out: &mut impl Write, delay: Duration) -> Result<bool> {
        let end = self
            .remaining
            .char_indices()
            .nth(4)
            .map_or(self.remaining.len(), |(i, _)| i);
        let (text, rest) = self.remaining.split_at(end);
        send(
            out,
            json!({
                "jsonrpc": "2.0",
                "method": "session/update",
                "params": {
                    "sessionId": SESSION,
                    "update": {
                        "sessionUpdate": "agent_message_chunk",
                        "content": {"type": "text", "text": text}
                    }
                }
            }),
        )?;
        self.remaining = rest;
        if rest.is_empty() {
            finish(out, self.id.clone(), "end_turn")?;
        } else {
            self.next = Instant::now() + delay;
        }
        Ok(rest.is_empty())
    }
}

fn send(out: &mut impl Write, message: Value) -> Result<()> {
    serde_json::to_writer(&mut *out, &message)?;
    out.write_all(b"\n")?;
    Ok(out.flush()?)
}

fn finish(out: &mut impl Write, id: RequestId, reason: &str) -> Result<()> {
    send(
        out,
        json!({"jsonrpc":"2.0", "id":id, "result":{"stopReason":reason}}),
    )
}

fn play(script: &Script, input: &Receiver<Inbound>, out: &mut impl Write) -> Result<()> {
    let delay = Duration::from_secs_f64(1.0 / f64::from(script.tokens_per_second));
    let mut active: Option<Turn<'_>> = None;
    loop {
        let message = if let Some(turn) = &mut active {
            match input.recv_deadline(turn.next) {
                Ok(message) => message,
                Err(RecvTimeoutError::Disconnected) => break,
                Err(RecvTimeoutError::Timeout) => {
                    if turn.tick(out, delay)? {
                        active = None;
                    }
                    continue;
                }
            }
        } else {
            let Ok(message) = input.recv() else { break };
            message
        };
        match message {
            Inbound::Closed(Some(error)) => return Err(error.into()),
            Inbound::Closed(None) => break,
            Inbound::Notification { method, params } => {
                if method == "session/cancel"
                    && params["sessionId"] == SESSION
                    && let Some(turn) = active.take()
                {
                    finish(out, turn.id, "cancelled")?;
                }
            }
            Inbound::Request { id, method, params } => {
                let result = match method.as_str() {
                    "initialize" => {
                        Ok(json!({"protocolVersion":1,"agentCapabilities":{},"authMethods":[]}))
                    }
                    "session/new" => Ok(json!({"sessionId":SESSION})),
                    "session/prompt" if params["sessionId"] != SESSION => {
                        Err((-32602, "Unknown mockup session"))
                    }
                    "session/prompt" if active.is_some() => {
                        Err((-32600, "A mockup turn is already running"))
                    }
                    "session/prompt" => {
                        // Sheprd puts its context before the person's text.
                        let prompt = params["prompt"]
                            .as_array()
                            .and_then(|blocks| blocks.iter().rev().find(|b| b["type"] == "text"))
                            .and_then(|b| b["text"].as_str());
                        if let Some(reply) = prompt.and_then(|key| script.replies.get(key)) {
                            active = Some(Turn {
                                id,
                                remaining: reply,
                                next: Instant::now() + delay,
                            });
                            continue;
                        }
                        Err((-32602, "No scripted reply matches this prompt"))
                    }
                    _ => Err((-32601, "Unknown mockup method")),
                };
                let response = match result {
                    Ok(result) => json!({"jsonrpc":"2.0","id":id,"result":result}),
                    Err((code, message)) => {
                        json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}})
                    }
                };
                send(out, response)?;
            }
            Inbound::Response { .. } => {}
        }
    }
    Ok(())
}
