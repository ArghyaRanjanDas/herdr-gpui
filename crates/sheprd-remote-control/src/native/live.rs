//! One live socket's views: what the phone subscribed to, each followed by
//! its own task that sends the view's state now and after every burst of
//! changes. Nothing here touches the socket; it reads parsed messages and
//! writes typed ones, so it is tested without a WebSocket.

use super::{
    drive::Seat,
    home,
    model::{self, ChatSnapshot},
    wire::{ByeReason, ClientMessage, MAX_SCROLL_LINES, ServerMessage, Step, TermSize, View},
};
use crate::{
    control::DeviceId,
    hub::{Chat, Event},
    web::attention::Watching,
    web::{Shared, now_ms},
};
use secrecy::{ExposeSecret as _, SecretString};
use sheprd_chat_protocol::{Change, Cursor, EntryKind, Transcript};
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
    time::Duration,
};
use tokio::{
    sync::{broadcast::error::RecvError, mpsc, watch},
    task::{AbortHandle, JoinSet},
};

/// Views one socket follows at once.
pub(crate) const MAX_VIEWS: usize = 8;
/// How long list changes gather before one `home` goes out.
const HOME_COALESCE: Duration = Duration::from_millis(400);
/// How long a chat's changes gather before one `chat_changes` goes out.
const CHAT_COALESCE: Duration = Duration::from_millis(120);
/// Scrolls one terminal view holds before it reads them; more are dropped.
const SCROLL_QUEUE: usize = 8;
/// What the phone hears when its background chat gives way to a view a
/// screen shows.
const GAVE_WAY: &str = "this chat gave way to a view on screen";
/// What the phone hears when it scrolls a terminal no attach holds.
const CANNOT_SCROLL: &str = "this terminal cannot scroll from the phone";
/// Failed screen reads in a row before the view reloads.
const SCREEN_FAILURES: u32 = 3;
/// How often the session is checked, so one that expires ends within this
/// long. A revocation ends it at once.
const ACCESS_CHECK: Duration = Duration::from_secs(30);

type Outbound = mpsc::Sender<ServerMessage>;

mod term_size;
#[cfg(test)]
mod tests;

/// The views a socket follows, and their tasks. Dropping it stops them.
#[derive(Default)]
pub(crate) struct Views {
    tasks: JoinSet<()>,
    running: HashMap<View, AbortHandle>,
    /// What each running terminal view takes besides its subscription,
    /// by pane.
    terms: HashMap<String, TermControl>,
    /// Running chats no screen shows, which give way first.
    background: HashSet<View>,
}

/// The size a terminal view follows at, and the scrolls it forwards.
struct TermControl {
    size: watch::Sender<Option<TermSize>>,
    scrolls: mpsc::Sender<i32>,
}

impl Views {
    /// Whether `view` may start, and the background chat stopped to make
    /// room for it; `None` when it may not. It replaces itself, a new one
    /// fits under [`MAX_VIEWS`] once finished views are forgotten, and when
    /// none fits, one a screen shows takes a background chat's place.
    pub(crate) fn admit(&mut self, view: &View, background: bool) -> Option<Option<View>> {
        while self.tasks.try_join_next().is_some() {}
        self.running.retain(|_, task| !task.is_finished());
        self.background
            .retain(|view| self.running.contains_key(view));
        if self.running.contains_key(view) || self.running.len() < MAX_VIEWS {
            return Some(None);
        }
        if background {
            return None;
        }
        let gives_way = self.background.iter().next()?.clone();
        self.stop(&gives_way);
        Some(Some(gives_way))
    }

    /// Starts `view`, in place of itself; `background` for a chat no
    /// screen shows.
    fn start(
        &mut self,
        view: View,
        background: bool,
        task: impl Future<Output = ()> + Send + 'static,
    ) {
        self.stop(&view);
        let handle = self.tasks.spawn(task);
        if background {
            self.background.insert(view.clone());
        }
        self.running.insert(view, handle);
    }

    fn stop(&mut self, view: &View) {
        if let View::Term { pane } = view {
            self.terms.remove(pane);
        }
        self.background.remove(view);
        if let Some(task) = self.running.remove(view) {
            task.abort();
        }
    }

    /// The controls of a running terminal view of `pane`.
    fn term(&self, pane: &str) -> Option<&TermControl> {
        let running = self
            .running
            .get(&View::Term {
                pane: pane.to_owned(),
            })
            .is_some_and(|task| !task.is_finished());
        self.terms
            .get(pane)
            .filter(|term| running && !term.size.is_closed())
    }

