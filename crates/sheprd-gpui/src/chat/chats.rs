//! The chats a window attaches to: one per chat pane of its daemon, each
//! with its connection, retries, and the view state drawn from it.

mod connect;
mod diagnostics;
#[cfg(feature = "diagram")]
mod diagrams;
mod retry;
mod room;

pub(crate) use connect::connect;
pub(crate) use room::Seen;

use super::{
    Error, MAX_FAILURES, Result, Target,
    link::Link,
    list::{self, Splice},
    prepared::Prepared,
    session::Session,
};
use crate::i18n::Localize;
use crate::multiline_input::MultilineInput;
use crate::search_input::SearchInput;
use gpui::{App, Entity, FocusHandle, ListAlignment, ListState, Window, px};
use sheprd_chat_protocol::{ClientMessage, Command, Cursor, EntryId};
use std::{
    collections::{HashMap, HashSet},
    time::{Duration, Instant},
};

/// Messages applied per pane per poll, so a burst cannot stall a frame.
const POLL_BUDGET: usize = 512;
/// How far past the viewport the entry list lays rows out.
const OVERDRAW: f32 = 400.;

/// Starts a connection to `target`'s program; tests connect elsewhere.
pub(crate) type Connect<'a> =
    dyn FnMut(&Target, Option<Cursor>, Vec<ClientMessage>) -> Result<Link> + 'a;

/// The menu open over a chat's header.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Menu {
    /// The agents the chat may still switch to.
    Agent,
    /// The agent's older list of session modes.
    Modes,
    /// The choices of one setting, by id.
    Setting(String),
    /// Every setting the header has no button for.
    Settings,
    /// The person's text shortcuts, from the composer's button.
    Shortcuts,
}

/// What takes the user's typing in a chat.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ChatInput {
    /// The chat's own composer, which sends prompts.
    Composer,
    /// Nothing: the transcript takes no prompts, and an inert focus keeps
    /// keys from reaching the terminal beneath the chat.
    ReadOnly,
    /// An observed live agent's own editor, in its terminal below the
    /// conversation. Its mirrored transcript is read-only as well.
    Terminal,
}

/// The composer's round button.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SendButton {
    /// Nothing to send: shown, but does nothing.
    Off,
    /// Sends the prompt, queued behind a running turn.
    Send,
    /// Cancels the running turn.
    Stop,
}

