//! What an agent [`super::start_agent`] started has printed lately, and
//! whether it is working, read so a caller can tell whether it took its
//! prompt or refused its model. The text is the agent's own output, so
//! untrusted: callers match words in it, never act on it.

use super::{Result, Started, Step, error::script};
use crate::teleport::{Envelope, Host};
use serde::Deserialize;
use sheprd_client::shell_quote;
use sheprd_core_client::wire::{Read, StatusState, Terminal};
use std::sync::atomic::AtomicBool;

/// The agent's recent output and whether it is working now.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Output {
    /// The last lines it printed, joined by newlines.
    pub text: String,
    /// It says it is working on something.
    pub working: bool,
}

#[derive(Deserialize)]
struct PaneResult {
    pane: PaneStatus,
}

#[derive(Deserialize)]
struct PaneStatus {
    #[serde(default)]
    agent_status: Option<String>,
}

/// Reads the last `lines` lines the agent `started` printed and whether it
/// is working. Herdr 1 reads its pane with lines unwrapped; herdr-core its
/// terminal's screen and the history above it.
pub fn recent_output(
    host: &Host,
    started: &Started,
    lines: u16,
    cancelled: &AtomicBool,
) -> Result<Output> {
    let lines = lines.to_string();
    match started {
        Started::Herdr1 { pane_id } => {
            // Started directly on this machine, so Windows reads it too.
            let text = host
                .herdr_exec(
                    &[
                        "pane",
                        "read",
                        pane_id,
                        "--source",
                        "recent-unwrapped",
                        "--lines",
                        &lines,
                    ],
                    Host::QUERY_IDLE,
                    cancelled,
                )
                .map_err(script(Step::Read))?;
            let status = host
                .herdr_exec(&["pane", "get", pane_id], Host::QUERY_IDLE, cancelled)
                .map_err(script(Step::Read))?;
            let status: Envelope<PaneResult> =
                serde_json::from_slice(status.trim_ascii()).map_err(decode)?;
            Ok(Output {
                text: String::from_utf8_lossy(&text).into_owned(),
                working: status.result.pane.agent_status.as_deref() == Some("working"),
            })
        }
        Started::Herdr2 { terminal } => {
            let terminal = shell_quote(terminal);
            let text = host
                .capture(
                    &format!("core_cli read --json --lines {lines} -- {terminal}\n"),
                    cancelled,
                )
                .map_err(script(Step::Read))?;
            let text: Read = serde_json::from_slice(text.trim_ascii()).map_err(decode)?;
            let record = host
                .capture(&format!("core_cli get --json -- {terminal}\n"), cancelled)
                .map_err(script(Step::Read))?;
            let record: Terminal = serde_json::from_slice(record.trim_ascii()).map_err(decode)?;
            Ok(Output {
                text: text.text,
                working: record
                    .status
                    .is_some_and(|status| status.state == StatusState::Working),
            })
        }
    }
}

fn decode(source: serde_json::Error) -> super::Error {
    super::Error::Decode {
        step: Step::Read,
        source,
    }
}
