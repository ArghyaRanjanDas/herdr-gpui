//! `host pause` and `host resume`: a saved device's pause, answered once it
//! is saved, or with the reason it could not be.
use super::{Watches, named, socket, window_for};
use crate::{
    SheprdWindow,
    control::protocol::{Caller, ErrorCode, Response},
    menu::devices::{PauseOutcome, PauseTicket},
};
use gpui::App;
use std::time::Duration;

/// Longer than the `herdr machine` command may take.
const WAIT: Duration = Duration::from_secs(30);

pub(super) fn run(
    caller: Caller,
    name: &str,
    paused: bool,
    incoming: socket::Incoming,
    watches: &mut Watches,
    cx: &mut App,
) {
    let handle = match window_for(&caller, cx) {
        Ok(handle) => handle,
        Err(response) => return incoming.respond(response),
    };
    let started = handle
        .update(cx, |view, _, cx| start(view, name, paused, cx))
        .unwrap_or_else(|_| Err(Response::error(ErrorCode::NoWindow, "The window closed")));
    let (id, label, ticket) = match started {
        Ok(Started::Waiting { id, label, ticket }) => (id, label, ticket),
        Ok(Started::Already(response)) | Err(response) => return incoming.respond(response),
    };
    watches.add(
        incoming,
        WAIT,
        move |cx| {
            handle
                .read_with(cx, |view, _| {
                    view.pause_outcome(&id, ticket)
                        .map(|outcome| answer(&label, paused, outcome))
                })
                .unwrap_or_else(|_| Some(Response::error(ErrorCode::NoWindow, "The window closed")))
        },
        Response::error(
            ErrorCode::Timeout,
            "The device's pause was not saved in time",
        ),
        cx,
    );
}

enum Started {
    /// Nothing to change.
    Already(Response),
    Waiting {
        id: String,
        label: String,
        ticket: PauseTicket,
    },
}

/// Asks the window to pause or resume the device named by ID or label.
fn start(
    view: &mut SheprdWindow,
    name: &str,
    paused: bool,
    cx: &mut gpui::Context<SheprdWindow>,
) -> Result<Started, Response> {
    let endpoint = named(view, name)?;
    let (id, label) = (endpoint.id.clone(), endpoint.label.clone());
    if !view.device_pausable(&id) {
        return Err(Response::error(
            ErrorCode::Unsupported,
            format!("{label} cannot be paused: only saved SSH and cloud devices can"),
        ));
    }
    // What the latest request asked, not only what the catalog says yet, so
    // a resume right after a pause is never skipped.
    if view.device_paused(&id) == paused {
        let state = if paused {
            "already paused"
        } else {
            "not paused"
        };
        return Ok(Started::Already(Response::done(format!(
            "{label} is {state}"
        ))));
    }
    let ticket = view
        .set_device_paused(&id, paused, cx)
        .ok_or_else(|| Response::error(ErrorCode::Failed, format!("{label} cannot be paused")))?;
    Ok(Started::Waiting { id, label, ticket })
}

pub(super) fn run_tag(
    caller: Caller,
    tag: &str,
    paused: bool,
    incoming: socket::Incoming,
    watches: &mut Watches,
    cx: &mut App,
) {
    let handle = match window_for(&caller, cx) {
        Ok(handle) => handle,
        Err(response) => return incoming.respond(response),
    };
    let started = handle
        .update(cx, |view, _, cx| start_tag(view, tag, paused, cx))
        .unwrap_or_else(|_| Err(Response::error(ErrorCode::NoWindow, "The window closed")));
    let mut watch = match started {
        Ok(TagStarted::Waiting(watch)) => watch,
        Ok(TagStarted::Already(response)) | Err(response) => return incoming.respond(response),
    };
    watches.add(
        incoming,
        WAIT,
        move |cx| {
            handle
                .read_with(cx, |view, _| watch.poll(view))
                .unwrap_or_else(|_| Some(Response::error(ErrorCode::NoWindow, "The window closed")))
        },
        Response::error(
            ErrorCode::Timeout,
            "The tagged devices' pauses were not saved in time",
        ),
        cx,
    );
}

#[derive(Debug, PartialEq)]
pub(super) enum TagStarted {
    /// Nothing to change.
    Already(Response),
    Waiting(TagWatch),
}

/// Latches each device's finished outcome until the whole tag group settles,
/// so a failure is never forgotten if `prune_device_pauses` clears its record
/// while another write is still running.
#[derive(Debug, PartialEq)]
pub(super) struct TagWatch {
    tag: String,
    paused: bool,
    entries: Vec<TagWatchEntry>,
}