pub(crate) struct ChatPane {
    /// Whether each prompt shows what was sent to the agent ahead of it.
    pub(crate) as_sent: bool,
    /// Files the next prompt carries, in the order they were added.
    pub(crate) attachments: Vec<std::path::PathBuf>,
    /// What this chat's buttons chose for its code blocks and HTML fences.
    pub(crate) code: super::code_choices::CodeChoices,
    /// Which slash-command completion is selected.
    pub(crate) completion: usize,
    pub(crate) composer: Option<Entity<MultilineInput>>,
    /// When the current connection was started, and the snapshots applied
    /// by then, until it is live: what the log times attaching by.
    dialed: Option<(Instant, u64)>,
    /// Closes the open menu once the person types in the composer, as a
    /// click outside it would.
    pub(super) composer_typed: Option<gpui::Subscription>,
    /// The version of the kept draft this composer restored or last wrote,
    /// the only one it may clear (`super::drafts`).
    pub(crate) draft_seen: super::drafts::Seen,
    /// The message effects met and playing.
    pub(crate) effects: super::effects::Effects,
    /// The last command this window could not send.
    pub(crate) error: Option<String>,
    /// Thoughts shown in full.
    pub(crate) expanded: HashSet<EntryId>,
    failures: u32,
    /// Prompts sent from this window, for Up and Down to recall.
    pub(crate) history: sheprd_chat_protocol::assist::History,
    /// Bumped for each connection, so nothing of an earlier one is applied.
    generation: u64,
    /// How the list follows a streaming reply.
    pub(crate) glide: super::glide::Glide,
    link: Option<(u64, Link)>,
    pub(crate) list: ListState,
    list_keys: Vec<(EntryId, u64)>,
    list_snapshots: u64,
    pub(crate) menu: Option<Menu>,
    /// The search field over a long menu while one is open, with the
    /// subscription that redraws the menu as it changes.
    pub(crate) menu_search: Option<(Entity<SearchInput>, gpui::Subscription)>,
    /// The agent whose remembered mode this chat was last settled for.
    pub(crate) mode_settled: Option<String>,
    /// The web pages live in the chat's messages, oldest first.
    pub(crate) pages: Vec<super::page::ChatPage>,
    /// Trying again cannot help: the program speaks another version.
    permanent: bool,
    pub(crate) prepared: Prepared,
    #[cfg(feature = "integration-test")]
    preview: bool,
    /// Whether the rail shows beside the entries.
    pub(crate) rail: bool,
    /// Which of the rail's sections show.
    pub(crate) rail_folds: super::rail_folds::RailFolds,
    /// A read-only overlay owns the keyboard without installing an input handler.
    pub(crate) read_only_focus: Option<FocusHandle>,
    retry_at: Option<Instant>,
    /// Whether the table of running sub-agents and shells is open.
    pub(crate) running: crate::motion::Toggle,
    pub(crate) selection: super::selection::Selection,
    /// What the composer's round button does; the poll keeps it current as
    /// the composer changes, since typing does not redraw the window.
    pub(crate) send: SendButton,
    pub(crate) session: Session,
    /// Whether the transcript changed while the chat was off screen, so its
    /// list and prepared text catch up once it shows.
    view_stale: bool,
    /// How much of the text shortcuts' popover shows, as it opens and
    /// closes with [`Menu::Shortcuts`].
    pub(crate) shortcuts: crate::motion::Toggle,
    /// Whether the steps running now show in full under the working row.
    pub(crate) steps: crate::motion::Toggle,
    pub(super) tool_pane: super::tool_pane::ToolPane,
    pub(crate) target: Target,
    /// Expose more of an existing agent's original editor and dialogs inline.
    pub(crate) terminal_size: super::terminal::InputSize,
    pub(crate) text_drag: super::reader::Drag,
    pub(crate) text_focus: Option<FocusHandle>,
    pub(crate) text_geometry: super::view::selection::Geometry,
    /// Files being copied to the chat's SSH host to attach there.
    pub(crate) uploading: usize,
    /// The dropped files among them, with how far each has come.
    pub(crate) uploads: Vec<crate::upload_chips::Upload>,
    /// The picture shown large over the chat, while one is.
    pub(crate) viewer: Option<super::view::viewer::Viewer>,
    /// Voice mode over the chat, while it is open (`super::talk`).
    pub(crate) voice: Option<Box<super::talk::Talk>>,
    /// Interactive message state, scoped to this pane and transcript revision.
    pub(crate) widgets: super::widgets::State,
}

impl ChatPane {
    /// Whether files wait here for an unsent prompt, attached or still
    /// being copied: letting the pane go would lose them.
    pub(crate) fn holds_unsent_files(&self) -> bool {
        !self.attachments.is_empty() || self.uploading > 0 || !self.uploads.is_empty()
    }

    /// What the composer's round button does with `text` in the field: as in
    /// the phone app, it stops a running turn while nothing is written or
    /// attached, and sends only once something is.
    pub(crate) fn send_button(&self, text: &str) -> SendButton {
        let drafted = !text.trim().is_empty() || !self.attachments.is_empty() || self.uploading > 0;
        let status = &self.session.transcript().status;
        match (drafted, status) {
            (false, sheprd_chat_protocol::Status::Working) => SendButton::Stop,
            (true, status) if status.accepts_prompts() => SendButton::Send,
            _ => SendButton::Off,
        }
    }

    /// Whether a callback made for `target` at `cursor` still applies: the
    /// same binding and the same transcript epoch, not a replacement session.
    pub(crate) fn is_current(&self, target: &Target, cursor: Option<Cursor>) -> bool {
        self.target == *target
            && self.session.since().map(|cursor| cursor.epoch) == cursor.map(|cursor| cursor.epoch)
    }

    /// The handle that takes the chat's typing, voice mode's while it is
    /// open; its original terminal takes it instead for an observed agent.
    pub(crate) fn input_focus(&self, cx: &App) -> Option<FocusHandle> {
        if let Some(focus) = self.voice.as_ref().and_then(|talk| talk.open_focus()) {
            return Some(focus.clone());
        }
        match self.input() {
            ChatInput::Composer => self
                .composer
                .as_ref()
                .map(|input| input.read(cx).focus.clone()),
            ChatInput::ReadOnly => self.read_only_focus.clone(),
            ChatInput::Terminal => None,
        }
    }

