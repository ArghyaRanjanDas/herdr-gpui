//! What a dispatched agent does with its prompt, watched once the launch is
//! done and its lease let go. Two things go wrong silently:
//!
//! - It refuses its model at its first answer, as Copilot refuses a model
//!   it does not offer the agent asking, and waits at its prompt while the
//!   run looks like any other.
//! - It never takes its prompt: a new pane can report the agent ready
//!   while the agent still drops what is typed, so it sits empty.
//!
//! So the agent's recent output, from its Herdr 1 pane or herdr-core
//! terminal, is read every [`POLL`] for [`WATCH`]. A refusal is told the way
//! a failed action is and kept as the run's message. A prompt not taken is
//! sent once more, only when the agent never said it was working and never
//! showed the prompt's opening; if it still does not take it, that is told.
//!
//! The output is the agent's, so untrusted: it is matched on a few words,
//! never parsed, and a refusal is shown cleaned and cut short. Lines the
//! prompt itself holds, as an agent echoes it, are not the agent's answer.

use super::{Error, Host, Pane, RunState, Site, host_of, lock, owned};
use chrono::Utc;
use sheprd_remote::work::{self, Started};
use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

/// How long the first answer is watched for, after each sending; tests
/// wait a moment only.
const WATCH: Duration = Duration::from_millis(if cfg!(test) { 600 } else { 20_000 });
/// How often the agent's output is read meanwhile.
const POLL: Duration = Duration::from_millis(if cfg!(test) { 200 } else { 2_000 });
/// How long a resend or a kept refusal waits for another action's lease:
/// longer than an agent may take to start under it.
const LEASE_WAIT: Duration = Duration::from_millis(if cfg!(test) { 2_000 } else { 180_000 });
/// The recent lines read each time: the answer to a fresh prompt is near
/// the end, under the prompt the agent may echo.
const LINES: u16 = 120;
/// The most characters of the refusal shown.
const MAX_DETAIL: usize = 300;
/// The prompt's opening looked for, in characters: short enough to fit on
/// one line of a narrow pane.
const OPENING: usize = 32;

/// What the agent did within one watch.
#[derive(Debug, PartialEq, Eq)]
enum Seen {
    /// It refused its model, in this line.
    Refused(String),
    /// It worked or showed the prompt.
    Took,
    /// Neither.
    Nothing,
    /// Its output could not be read, as for a pane closed meanwhile: not
    /// known, so nothing is sent again or told.
    Unknown,
}

/// Watches run `id`'s agent answer `prompt`; the failure to tell, if any.
pub(crate) fn watch(site: &Site, id: &str, prompt: &str, cancelled: &AtomicBool) -> Option<Error> {
    let (_, run, session) = owned(site, id).ok()?;
    let session = session?;
    let started = started_of(&session.pane)?;
    let host = host_of(site, &session).ok()?;
    let mut seen = first_answer(&host, &started, prompt, cancelled);
    if seen == Seen::Nothing && !cancelled.load(Ordering::Relaxed) {
        // Typed into an agent that was not listening yet: send it once
        // more, under the lease, and only to the run's own agent while it
        // runs and still shows nothing of it, so a run stopped, moved, or
        // given its task by hand while the lease was busy gets nothing.
        let resent = lease(site, cancelled).and_then(|lease| {
            let Some(_lease) = lease else {
                return Ok(None);
            };
            if !still_running(site, id, &started) {
                return Ok(None);
            }
            match look(&host, &started, prompt, cancelled) {
                Seen::Nothing => {}
                seen => return Ok(Some(seen)),
            }
            work::prompt(&host, &started, prompt, cancelled)?;
            Ok(Some(Seen::Nothing))
        });
        seen = match resent {
            Ok(Some(Seen::Nothing)) => first_answer(&host, &started, prompt, cancelled),
            Ok(Some(seen)) => seen,
            Ok(None) => return None,
            // Not sent again, so the person is told the agent still waits.
            Err(error) => {
                tracing::warn!(category = "orchestrator", %error, "Could not send an untaken prompt again");
                Seen::Nothing
            }
        };
    }
    match seen {
        Seen::Refused(detail) => {
            record(site, id, &started, &detail).then_some(Error::ModelRefused {
                agent: run.agent,
                model: run.model,
                detail,
            })
        }
        // A run stopped meanwhile is the person's to tell about.
        Seen::Nothing
            if !cancelled.load(Ordering::Relaxed) && still_running(site, id, &started) =>
        {
            Some(Error::PromptNotTaken { agent: run.agent })
        }
        Seen::Took | Seen::Unknown | Seen::Nothing => None,
    }
}

/// Where a session's agent runs, once its launch recorded it.
fn started_of(pane: &Pane) -> Option<Started> {
    match pane {
        Pane::Herdr1 { pane_id, .. } => Some(Started::Herdr1 {
            pane_id: pane_id.clone(),
        }),
        Pane::Herdr2 { terminal } => Some(Started::Herdr2 {
            terminal: terminal.clone(),
        }),
        Pane::Pending => None,
    }
}