#[derive(Debug, PartialEq)]
struct TagWatchEntry {
    id: String,
    label: String,
    ticket: PauseTicket,
    outcome: Option<PauseOutcome>,
}

impl TagWatch {
    fn new(tag: String, paused: bool, waiting: Vec<(String, String, PauseTicket)>) -> Self {
        Self {
            tag,
            paused,
            entries: waiting
                .into_iter()
                .map(|(id, label, ticket)| TagWatchEntry {
                    id,
                    label,
                    ticket,
                    outcome: None,
                })
                .collect(),
        }
    }

    #[cfg(test)]
    pub(super) fn waiting(&self) -> Vec<(&str, PauseTicket)> {
        self.entries
            .iter()
            .map(|entry| (entry.id.as_str(), entry.ticket))
            .collect()
    }

    pub(super) fn poll(&mut self, view: &SheprdWindow) -> Option<Response> {
        for entry in &mut self.entries {
            if entry.outcome.is_none() {
                entry.outcome = view.pause_outcome(&entry.id, entry.ticket);
            }
        }
        if self.entries.iter().any(|entry| entry.outcome.is_none()) {
            return None;
        }
        let mut saved = Vec::new();
        let mut failed = Vec::new();
        for entry in &self.entries {
            match entry.outcome.as_ref() {
                Some(PauseOutcome::Saved) => saved.push(entry.label.as_str()),
                Some(PauseOutcome::Failed(error)) => {
                    failed.push((entry.label.as_str(), error.as_str()));
                }
                None => return None,
            }
        }
        Some(tag_answer(&self.tag, self.paused, &saved, &failed))
    }
}

/// Asks the window to pause or resume every saved device carrying `tag`.
pub(super) fn start_tag(
    view: &mut SheprdWindow,
    tag: &str,
    paused: bool,
    cx: &mut gpui::Context<SheprdWindow>,
) -> Result<TagStarted, Response> {
    let tagged: Vec<String> = view
        .endpoints
        .iter()
        .filter(|endpoint| view.device_tags.has(&endpoint.id, tag))
        .map(|endpoint| endpoint.id.clone())
        .collect();
    if tagged.is_empty() {
        return Err(Response::error(
            ErrorCode::NotFound,
            format!("No host is tagged {tag}; `sheprd host list` lists them"),
        ));
    }
    let pausable: Vec<String> = tagged
        .into_iter()
        .filter(|id| view.device_pausable(id))
        .collect();
    if pausable.is_empty() {
        return Err(Response::error(
            ErrorCode::Unsupported,
            format!("No host tagged {tag} can be paused: only saved SSH and cloud devices can"),
        ));
    }
    let waiting = view.set_devices_paused(&pausable, paused, cx);
    if waiting.is_empty() {
        let message = if paused {
            format!("Every pausable host tagged {tag} is already paused")
        } else {
            format!("No pausable host tagged {tag} is paused")
        };
        return Ok(TagStarted::Already(Response::done(message)));
    }
    Ok(TagStarted::Waiting(TagWatch::new(
        tag.to_owned(),
        paused,
        waiting,
    )))
}

fn tag_answer(tag: &str, paused: bool, saved: &[&str], failed: &[(&str, &str)]) -> Response {
    if failed.is_empty() {
        let verb = if paused { "Paused" } else { "Resumed" };
        let tail = if paused {
            if saved.len() == 1 {
                "it stays listed but disconnects"
            } else {
                "they stay listed but disconnect"
            }
        } else if saved.len() == 1 {
            "it reconnects shortly"
        } else {
            "they reconnect shortly"
        };
        let noun = if saved.len() == 1 { "host" } else { "hosts" };
        return Response::done(format!(
            "{verb} {} {noun} tagged {tag} ({}); {tail}",
            saved.len(),
            saved.join(", ")
        ));
    }
    let errors: Vec<String> = failed
        .iter()
        .map(|(label, error)| format!("{label}: {error}"))
        .collect();
    let message = if saved.is_empty() {
        errors.join("; ")
    } else {
        let verb = if paused { "Paused" } else { "Resumed" };
        format!("{verb} {}; failed: {}", saved.join(", "), errors.join("; "))
    };
    Response::error(ErrorCode::Failed, message)
}

fn answer(label: &str, paused: bool, outcome: PauseOutcome) -> Response {
    match outcome {
        PauseOutcome::Saved if paused => {
            Response::done(format!("Paused {label}; it stays listed but disconnects"))
        }
        PauseOutcome::Saved => Response::done(format!("Resumed {label}; it reconnects shortly")),
        PauseOutcome::Failed(error) => Response::error(ErrorCode::Failed, error),
    }
}