    /// Every handle through which the chat holds the keyboard: its composer,
    /// its inert mirror focus, its selectable text, and a picture shown large.
    pub(crate) fn focus_handles<'a>(
        &'a self,
        cx: &'a App,
    ) -> impl Iterator<Item = FocusHandle> + 'a {
        self.composer
            .iter()
            .map(|input| input.read(cx).focus.clone())
            .chain(self.read_only_focus.iter().cloned())
            .chain(self.text_focus.iter().cloned())
            .chain(self.viewer.iter().map(|viewer| viewer.focus().clone()))
            .chain(self.voice.iter().map(|talk| talk.focus().clone()))
    }

    /// The reader or a keyboard control in one of its rows.
    pub(super) fn reader_focus(&self, window: &Window, cx: &App) -> Option<FocusHandle> {
        let focused = window.focused(cx)?;
        self.text_focus
            .as_ref()?
            .contains(&focused, window)
            .then_some(focused)
    }

    pub(super) fn focused_handle(&self, window: &Window, cx: &App) -> Option<FocusHandle> {
        self.reader_focus(window, cx).or_else(|| {
            self.focus_handles(cx)
                .find(|focus| focus.is_focused(window))
        })
    }

    /// Whether the user is reading, with the keyboard on the chat's text.
    pub(crate) fn reading(&self, window: &Window) -> bool {
        self.text_focus
            .as_ref()
            .is_some_and(|focus| focus.is_focused(window))
    }

    fn new(target: Target) -> Self {
        // `glide` follows the end rather than the list's own tail mode,
        // which jumps there with each chunk.
        let list = ListState::new(0, ListAlignment::Top, px(OVERDRAW));
        let glide = super::glide::Glide::new(&list);
        let mut prepared = Prepared::default();
        prepared.set_remote_links(!target.is_local());
        // Until the window's poll applies `[chat]`, as the default config would.
        prepared.set_long_message(crate::config::chat::ChatConfig::default().long_message());
        Self {
            as_sent: false,
            attachments: Vec::new(),
            code: Default::default(),
            completion: 0,
            composer: None,
            composer_typed: None,
            dialed: None,
            draft_seen: None,
            effects: Default::default(),
            error: None,
            expanded: HashSet::new(),
            failures: 0,
            generation: 0,
            glide,
            history: Default::default(),
            link: None,
            list,
            list_keys: Vec::new(),
            list_snapshots: 0,
            menu: None,
            menu_search: None,
            mode_settled: None,
            pages: Vec::new(),
            permanent: false,
            prepared,
            #[cfg(feature = "integration-test")]
            preview: false,
            rail: true,
            rail_folds: Default::default(),
            read_only_focus: None,
            retry_at: None,
            running: Default::default(),
            selection: Default::default(),
            send: SendButton::Off,
            session: Session::default(),
            view_stale: false,
            shortcuts: Default::default(),
            steps: Default::default(),
            tool_pane: Default::default(),
            target,
            terminal_size: Default::default(),
            text_drag: Default::default(),
            text_focus: None,
            text_geometry: Default::default(),
            uploading: 0,
            uploads: Vec::new(),
            viewer: None,
            voice: None,
            widgets: Default::default(),
        }
    }

    /// Whether the view can stand in for the pane's terminal: it has a
    /// transcript, and its program is reachable or only briefly away.
    pub(crate) fn available(&self) -> bool {
        self.session.synced() && !self.permanent && self.failures < MAX_FAILURES
    }

    /// Whether an observed agent's first transcript is still on its way.
    /// Visual only: input stays with the original pane until `available`.
    pub(crate) fn loading(&self) -> bool {
        // The helper lookup leaves no link yet, but no failed attempt either.
        let connected = self.link.is_some() || (self.generation > 0 && self.retry_at.is_none());
        #[cfg(feature = "integration-test")]
        let connected = connected || self.preview;
        self.target.existing.is_some()
            && !self.session.synced()
            && connected
            && !self.permanent
            && self.failures == 0
    }

    pub(crate) fn attached(&self) -> bool {
        #[cfg(feature = "integration-test")]
        if self.preview {
            return self.session.live();
        }
        self.link.is_some() && self.session.live()
    }

    #[cfg(test)]
    pub(crate) fn has_link(&self) -> bool {
        self.link.is_some()
    }

    pub(crate) fn generation(&self) -> u64 {
        self.generation
    }

    /// Queues `command` for the program. It waits for its acknowledgement
    /// either way, so a command sent while reconnecting goes out with the
    /// next connection.
    pub(crate) fn send(&mut self, command: Command) -> Result<()> {
        let message = self.session.submit(command)?;
        let Some((_, link)) = &self.link else {
            return Ok(());
        };
        match link.send(message) {
            Err(Error::NotAttached) | Ok(()) => Ok(()),
            Err(error) => Err(error),
        }
    }

    fn start(&mut self, now: Instant, connect: &mut Connect<'_>) {
        self.retry_at = None;
        self.generation += 1;
        self.session.begin();
        let resend = self.session.resend();
        let since = self.session.since();
        self.dialed = Some((Instant::now(), self.session.snapshots()));
        tracing::debug!(
            pane = %self.target.pane_id,
            transport = self.target.route.transport_label(),
            attempt = self.generation,
            resumes = since.is_some(),
            shown = self.available(),
            "Chat connecting"
        );
        match connect(&self.target, since, resend) {
            Ok(link) => self.link = Some((self.generation, link)),
            // The lookup has not returned yet: try again next poll. This is
            // not a failure of the observer or its transport.
            Err(Error::Start(super::StartError::ProgramUnknown)) => {}
            Err(error) => self.fail(&error, now),
        }
    }

    fn fail(&mut self, error: &Error, now: Instant) {
        tracing::debug!(
            %error,
            pane = %self.target.pane_id,
            transport = self.target.route.transport_label(),
            welcomed = self.session.welcomed(),
            had_transcript = self.session.synced(),
            before_live_ms = self.dialed.take().map(|(at, _)| super::millis_since(at)),
            "Chat connection ended"
        );
        self.link = None;
        self.session.lost(error);
        self.menu = None;
        if error.permanent()
            || (self.target.existing.is_some()
                && matches!(error, Error::Bye(sheprd_chat_protocol::ByeReason::Exiting)))
        {
            self.permanent = true;
            return;
        }
        // A stream that stopped fitting is fetched again at once, as a
        // snapshot; anything else backs off.
        let delay = if error.desynced() {
            Duration::ZERO
        } else {
            self.failures = self.failures.saturating_add(1);
            retry::delay(&self.target.route, self.failures)
        };
        self.retry_at = Some(now + delay);
    }

    /// Applies what the link read, returning whether anything shown changed.
    /// Off screen (`shown` false) only the transcript follows: the list and
    /// prepared text, the costly part, catch up at once when it shows.
    fn poll(&mut self, now: Instant, shown: bool) -> bool {
        let caught_up = shown && std::mem::take(&mut self.view_stale);
        if caught_up {
            self.sync_view();
            // What arrived meanwhile shows at once, not scrolled through.
            if !self.glide.stopped() {
                self.glide.reset(&self.list);
            }
        }
        let Some((generation, link)) = &self.link else {
            return caught_up;
        };
        if *generation != self.generation {
            self.link = None;
            return caught_up;
        }
        let polled = link.poll(POLL_BUDGET);
        let mut changed = false;
        let mut end = None;
        for message in polled.messages {
            match self.session.receive(message) {
                Ok(shown) => changed |= shown,
                Err(error) => {
                    end = Some(error);
                    break;
                }
            }
        }
        if self.session.live() {
            self.failures = 0;
            if let Some((at, snapshots)) = self.dialed.take() {
                tracing::info!(
                    pane = %self.target.pane_id,
                    transport = self.target.route.transport_label(),
                    attempt = self.generation,
                    connect_ms = super::millis_since(at),
                    snapshot = self.session.snapshots() > snapshots,
                    entries = self.session.transcript().entries.len(),
                    "Chat connection live"
                );
            }
        }
        if let Some(error) = end.or(polled.end) {
            self.fail(&error, now);
            changed = true;
        }
        if changed && !shown {
            self.view_stale = true;
        } else if changed {
            self.sync_view();
        }
        if changed {
            let busy = self.session.transcript().running().total() > 0;
            self.rail_folds.follow(busy, crate::motion::now());
        }
        changed || caught_up
    }

    /// Brings the list and the prepared bodies up to the transcript.
    fn sync_view(&mut self) {
        let keys = self.session.keys();
        let history = self.list_snapshots != self.session.snapshots();
        if history {
            self.list_snapshots = self.session.snapshots();
            self.prepared.clear();
            self.selection.clear();
            self.text_geometry.clear();
            self.text_drag = Default::default();
            self.widgets.clear();
            self.restart_list(&keys);
        } else {
            match list::splices(&self.list_keys, &keys) {
                Some(splices) => {
                    if self.list_keys.last() != keys.last() {
                        self.glide.note_output();
                    }
                    for Splice { range, count } in splices {
                        if range.is_empty() {
                            self.glide.note_added_rows(count);
                        }
                        super::glide::splice_in_place(&self.list, range, count);
                    }
                }
                None => self.restart_list(&keys),
            }
        }
        self.list_keys = keys;
        self.sync_tool_pane(history);
        // Entries the program dropped to keep its transcript bounded do not
        // come back, so neither does what was remembered of them.
        let entries = &self.session.transcript().entries;
        self.expanded
            .retain(|id| entries.binary_search_by_key(id, |entry| entry.id).is_ok());
        self.refresh_text();
        self.widgets.retain(&self.prepared);
        let prepared = &self.prepared;
        self.effects.sync(
            |entry| prepared.body(entry),
            &self.list_keys,
            history,
            crate::motion::now(),
        );
    }

    /// Starts the list over for `keys`: at its end, unless the user left it
    /// above the end and the entry they were reading is still there, as it
    /// is when a reconnect sends the same transcript again.
    fn restart_list(&mut self, keys: &[(EntryId, u64)]) {
        let tail_changed = self.session.take_tail_changed();
        let top = self.list.logical_scroll_top();
        let place = self
            .glide
            .stopped()
            .then(|| self.list_keys.get(top.item_ix))
            .flatten()
            .and_then(|(reading, _)| keys.iter().position(|(id, _)| id == reading));
        self.list.reset(keys.len());
        match place {
            Some(item_ix) => {
                self.list.scroll_to(gpui::ListOffset { item_ix, ..top });
                if tail_changed
                    || self.list_keys.last().map(|key| key.0) != keys.last().map(|key| key.0)
                {
                    self.glide.note_output();
                }
            }
            None => self.glide.reset(&self.list),
        }
    }

    /// How many rows the list has, and the last one's version: what changes
    /// as entries come and grow.
    pub(crate) fn revision(&self) -> (usize, Option<(EntryId, u64)>) {
        (self.list_keys.len(), self.list_keys.last().copied())
    }

    /// Redraws one entry, such as a thought folding open.
    pub(crate) fn remeasure(&self, id: EntryId) {
        if let Some(index) = self.list_keys.iter().position(|(entry, _)| *entry == id) {
            super::glide::splice_in_place(&self.list, index..index + 1, 1);
        }
    }

    /// What takes the user's typing for this chat.
    pub(crate) fn input(&self) -> ChatInput {
        if self.target.existing.is_some() {
            ChatInput::Terminal
        } else if self.session.transcript().read_only {
            ChatInput::ReadOnly
        } else {
            ChatInput::Composer
        }
    }

    /// The fold over the turns a continued conversation brought, if any.
    pub(crate) fn earlier(&self) -> Option<super::earlier::Earlier> {
        super::earlier::earlier(self.session.transcript(), &self.expanded)
    }

    /// Opens the turns a continued conversation brought, or folds them
    /// again, then measures every row up to the header once more.
    pub(crate) fn toggle_earlier(&mut self, fold: super::earlier::Earlier) {
        self.toggle_expanded(fold.divider);
        let rows = fold.start + 1;
        super::glide::splice_in_place(&self.list, 0..rows, rows);
    }

    /// Shows each prompt with what was sent ahead of it, or stops, then
    /// measures every row again.
    pub(crate) fn toggle_as_sent(&mut self) {
        self.as_sent = !self.as_sent;
        let rows = self.list_keys.len();
        super::glide::splice_in_place(&self.list, 0..rows, rows);
    }

    /// Opens a folded card or folds an open one, then redraws it.
    pub(crate) fn toggle_expanded(&mut self, id: EntryId) {
        if !self.expanded.remove(&id) {
            self.expanded.insert(id);
        }
        self.refresh_text();
        self.remeasure(id);
    }

    /// Reprojects the selectable text after the transcript changes, or after
    /// folding a card changes what can be selected without changing it. Only
    /// entries whose visible content changed are reprojected.
    pub(crate) fn refresh_text(&mut self) {
        self.prepared.set_inspected_tool(self.tool_pane.inspected);
        self.prepared.set_expanded(&self.expanded);
        self.prepared
            .set_diagram_sources(self.code.diagram_sources());
        self.prepared
            .update(self.session.transcript(), &self.list_keys);
        self.selection.validate(self.prepared.text());
    }
}