    /// Hands a running terminal view of `pane` its new size, which also
    /// sends its screen again. False when none runs to take it.
    fn resize(&mut self, pane: &str, size: Option<TermSize>) -> bool {
        self.term(pane)
            .map(|term| term.size.send_replace(size))
            .is_some()
    }

    /// Hands a running terminal view of `pane` a scroll. False when none
    /// runs to take it; a full queue drops the scroll.
    fn scroll(&self, pane: &str, lines: i32) -> bool {
        self.term(pane).is_some_and(|term| {
            !matches!(
                term.scrolls.try_send(lines),
                Err(mpsc::error::TrySendError::Closed(_))
            )
        })
    }
}

/// Follows what `inbound` asks for until it closes, or until `token` stops
/// signing `device` in, which ends with a `bye`.
pub(crate) async fn run(
    state: Shared,
    token: SecretString,
    device: DeviceId,
    mut inbound: mpsc::Receiver<ClientMessage>,
    outbound: Outbound,
) {
    let mut views = Views::default();
    let seat = Seat::new(&state.drivers);
    let lost = access_lost(&state, token.expose_secret(), &device);
    tokio::pin!(lost);
    loop {
        tokio::select! {
            message = inbound.recv() => match message {
                Some(message) => {
                    state.drivers.touch(seat.id, now_ms());
                    let message = match message {
                        ClientMessage::AgentControl { allowed } => {
                            tracing::info!(allowed, "a phone set whether agents may drive it");
                            seat.allow(allowed, &device, &outbound);
                            continue;
                        }
                        ClientMessage::Driven { id, outcome } => {
                            state.drivers.answer(seat.id, id, outcome);
                            continue;
                        }
                        message => message,
                    };
                    if let Some((error, view)) = handle(&state, &device, &mut views, message, &outbound) {
                        // The phone shows it on the view; this says why a
                        // view never came when only the computer is at hand.
                        tracing::info!(?view, error, "a phone's request was refused");
                        let message = ServerMessage::Error { message: error.to_owned(), view };
                        if outbound.send(message).await.is_err() {
                            return;
                        }
                    }
                }
                None => return,
            },
            reason = &mut lost => {
                drop(views);
                let _ = outbound.send(ServerMessage::Bye { reason }).await;
                return;
            }
        }
    }
}