/// Whether run `id` still runs, with its agent where it was started.
fn still_running(site: &Site, id: &str, started: &Started) -> bool {
    owned(site, id).is_ok_and(|(_, run, session)| {
        run.state == RunState::Running
            && session
                .as_ref()
                .and_then(|session| started_of(&session.pane))
                .as_ref()
                == Some(started)
    })
}

/// Reads the agent's output until a refusal or the deadline. A read that
/// fails, as for a pane closed meanwhile, ends the watch at once as unknown.
fn first_answer(host: &Host, started: &Started, prompt: &str, cancelled: &AtomicBool) -> Seen {
    let deadline = Instant::now() + WATCH;
    let mut took = false;
    loop {
        if cancelled.load(Ordering::Relaxed) {
            return Seen::Nothing;
        }
        match look(host, started, prompt, cancelled) {
            seen @ (Seen::Refused(_) | Seen::Unknown) => return seen,
            Seen::Took => took = true,
            Seen::Nothing => {}
        }
        if Instant::now() + POLL > deadline {
            return if took { Seen::Took } else { Seen::Nothing };
        }
        std::thread::sleep(POLL);
    }
}

/// What the agent's output shows now.
fn look(host: &Host, started: &Started, prompt: &str, cancelled: &AtomicBool) -> Seen {
    let Ok(output) = work::recent_output(host, started, LINES, cancelled) else {
        return Seen::Unknown;
    };
    // An agent at work has taken its prompt; what it prints meanwhile, such
    // as a tool's error, is not a refusal of its model.
    if output.working {
        Seen::Took
    } else if let Some(detail) = refusal(&output.text, prompt) {
        Seen::Refused(detail)
    } else if shows(&output.text, prompt) {
        Seen::Took
    } else {
        Seen::Nothing
    }
}

/// The actions' lease, waited for while another action holds it, such as a
/// dispatch starting its agent, at most [`LEASE_WAIT`]; `None` when
/// cancelled meanwhile.
fn lease(site: &Site, cancelled: &AtomicBool) -> Result<Option<std::fs::File>, Error> {
    let deadline = Instant::now() + LEASE_WAIT;
    loop {
        if cancelled.load(Ordering::Relaxed) {
            return Ok(None);
        }
        match lock::take(site) {
            Err(Error::Busy) if Instant::now() < deadline => std::thread::sleep(POLL),
            taken => return taken.map(Some),
        }
    }
}

/// Keeps the refusal as the run's message, under the actions' lease;
/// whether to tell it. A run stopped, restarted, or moved meanwhile keeps
/// its own message and is not told another agent's refusal.
fn record(site: &Site, id: &str, started: &Started, detail: &str) -> bool {
    let recorded = lease(site, &AtomicBool::new(false)).and_then(|lease| {
        let _lease = lease.ok_or(Error::Cancelled)?;
        if !still_running(site, id, started) {
            return Ok(false);
        }
        let (mut store, mut run, session) = owned(site, id)?;
        run.message = Some(detail.to_owned());
        run.updated_at = Utc::now();
        store.update_run(&run, session.as_ref())?;
        Ok(true)
    });
    recorded.unwrap_or_else(|error| {
        tracing::warn!(category = "orchestrator", %error, "Could not keep a refused model on its run");
        // Still told: the agent refused, even if its run could not keep it.
        true
    })
}

/// A line of output without what a TUI draws before it: borders, prompt
/// marks, and bullets.
fn bare(line: &str) -> &str {
    line.trim_start_matches(|c: char| !c.is_alphanumeric())
        .trim_end()
}

/// Whether `output` shows the opening of `prompt`, as an agent that took
/// it echoes it.
fn shows(output: &str, prompt: &str) -> bool {
    let Some(first) = prompt.lines().map(bare).find(|line| !line.is_empty()) else {
        return true;
    };
    let opening: String = first.chars().take(OPENING).collect();
    output
        .lines()
        .any(|line| bare(line).contains(opening.as_str()))
}

/// The first line of `output` in which the agent refuses its model, cleaned
/// for showing, unless the line is the prompt's own.
fn refusal(output: &str, prompt: &str) -> Option<String> {
    output
        .lines()
        .map(bare)
        .find(|line| !line.is_empty() && !prompt.contains(line) && refuses_model(line))
        .map(|line| sheprd_client::text::safe_text(line, MAX_DETAIL))
}

/// Whether `line` reads as a provider refusing the model: an API error that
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
    // A provider's answer, not a tool's: "Error: file not found in
    // model.rs" from a command the agent ran is not a refusal.
    let failed = [
        "api error",
        "status 4",
        "(400)",
        "(403)",
        "(404)",
        "400:",
        "403:",
        "404:",
        "invalid_request_error",
        "not_found_error",
    ]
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