/// A tab strip's deck of agents under "+": how far it is dealt, and where
/// the pointer is. Over "+" or over the cards, it stays dealt.
#[derive(Clone, Copy, Debug)]
pub(crate) struct LauncherDeck {
    pub(crate) group: crate::browser::GroupId,
    pub(crate) over_cards: bool,
    pub(crate) over_plus: bool,
    pub(crate) toggle: crate::motion::Toggle,
    /// The side it deals toward, chosen as it starts to deal.
    pub(crate) toward: Toward,
}

/// The side of "+" a deck deals its agents out to: the right while the
/// window has room there for all of them, else the left, over the tabs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Toward {
    Left,
    #[default]
    Right,
}

/// Every chat pane of the window's daemon, in its snapshot's order.
#[derive(Default)]
pub(crate) struct Chats {
    /// Visual workers running, including those of panes since hidden or gone.
    pub(crate) active_visual_jobs: usize,
    /// The agents installed on each host new chats may start on.
    pub(crate) agents: super::harnesses::Harnesses,
    /// Stream epochs already offered the opt-in policy. Kept across detach
    /// and reconnect so a later manual toggle wins for that session.
    auto_accepted: HashSet<uuid::Uuid>,
    /// New terminal agents `[chat] auto_convert` moves into chats.
    pub(crate) auto_convert: super::auto_convert::Tracker,
    /// The brief of the chat being started by the call in progress; set
    /// only around one start, which hands it to the program it launches.
    pub(crate) brief: Option<super::brief::Brief>,
    /// The terminal agent moving into a chat, one at a time.
    pub(crate) converting: Option<super::convert::Job>,
    /// The herdr-core agent moving into a chat, one at a time with the above.
    pub(crate) converting_core: Option<super::convert::CoreJob>,
    /// Last attachment decision logged for the daemon's focused pane.
    diagnostic: Option<diagnostics::Decision>,
    /// Exact CLI sessions already running in this connected daemon's panes.
    pub(crate) existing: super::existing::Existing,
    /// The agent a chat was last started with, which the strips' one-button
    /// launcher offers first.
    pub(crate) last_started: Option<sheprd_chat_protocol::Agent>,
    /// The strip whose launcher shows its hidden agents under the pointer.
    pub(crate) launcher_open: Option<crate::browser::GroupId>,
    /// The strip whose "+" deals its agents out, and how far it has.
    pub(crate) launcher_deck: Option<LauncherDeck>,
    /// The layout the lists' rows were last measured in.
    measured: crate::config::ChatLayoutMode,
    /// The `[chat]` code defaults that change a row's height, as the lists'
    /// rows were last measured with: wrapping, line numbers, HTML fences.
    measured_code: (bool, bool, crate::config::HtmlRender),
    /// The locale the panes' prepared text was last drawn in.
    measured_locale: Option<sheprd_i18n::Locale>,
    measured_width: (u16, bool),
    /// Chat pages opened so far, which numbers the next one.
    #[cfg(any(target_os = "macos", windows))]
    pub(crate) opened_pages: u64,
    /// Pages of panes no longer attached, for the window to close.
    #[cfg(any(target_os = "macos", windows))]
    closed_pages: Vec<crate::browser::TabId>,
    /// The chat pages the window presented this frame, for the check that
    /// asks for a frame when they moved.
    #[cfg(any(target_os = "macos", windows))]
    pub(crate) presented: std::rc::Rc<std::cell::RefCell<Vec<crate::browser::TabId>>>,
    panes: Vec<ChatPane>,
    /// Chats let go only for room, kept to show again at once.
    resting: room::Resting,
    /// The panes on screen, most recently seen first, which the bound
    /// keeps attached ahead of the others.
    pub(crate) seen: Seen,
    /// The `herdr-acp` new chats run.
    pub(crate) program: super::Program,
    /// Whether that program lets a new chat switch agents.
    pub(crate) program_choice: super::start::AgentChoice,
    /// Exact pane/process/host targets the user turned back to their terminal.
    /// Two panes may legitimately observe the same session endpoint.
    raw: HashSet<Target>,
    /// Files attached to the unsent prompt of a chat the bound let go,
    /// given back when it attaches again.
    parked: HashMap<Target, Vec<std::path::PathBuf>>,
    /// Textures of panes no longer attached, for the window to drop.
    released: Vec<std::sync::Arc<gpui::RenderImage>>,
    /// Chats being continued in the panes Herdr restored.
    pub(super) restore: super::restore::Restore,
    pub(super) age_clock: super::text::AgeClock,
    /// The second a running turn's timer last redrew at.
    pub(crate) ticked: u64,
    /// A new chat whose tab is being made.
    pub(crate) starting: Option<super::start::Starting>,
    /// The visible pane offered a worker next, so busy splits take turns.
    pub(crate) visual_cursor: usize,
}