/// What the phone is told when a request cannot be done, and the view it
/// is about.
type Refusal = (&'static str, Option<View>);

/// Starts or stops a view; what the phone is told when it cannot.
fn handle(
    state: &Shared,
    device: &DeviceId,
    views: &mut Views,
    message: ClientMessage,
    outbound: &Outbound,
) -> Option<Refusal> {
    let (view, since, size, background) = match message {
        ClientMessage::Unsubscribe { view } => {
            tracing::debug!(?view, "a phone stopped following a view");
            views.stop(&view);
            return None;
        }
        ClientMessage::Subscribe {
            view,
            since,
            size,
            background,
        } => {
            // Only a chat is followed in the background.
            let background = background && matches!(view, View::Chat { .. });
            (view, since, size, background)
        }
        // `run` takes them before they get here.
        ClientMessage::AgentControl { .. } | ClientMessage::Driven { .. } => return None,
        ClientMessage::TermScroll { pane, lines } => {
            let refused = |message| Some((message, Some(View::Term { pane: pane.clone() })));
            if lines == 0 {
                return refused("scroll out of range");
            }
            let lines = lines.clamp(-MAX_SCROLL_LINES, MAX_SCROLL_LINES);
            return if views.scroll(&pane, lines) {
                None
            } else {
                refused(CANNOT_SCROLL)
            };
        }
    };
    let Some(gave_way) = views.admit(&view, background) else {
        return Some(("too many views on one connection", Some(view)));
    };
    if let Some(gave_way) = gave_way {
        // The phone stops counting on it. Should the queue be full, the
        // phone follows the chat again when a screen opens it.
        let _ = outbound.try_send(ServerMessage::Error {
            message: GAVE_WAY.into(),
            view: Some(gave_way),
        });
    }
    tracing::debug!(?view, ?size, "a phone follows a view");
    let layout = state.hub.layout();
    let out = outbound.clone();
    let state = state.clone();
    match view.clone() {
        View::Home => {
            state.hub.wake_for_phone();
            views.start(view, false, follow_home(state, device.clone(), out))
        }
        View::Chat { pane } => {
            let link = layout.chat(&pane).and_then(|_| state.hub.chat(&pane));
            if link.is_none() && !state.hub.observable(&pane) {
                return Some(("no such chat", Some(view)));
            }
            // Only a chat on screen is opened, which marks its answers seen.
            let watching = (!background).then(|| Watching::new(&state, &pane));
            views.start(view.clone(), background, async move {
                let _watching = watching;
                // A terminal agent's conversation is observed only once a
                // phone asks for it, and only while its agent runs.
                let link = match link {
                    Some(link) => link,
                    None => match state.hub.observe(&pane).await {
                        Ok(link) => link,
                        Err(error) => {
                            tracing::info!(%error, "a terminal agent's chat cannot be shown");
                            // What the person can do about it, when it is
                            // theirs to fix; never a path or a process.
                            let message = match error {
                                crate::hub::Error::Observed(error) => error.to_string(),
                                _ => "this agent's conversation cannot be shown".to_owned(),
                            };
                            let message = ServerMessage::Error {
                                message,
                                view: Some(view),
                            };
                            let _ = out.send(message).await;
                            return;
                        }
                    },
                };
                follow_chat(state, link, since, out).await;
            });
        }
        View::Term { pane } => {
            if layout.terminal(&pane).is_none() {
                return Some(("no such terminal", Some(view)));
            }
            // A size out of range follows at the layout's size instead.
            let (size, refused) = match size {
                Some(size) if !size.is_valid() => (None, Some("terminal size out of range")),
                size => (size, None),
            };
            if !views.resize(&pane, size) {
                let (size, follow) = watch::channel(size);
                let (scrolls, scrolled) = mpsc::channel(SCROLL_QUEUE);
                let watching = Watching::new(&state, &pane);
                let term = follow_term(state, device.clone(), pane.clone(), follow, scrolled, out);
                views.start(view.clone(), false, async move {
                    let _watching = watching;
                    term.await;
                });
                views.terms.insert(pane, TermControl { size, scrolls });
            }
            return refused.map(|message| (message, Some(view)));
        }
    }
    None
}

/// Returns once `token` no longer signs `device` in: revoked when the
/// device is gone, expired otherwise.
async fn access_lost(state: &Shared, token: &str, device: &DeviceId) -> ByeReason {
    let mut revocations = state.auth().watch_revocations();
    let mut check = tokio::time::interval(ACCESS_CHECK);
    loop {
        tokio::select! {
            _ = check.tick() => {}
            changed = revocations.changed() => if changed.is_err() {
                return ByeReason::Revoked;
            },
        }
        let mut auth = state.auth();
        if auth.authenticate(token, now_ms()).is_none() {
            return if auth.devices().get(device).is_some() {
                ByeReason::Expired
            } else {
                ByeReason::Revoked
            };
        }
    }
}

/// Sends home now and after every burst of changes in any chat, the
/// layout, or the pull requests; never twice the same, and never for
/// streamed text alone.
async fn follow_home(state: Shared, device: DeviceId, out: Outbound) {
    let mut all = state.hub.subscribe_all();
    let mut layout = state.hub.watch_layout();
    let mut pull_requests = state.pull_requests.subscribe();
    let mut browser_tabs = state.browser_tabs.subscribe();
    let mut load = state.load.clone();
    let mut tags = state.tags.subscribe();
    let mut shortcuts = state.shortcuts.subscribe();
    let mut labels = state.labels.subscribe();
    let mut favorites = state.favorites.subscribe();
    let mut opened = state.opened.changed();
    let mut lending = state.lending.watch();
    let mut previews = state.previews.watch();
    let mut sent = None;
    loop {
        state.lending.checkouts.want();
        let current = home(&state, &device);
        if sent.as_ref() != Some(&current) {
            let message = ServerMessage::Home {
                home: current.clone(),
            };
            if out.send(message).await.is_err() {
                return;
            }
            sent = Some(current);
        }
        loop {
            tokio::select! {
                event = all.recv() => match event {
                    Ok((_, Event::Change { change, .. })) if matches!(*change, Change::Append { .. }) => continue,
                    Ok(_) | Err(RecvError::Lagged(_)) => break,
                    Err(RecvError::Closed) => return,
                },
                changed = layout.changed() => if changed.is_err() { return } else { break },
                changed = pull_requests.changed() => if changed.is_err() { return } else { break },
                changed = browser_tabs.changed() => if changed.is_err() { return } else { break },
                changed = tags.changed() => if changed.is_err() { return } else { break },
                changed = shortcuts.changed() => if changed.is_err() { return } else { break },
                changed = labels.changed() => if changed.is_err() { return } else { break },
                changed = favorites.changed() => if changed.is_err() { return } else { break },
                changed = opened.changed() => if changed.is_err() { return } else { break },
                changed = previews.changed() => if changed.is_err() { return } else { break },
                changed = lending.changed() => if changed { break } else { return },
                // A stopped sampler leaves the last figures standing.
                changed = load.changed(), if load.has_changed().is_ok() => if changed.is_ok() { break },
                () = out.closed() => return,
            }
        }
        tokio::time::sleep(HOME_COALESCE).await;
        while all.try_recv().is_ok() {}
    }
}

/// What gathered of a chat's stream since the last send.
#[derive(Default)]
struct Batch {
    reset: Option<(Arc<Transcript>, Cursor)>,
    steps: Vec<Step>,
    connection: bool,
}

impl Batch {
    /// Takes `event` unless the phone has it already: changes up to `held`
    /// came with the snapshot or a send before.
    fn take(&mut self, event: Event, held: &mut Option<Cursor>) {
        match event {
            Event::Reset { transcript, cursor } => {
                self.steps.clear();
                self.reset = Some((transcript, cursor));
                *held = Some(cursor);
            }
            Event::Change { change, cursor } => {
                let had =
                    held.is_some_and(|held| held.epoch == cursor.epoch && cursor.seq <= held.seq);
                if !had {
                    self.steps.push(Step {
                        cursor,
                        change: (*change).clone(),
                    });
                    *held = Some(cursor);
                }
            }
            Event::Connection => self.connection = true,
            // Only the lists show it, through home.
            Event::Summary => {}
        }
    }

    /// The messages to send, in order: a new snapshot, the changes after
    /// it, then the connection's state.
    fn messages(self, pane: &str, connected: bool) -> Vec<ServerMessage> {
        let mut messages = Vec::new();
        if let Some((transcript, cursor)) = self.reset {
            messages.push(ServerMessage::ChatSnapshot(Box::new(ChatSnapshot {
                pane: pane.to_owned(),
                cursor: Some(cursor),
                connected,
                transcript: Transcript::clone(&transcript),
            })));
        }
        messages.extend(split_at_pictures(self.steps).into_iter().map(|changes| {
            ServerMessage::ChatChanges {
                pane: pane.to_owned(),
                changes,
            }
        }));
        if self.connection {
            messages.push(ServerMessage::ChatConnection {
                pane: pane.to_owned(),
                connected,
            });
        }
        messages
    }
}

/// Gathered changes as the `chat_changes` to send, a new one starting at
/// each picture. A picture is base64 of up to a few megabytes, so on a
/// slow link the changes before it, such as the prompt it came with, show
/// at once rather than after it arrives.
pub(super) fn split_at_pictures(steps: Vec<Step>) -> Vec<Vec<Step>> {
    let mut batches: Vec<Vec<Step>> = Vec::new();
    for step in steps {
        let picture = matches!(
            &step.change,
            Change::Push { entry } if matches!(entry.kind, EntryKind::Image { .. })
        );
        match batches.last_mut() {
            Some(batch) if !picture => batch.push(step),
            _ => batches.push(vec![step]),
        }
    }
    batches
}

/// The first answer to a chat subscription: nothing new when the phone's
/// cursor is the chat's, else the whole transcript.
pub(crate) fn opening(
    pane: &str,
    since: Option<Cursor>,
    base: (Transcript, Option<Cursor>),
    connected: bool,
) -> ServerMessage {
    let (transcript, cursor) = base;
    match cursor {
        Some(cursor) if since == Some(cursor) => ServerMessage::ChatResumed {
            pane: pane.to_owned(),
            cursor,
            connected,
        },
        _ => ServerMessage::ChatSnapshot(Box::new(ChatSnapshot {
            pane: pane.to_owned(),
            cursor,
            connected,
            transcript,
        })),
    }
}

async fn send_all(out: &Outbound, messages: Vec<ServerMessage>) -> bool {
    for message in messages {
        if out.send(message).await.is_err() {
            return false;
        }
    }
    true
}

/// Sends the chat's opening, then its changes in bursts of
/// [`CHAT_COALESCE`], until the phone or the chat goes away. A phone that
/// fell behind the chat's queue is told to reload.
async fn follow_chat(state: Shared, link: Arc<Chat>, since: Option<Cursor>, out: Outbound) {
    let pane = link.pane.clone();
    let reload = ServerMessage::Reload {
        view: View::Chat { pane: pane.clone() },
    };
    // Subscribing first, then reading the base, misses nothing: changes
    // queued meanwhile are skipped by their cursor.
    let (_, mut events) = link.subscribe();
    let base = link.base();
    let mut held = base.1;
    if out
        .send(opening(&pane, since, base, link.summary().connected))
        .await
        .is_err()
    {
        return;
    }
    let mut layout = state.hub.watch_layout();
    loop {
        let mut batch = Batch::default();
        tokio::select! {
            event = events.recv() => match event {
                Ok(event) => batch.take(event, &mut held),
                Err(_) => {
                    let _ = out.send(reload).await;
                    return;
                }
            },
            changed = layout.changed() => {
                if changed.is_err() {
                    return;
                }
                let shown = state.hub.layout().chat(&pane).is_some()
                    || (state.hub.observable(&pane) && !link.is_closed());
                if !shown {
                    let _ = out.send(reload).await;
                    return;
                }
                continue;
            }
            () = out.closed() => return,
        }
        let gather = tokio::time::sleep(CHAT_COALESCE);
        tokio::pin!(gather);
        loop {
            tokio::select! {
                () = &mut gather => break,
                event = events.recv() => match event {
                    Ok(event) => batch.take(event, &mut held),
                    Err(_) => {
                        let _ = out.send(reload).await;
                        return;
                    }
                },
            }
        }
        if !send_all(&out, batch.messages(&pane, link.summary().connected)).await {
            return;
        }
        // An observed terminal agent's chat ends for good when its agent
        // moves to another session or exits: the phone opens it afresh.
        if link.is_closed() && state.hub.layout().chat(&pane).is_none() {
            let _ = out.send(reload).await;
            return;
        }
    }
}

/// Sends the pane's screen whenever it changes, read on a timer and again
/// at once after typing ([`Typed`](crate::web::Typed)): Herdr's API has no
/// output events. While `size` names one, Herdr holds the terminal at it,
/// and `scrolls` scroll it.
async fn follow_term(
    state: Shared,
    device: DeviceId,
    pane: String,
    mut size: watch::Receiver<Option<TermSize>>,
    mut scrolls: mpsc::Receiver<i32>,
    out: Outbound,
) {
    let mut pace = state.typed.pace_for(&pane, &device);
    let view = View::Term { pane: pane.clone() };
    let reload = ServerMessage::Reload { view: view.clone() };
    let mut last = None;
    let mut failures = 0;
    // Dropped on every exit, which lets Herdr size the terminal back.
    let mut sizing = term_size::Sizing::default();
    // The phone hears once per view that this terminal cannot scroll.
    let mut told = false;
    loop {
        if state.hub.layout().terminal(&pane).is_none() {
            tracing::info!(pane, "a followed terminal left the layout");
            let _ = out.send(reload).await;
            return;
        }
        let wanted = *size.borrow_and_update();
        sizing.apply(&state, &pane, wanted).await;
        match sizing.read(&state, &pane).await {
            Ok(text) => {
                failures = 0;
                if last.as_ref() != Some(&text) {
                    let (columns, rows) = model::screen(&text);
                    let message = ServerMessage::TermScreen {
                        pane: pane.clone(),
                        columns,
                        rows,
                    };
                    if out.send(message).await.is_err() {
                        return;
                    }
                    last = Some(text);
                }
            }
            Err(error) => {
                failures += 1;
                tracing::warn!(pane, %error, failures, "a followed terminal could not be read");
                if failures >= SCREEN_FAILURES {
                    // Said before the reload, so a phone that still has
                    // nothing to draw shows why instead of waiting.
                    let message = ServerMessage::Error {
                        message: format!("This terminal could not be read: {error}"),
                        view: Some(view),
                    };
                    if out.send(message).await.is_ok() {
                        let _ = out.send(reload).await;
                    }
                    return;
                }
            }
        }
        tokio::select! {
            () = pace.wait() => {
                // What this phone types shows at the live screen, as
                // typing into a scrolled terminal does.
                if pace.typed_here() {
                    sizing.live();
                }
            }
            () = out.closed() => return,
            // Subscribed again: the screen goes out again, at the new size.
            changed = size.changed() => {
                if changed.is_err() {
                    return;
                }
                last = None;
            }
            Some(lines) = scrolls.recv() => {
                if sizing.scroll(&state, &pane, lines).await {
                    // Read at once and again shortly, as after typing.
                    state.typed.typed(&pane);
                } else if !told {
                    told = true;
                    let message = ServerMessage::Error {
                        message: CANNOT_SCROLL.to_owned(),
                        view: Some(view.clone()),
                    };
                    if out.send(message).await.is_err() {
                        return;
                    }
                }
            }
        }
    }
}
