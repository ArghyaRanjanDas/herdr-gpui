//! A dispatched agent can start and then refuse its model at its first
//! answer, as Copilot refuses a model it does not offer the agent asking.
//! The agent then waits at its prompt and the run looks like any other. So
//! once a launch is done, and its lease let go, the pane's recent output is
//! read for a short while for such a refusal, which is then told the way a
//! failed action is and kept as the run's message.
//!
//! Only Herdr 1 panes are read. The output is the agent's, so untrusted: a
//! refusal is matched on a few words, never parsed, and shown cleaned and
//! cut short. Lines the prompt itself holds, as an agent echoes it, are not
//! the agent's answer.

use super::{Error, Host, Pane, Site, host_of, lock, owned};
use chrono::Utc;
use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

/// How long the first answer is watched for.
const WATCH: Duration = Duration::from_secs(20);
/// How often the pane is read meanwhile.
const POLL: Duration = Duration::from_secs(2);
/// The recent lines read each time: the answer to a fresh prompt is near
/// the end, under the prompt the agent may echo.
const LINES: &str = "80";
/// The most characters of the refusal shown.
const MAX_DETAIL: usize = 300;

/// Watches run `id`'s pane for its agent refusing its model in answer to
/// `prompt`; the failure to tell when it did.
pub(crate) fn watch(site: &Site, id: &str, prompt: &str, cancelled: &AtomicBool) -> Option<Error> {
    let (_, run, session) = owned(site, id).ok()?;
    let session = session?;
    let Pane::Herdr1 { pane_id, .. } = &session.pane else {
        return None;
    };
    let host = host_of(site, &session).ok()?;
    let detail = first_refusal(&host, pane_id, prompt, cancelled)?;
    record(site, id, &detail);
    Some(Error::ModelRefused {
        agent: run.agent,
        model: run.model,
        detail,
    })
}

/// Reads the pane until the deadline; the refusal it shows, if any. A pane
/// that cannot be read, as one closed meanwhile, ends the watch.
fn first_refusal(host: &Host, pane: &str, prompt: &str, cancelled: &AtomicBool) -> Option<String> {
    let deadline = Instant::now() + WATCH;
    loop {
        if cancelled.load(Ordering::Relaxed) {
            return None;
        }
        let output = host
            .herdr_exec(
                &[
                    "pane",
                    "read",
                    pane,
                    "--source",
                    "recent-unwrapped",
                    "--lines",
                    LINES,
                ],
                Host::QUERY_IDLE,
                cancelled,
            )
            .ok()?;
        if let Some(detail) = refusal(&String::from_utf8_lossy(&output), prompt) {
            return Some(detail);
        }
        if Instant::now() + POLL > deadline {
            return None;
        }
        std::thread::sleep(POLL);
    }
}

/// Keeps the refusal as the run's message, under the actions' lease.
fn record(site: &Site, id: &str, detail: &str) {
    let recorded = lock::take(site).and_then(|_lease| {
        let (mut store, mut run, session) = owned(site, id)?;
        run.message = Some(detail.to_owned());
        run.updated_at = Utc::now();
        store.update_run(&run, session.as_ref())
    });
    if let Err(error) = recorded {
        tracing::warn!(category = "orchestrator", %error, "Could not keep a refused model on its run");
    }
}

/// The first line of `output` in which the agent refuses its model, cleaned
/// for showing, unless the line is the prompt's own.
fn refusal(output: &str, prompt: &str) -> Option<String> {
    output
        .lines()
        .map(|line| {
            line.trim_start_matches(|c: char| !c.is_alphanumeric())
                .trim_end()
        })
        .find(|line| !line.is_empty() && !prompt.contains(line) && refuses_model(line))
        .map(|line| sheprd_client::text::safe_text(line, MAX_DETAIL))
}

/// Whether `line` reads as a provider refusing the model: an error that
/// names the model and says it is unavailable.
fn refuses_model(line: &str) -> bool {
    let line = line.to_ascii_lowercase();
    if [
        "model_not_available",
        "model_not_supported",
        "model_not_found",
    ]
    .iter()
    .any(|code| line.contains(code))
    {
        return true;
    }
    let failed = ["error", "status 4", "(400)", "(403)", "(404)"]
        .iter()
        .any(|word| line.contains(word));
    let refused = [
        "not available",
        "not supported",
        "not found",
        "not_found",
        "does not exist",
        "not allowed",
        "no access",
        "unknown model",
        "invalid model",
        "unsupported model",
    ]
    .iter()
    .any(|words| line.contains(words));
    failed && refused && line.contains("model")
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