impl Chats {
    /// A native fixture with the normal reducer, prepared bodies, and list;
    /// no connection, daemon, agent process, or personal settings.
    #[cfg(feature = "integration-test")]
    pub(super) fn preview(
        &mut self,
        target: Target,
        transcript: sheprd_chat_protocol::Transcript,
    ) -> Result<()> {
        let mut pane = ChatPane::new(target);
        pane.preview = true;
        pane.session.begin();
        pane.session
            .receive(sheprd_chat_protocol::ServerMessage::Welcome {
                agent: transcript.agent.clone(),
                pane: Some(pane.target.pane_id.clone()),
                version: sheprd_chat_protocol::VERSION,
            })?;
        pane.session
            .receive(sheprd_chat_protocol::ServerMessage::Snapshot {
                cursor: Cursor::new_epoch(),
                transcript: Box::new(transcript),
            })?;
        pane.sync_view();
        pane.list.set_follow_mode(gpui::FollowMode::Normal);
        pane.list.scroll_to(gpui::ListOffset {
            item_ix: 0,
            offset_in_item: px(0.),
        });
        pane.rail = false;
        self.panes = vec![pane];
        Ok(())
    }

    /// Measures every list's rows again once the layout they are drawn in
    /// changed, since each layout gives a row its own height. Says whether
    /// it did.
    pub(crate) fn relayout(&mut self, layout: crate::config::ChatLayoutMode) -> bool {
        if self.measured == layout {
            return false;
        }
        self.measured = layout;
        for pane in &self.panes {
            pane.list.remeasure();
        }
        true
    }

    /// Measures every list's rows again once a code default that changes
    /// their height changed, and prepares their text again once the rule
    /// for showing a long message as a file did. Says whether it did.
    pub(crate) fn recode(&mut self, chat: &crate::config::chat::ChatConfig) -> bool {
        let mut changed = false;
        let rule = chat.long_message();
        for pane in &mut self.panes {
            if pane.prepared.set_long_message(rule) {
                pane.refresh_text();
                pane.list.remeasure();
                changed = true;
            }
        }
        let code = (chat.wrap_code, chat.code_line_numbers, chat.render_html);
        if self.measured_code == code {
            return changed;
        }
        self.measured_code = code;
        for pane in &self.panes {
            pane.list.remeasure();
        }
        true
    }

    /// Prepares every pane's text again once the shown language changed:
    /// labels such as a question's heading or a cut answer's note are
    /// written into the prepared bodies and their selectable text. Says
    /// whether it did.
    pub(crate) fn relocale(&mut self, locale: Option<sheprd_i18n::Locale>) -> bool {
        if self.measured_locale == locale {
            return false;
        }
        // The first locale seen prepared nothing yet in another language.
        let first = self.measured_locale.is_none();
        self.measured_locale = locale;
        if first {
            return false;
        }
        for pane in &mut self.panes {
            pane.prepared.forget_text();
            pane.refresh_text();
            pane.list.remeasure();
        }
        true
    }

    pub(crate) fn rewidth(&mut self, width: (u16, bool)) -> bool {
        if self.measured_width == width {
            return false;
        }
        self.measured_width = width;
        for pane in &self.panes {
            pane.list.remeasure();
        }
        true
    }

    /// Moves each list a frame's step toward its end while it follows a
    /// reply, or with `smooth` off all the way there, and says whether to
    /// draw another frame.
    pub(crate) fn glide(&mut self, now: Instant, smooth: bool) -> bool {
        let mut more = false;
        for pane in &mut self.panes {
            if pane.selection.is_selecting() {
                more |= pane.tick_text_drag(now);
            } else if pane.selection.is_empty() {
                more |= pane.glide.tick(&pane.list, now, smooth);
            }
        }
        more
    }

    /// Attaches to `targets` and detaches from every other pane, then
    /// starts the connections that are due.
    #[cfg(test)]
    pub(crate) fn reconcile(
        &mut self,
        targets: Vec<Target>,
        now: Instant,
        connect: &mut Connect<'_>,
    ) -> bool {
        let known = targets.clone();
        self.reconcile_within(targets, &known, now, connect)
    }

    /// [`Self::reconcile`] for `targets` chosen among `known`, the chats
    /// still running. One let go only for room keeps what the user chose
    /// for it, its terminal and its unsent files, until it attaches again.
    pub(crate) fn reconcile_within(
        &mut self,
        targets: Vec<Target>,
        known: &[Target],
        now: Instant,
        connect: &mut Connect<'_>,
    ) -> bool {
        let before = self.panes.len();
        let mut kept = Vec::with_capacity(before);
        for mut pane in std::mem::take(&mut self.panes) {
            if targets.contains(&pane.target) {
                kept.push(pane);
                continue;
            }
            pane.prepared.visuals.clear();
            self.released.extend(pane.prepared.visuals.take_released());
            #[cfg(any(target_os = "macos", windows))]
            self.closed_pages
                .extend(pane.pages.drain(..).map(|page| page.id));
            if known.contains(&pane.target) {
                self.set_aside(pane, now);
            }
        }
        self.panes = kept;
        let mut changed = self.panes.len() != before;
        let mut panes = Vec::with_capacity(targets.len());
        for target in targets {
            let index = self.panes.iter().position(|pane| pane.target == target);
            panes.push(match index {
                Some(index) => self.panes.swap_remove(index),
                None => {
                    changed = true;
                    self.revive(target, now)
                }
            });
        }
        self.panes = panes;
        self.resting.retain(known);
        self.raw.retain(|target| known.contains(target));
        self.parked.retain(|target, _| known.contains(target));
        for pane in &mut self.panes {
            if pane.target.existing.is_some() && self.existing.take_dismissed(&pane.target.pane_id)
            {
                self.raw.insert(pane.target.clone());
            }
            let due =
                pane.link.is_none() && !pane.permanent && pane.retry_at.is_none_or(|at| at <= now);
            if due {
                let loading = pane.loading();
                pane.start(now, connect);
                changed |= loading != pane.loading();
            }
        }
        changed
    }

    /// Applies what every link read; whether anything shown changed.
    /// `shown` says which panes are on screen.
    pub(crate) fn poll(&mut self, now: Instant, shown: impl Fn(&str) -> bool) -> bool {
        self.panes.iter_mut().fold(false, |changed, pane| {
            let on_screen = shown(&pane.target.pane_id);
            pane.poll(now, on_screen) | changed
        })
    }

    /// Applies the opt-in policy once the first live transcript arrives.
    /// The wire epoch identifies a session even before ACP supplies its ID,
    /// and changes on reload, but not on reconnect or ordinary updates.
    pub(crate) fn auto_accept(&mut self, enabled: bool) -> bool {
        if !enabled {
            return false;
        }
        let mut changed = false;
        for pane in &mut self.panes {
            if !pane.attached() || pane.session.transcript().read_only {
                continue;
            }
            let Some(cursor) = pane.session.since() else {
                continue;
            };
            if !self.auto_accepted.insert(cursor.epoch) || pane.session.transcript().auto_accept {
                continue;
            }
            pane.error = pane
                .send(Command::SetAutoAccept { on: true })
                .err()
                .map(|error| error.localize());
            changed = true;
        }
        changed
    }

    /// Chat pages whose panes went away.
    #[cfg(any(target_os = "macos", windows))]
    pub(crate) fn take_closed_pages(&mut self) -> Vec<crate::browser::TabId> {
        std::mem::take(&mut self.closed_pages)
    }

    pub(crate) fn take_released(&mut self) -> Vec<std::sync::Arc<gpui::RenderImage>> {
        std::mem::take(&mut self.released)
    }

    pub(crate) fn panes(&self) -> impl Iterator<Item = &ChatPane> {
        self.panes.iter()
    }

    pub(crate) fn panes_mut(&mut self) -> impl Iterator<Item = &mut ChatPane> {
        self.panes.iter_mut()
    }

    pub(crate) fn pane(&self, pane_id: &str) -> Option<&ChatPane> {
        self.panes
            .iter()
            .find(|pane| pane.target.pane_id == pane_id)
    }

    pub(crate) fn pane_mut(&mut self, pane_id: &str) -> Option<&mut ChatPane> {
        self.panes
            .iter_mut()
            .find(|pane| pane.target.pane_id == pane_id)
    }

    /// Whether `pane_id` shows the chat view rather than its terminal.
    pub(crate) fn shown(&self, pane_id: &str) -> bool {
        self.pane(pane_id)
            .is_some_and(|pane| pane.available() && !self.raw.contains(&pane.target))
    }

    /// Whether the user turned `pane_id` back to its terminal.
    pub(crate) fn raw(&self, pane_id: &str) -> bool {
        self.pane(pane_id)
            .is_some_and(|pane| self.raw.contains(&pane.target))
    }

    /// Shows the chat view over `pane_id`, or its terminal; `false` when the
    /// pane has no chat to show.
    pub(crate) fn set_raw(&mut self, pane_id: &str, raw: bool) -> bool {
        let Some(target) = self.pane(pane_id).map(|pane| pane.target.clone()) else {
            return false;
        };
        if raw {
            self.raw.insert(target);
        } else {
            self.raw.remove(&target);
        }
        true
    }
}
