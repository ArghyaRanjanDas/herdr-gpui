//! The app's browser tabs: which page each one shows and the workspace it
//! belongs to. Herdr has no browser panes, so these live only in this client;
//! every window shows the same tabs for a workspace, each with its own page.
use super::{Editor, Location, WebUrl, zoom::Zoom};
use crate::{core_terminals::Host, i18n::fl};
use crate::{reorder::Beside, state_file};
use gpui::{App, Global};
use serde::{Deserialize, Serialize};
use sheprd_session::SavedWorkspace;
use std::collections::VecDeque;
use std::path::PathBuf;

mod closed_projects;
mod kept;
pub(crate) mod spaces;

pub(crate) use kept::{WorkspacePromotion, is_kept_id};

const MAX_TABS: usize = 256;
const MAX_FILE_BYTES: u64 = 1024 * 1024;
const MAX_TITLE_CHARS: usize = 200;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub(crate) struct TabId(u64);

#[cfg(test)]
impl TabId {
    pub(crate) fn test(id: u64) -> Self {
        Self(id)
    }
}

impl TabId {
    /// The `n`th page a chat shows in a message. Store tabs count up from
    /// one, so these count down from the top and the two never meet.
    #[cfg(any(target_os = "macos", windows, test))]
    pub(crate) const fn panel(n: u64) -> Self {
        Self(u64::MAX - n)
    }

    pub(crate) const fn number(self) -> u64 {
        self.0
    }

    /// Whether this is a chat's page rather than a store tab.
    #[cfg(any(target_os = "macos", windows, test))]
    pub(crate) const fn is_panel(self) -> bool {
        self.0 > u64::MAX / 2
    }
}

/// An ID a control request names, as `tab list` printed it. Only ever
/// compared with the store's own IDs.
impl From<u64> for TabId {
    fn from(id: u64) -> Self {
        Self(id)
    }
}

impl From<TabId> for u64 {
    fn from(id: TabId) -> Self {
        id.0
    }
}

impl std::fmt::Display for TabId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

/// The daemon a workspace ID belongs to. IDs are only unique within one
/// daemon, so a local session and a saved host can both have a `w_1`.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub(crate) struct Scope(String);

impl Scope {
    /// A local daemon, named by the client socket the window connects to.
    pub(crate) fn local(client_socket: &std::path::Path) -> Self {
        Self(format!("local:{}", client_socket.display()))
    }

    /// Whether the daemon is on this computer.
    pub(crate) fn is_local(&self) -> bool {
        self.0.starts_with("local:")
    }

    /// A saved SSH host, named by its catalog ID.
    pub(crate) fn endpoint(id: &str) -> Self {
        Self(id.to_owned())
    }

    /// The scope as `tab list` reports a tab's host.
    pub(crate) fn as_str(&self) -> &str {
        &self.0
    }
}

/// Editor tabs are singletons per provider and workspace. Their saved names
/// remain flat strings for compatibility with earlier tab files.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Place {
    #[default]
    Group,
    Editor(Editor),
}

impl Serialize for Place {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Group => serializer.serialize_str("group"),
            Self::Editor(editor) => editor.serialize(serializer),
        }
    }
}

impl<'de> Deserialize<'de> for Place {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let name = String::deserialize(deserializer)?;
        if name == "group" {
            return Ok(Self::Group);
        }
        Editor::deserialize(serde::de::value::StrDeserializer::<D::Error>::new(&name))
            .map(Self::Editor)
    }
}

impl Place {
    pub(crate) fn is_editor(self) -> bool {
        self.editor().is_some()
    }

    pub(crate) fn editor(self) -> Option<Editor> {
        match self {
            Self::Group => None,
            Self::Editor(editor) => Some(editor),
        }
    }

    /// Whether this is the workspace's VS Code tab.
    pub(crate) fn is_code(self) -> bool {
        self.editor() == Some(Editor::VsCode)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Tab {
    pub id: TabId,
    pub scope: Scope,
    pub workspace_id: String,
    /// `None` for a new tab still waiting for an address.
    pub location: Option<Location>,
    /// The page's own title once it reports one; the host until then.
    pub title: String,
    /// The Herdr pane whose agent opened the tab, which notes on the page
    /// go back to.
    #[serde(default)]
    pub origin: Option<String>,
    /// Tabs saved before panels existed are all `Group` tabs.
    #[serde(default, skip_serializing_if = "is_group")]
    pub place: Place,
    /// The id of the tab in its core's shared document (`spaces`), once
    /// it has one: a herdr-core tab of a kept workspace.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub space: Option<String>,
    /// How large the page draws; tabs saved before zoom draw at 100%.
    #[serde(default, skip_serializing_if = "Zoom::is_actual")]
    pub zoom: Zoom,
}

fn is_group(place: &Place) -> bool {
    *place == Place::Group
}

impl Tab {
    /// The title the window shows: a page's own, or the one the app gives
    /// a tab it draws or one still waiting for an address. An editor tab
    /// keeps its product's name while it waits, and a terminal tab shows its
    /// program's title once the program sets one.
    pub(crate) fn label(&self) -> String {
        match &self.location {
            None if self.place.is_editor() => self.title.clone(),
            None => fl!("browser-tab-new"),
            Some(location @ Location::CoreTerminal { .. })
                if !self.title.is_empty() && self.title != location.default_title() =>
            {
                self.title.clone()
            }
            Some(location) => location.drawn_title().unwrap_or_else(|| self.title.clone()),
        }
    }

    fn valid(&self) -> bool {
        !self.workspace_id.is_empty()
            && self.workspace_id.len() <= 256
            && self.title.chars().count() <= MAX_TITLE_CHARS
            && self
                .origin
                .as_ref()
                .is_none_or(|pane| !pane.is_empty() && pane.len() <= 256)
            // Editor tabs are not annotation destinations for terminal agents.
            && (!self.place.is_editor() || self.origin.is_none())
    }
}

#[derive(Serialize, Deserialize)]
struct Saved {
    tabs: Vec<Tab>,
    /// The workspaces the app keeps for Herdr 2 terminals; files from before
    /// them have none.
    #[serde(
        default,
        deserialize_with = "sheprd_session::saved::readable_workspaces",
        skip_serializing_if = "Vec::is_empty"
    )]
    workspaces: Vec<SavedWorkspace>,
    /// What each core's shared document held when last read, by scope.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    synced: std::collections::BTreeMap<String, spaces::Synced>,
}

/// A project path retained in Spaces after Herdr 1 closes its last tab.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct ClosedProject {
    pub(crate) id: String,
    pub(crate) scope: String,
    pub(crate) cwd: String,
    pub(crate) label: String,
    #[serde(default)]
    pub(crate) custom_label: bool,
    pub(crate) branch: Option<String>,
    #[serde(default)]
    pub(crate) worktree: Option<ClosedProjectWorktree>,
    /// Last known pull request for this checkout so merged PR links stay
    /// reachable after the folder's terminal tabs close.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) pr: Option<crate::pull_request::SavedPullRequest>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct ClosedProjectWorktree {
    pub(crate) key: String,
    pub(crate) label: String,
    pub(crate) linked: bool,
}

impl ClosedProject {
    fn valid(&self) -> bool {
        !self.id.is_empty()
            && self.id.len() <= 256
            && self
                .id
                .strip_prefix("closed-project-")
                .is_some_and(|suffix| {
                    suffix.parse::<u64>().is_ok() || uuid::Uuid::parse_str(suffix).is_ok()
                })
            && !self.scope.is_empty()
            && self.scope.len() <= 1024
            && !self.scope.chars().any(char::is_control)
            && !self.cwd.is_empty()
            && self.cwd.len() <= sheprd_session::saved::MAX_CWD_BYTES
            && std::path::Path::new(&self.cwd).is_absolute()
            && !self.cwd.chars().any(char::is_control)
            && !self.label.is_empty()
            && self.label.chars().count() <= sheprd_session::saved::MAX_LABEL_CHARS
            && !self.label.chars().any(char::is_control)
            && self.branch.as_ref().is_none_or(|branch| {
                !branch.is_empty() && branch.len() <= 1024 && !branch.chars().any(char::is_control)
            })
            && self.worktree.as_ref().is_none_or(|tree| {
                !tree.key.is_empty()
                    && tree.key.len() <= 8192
                    && !tree.key.chars().any(char::is_control)
                    && !tree.label.is_empty()
                    && tree.label.chars().count() <= sheprd_session::saved::MAX_LABEL_CHARS
                    && !tree.label.chars().any(char::is_control)
            })
            && self
                .pr
                .as_ref()
                .is_none_or(crate::pull_request::SavedPullRequest::valid)
    }

    pub(crate) fn workspace(&self) -> sheprd_session::Workspace {
        sheprd_session::Workspace {
            ahead_behind: None,
            branch: self.branch.clone(),
            cwd: self.cwd.clone(),
            custom_label: self.custom_label,
            id: self.id.clone(),
            keeper: sheprd_session::Keeper::Herdr1,
            label: self.label.clone(),
            status: sheprd_client::protocol::AgentStatus::Idle,
            tabs: Vec::new(),
            tokens: Vec::new(),
            worktree: self.worktree.as_ref().map(|tree| sheprd_session::Worktree {
                key: tree.key.clone(),
                label: tree.label.clone(),
                linked: tree.linked,
            }),
        }
    }
}

#[derive(Default)]
pub(crate) struct Store {
    tabs: Vec<Tab>,
    /// Herdr 2 workspaces, in the user's order (`kept.rs`).
    pub(super) workspaces: Vec<SavedWorkspace>,
    /// Herdr 1 projects preserved after their final tab closes.
    pub(super) closed_projects: Vec<ClosedProject>,
    /// Closes asked for from a menu: their folders never come back as rows.
    pub(super) suppressed: VecDeque<(String, String, String)>,
    closed_project_writer: Option<state_file::Writer<closed_projects::Saved>>,
    _closed_project_owner: Option<std::fs::File>,
    next: u64,
    /// Tabs taken out because a core's shared document dropped them, whose
    /// terminals the client that closed them ends, not a window here.
    pub(super) dropped: VecDeque<TabId>,
    /// What each core's shared document held when last read (`spaces.rs`).
    pub(super) synced: std::collections::BTreeMap<String, spaces::Synced>,
    pub(super) closed: super::closed::ClosedTabs,
    writer: Option<state_file::Writer<Saved>>,
    /// Held from before the tabs are read until the app quits, so the
    /// remote control daemon never edits them under it.
    _owner: Option<std::fs::File>,
    quitting: bool,
    /// herdr-core terminals of closed tabs and the core each runs in, for a
    /// window connected to that core to end.
    ending: Vec<Ending>,
    /// Herdr 1 workspaces explicitly closed or removed by the app, so their
    /// disappearance drops their tabs instead of promoting them to kept ones.
    closing_herdr: Vec<(Scope, String, std::time::Instant)>,
    /// Herdr 1 workspaces with an active archive-script tab that will run
    /// `herdr worktree remove` on success. Lives as long as that archive tab
    /// stays open on that daemon boot (no TTL).
    archiving_herdr: Vec<kept::ArchivingHerdr>,
    /// Recent Herdr 1 workspaces promoted or rescued when their last Herdr 1
    /// pane closed while Herdr 2 tabs remained: `(scope, from, to, is_new_kept, at)`.
    promoted_herdr: Vec<(Scope, String, String, bool, std::time::Instant)>,
}

impl Global for Store {}

/// A herdr-core terminal to end, and the core it runs in.
pub(crate) type Ending = (Host, sheprd_backend::TerminalId);

/// Page titles are untrusted: one line, bounded, and free of control and
/// bidirectional formatting characters that could disguise a tab.
fn clean_title(title: &str) -> String {
    crate::notifications::safe_text(title, MAX_TITLE_CHARS * 4)
        .chars()
        .take(MAX_TITLE_CHARS)
        .collect::<String>()
        .trim()
        .to_owned()
}

fn parse(bytes: &[u8]) -> crate::Result<Saved> {
    let mut saved: Saved = serde_json::from_slice(bytes)?;
    if saved.tabs.len() > MAX_TABS || !saved.tabs.iter().all(Tab::valid) {
        return Err(crate::Error::InvalidBrowserTabs);
    }
    // A damaged workspace costs only itself: its tabs stay with their id.
    saved.workspaces.retain(SavedWorkspace::valid);
    saved.workspaces.truncate(kept::MAX_WORKSPACES);
    Ok(saved)
}

/// How long the app waits at launch for the remote control daemon to finish
/// an edit of the saved tabs it made while the app was closed.
const OWN_WAIT: std::time::Duration = std::time::Duration::from_secs(2);

/// Takes ownership before reading or starting a writer. A slow phone split
/// can outlast the startup budget; failing to acquire must never fall through
/// to unlocked reads/writes that could erase its eventual commit.
fn own(path: &std::path::Path, wait: std::time::Duration) -> std::io::Result<std::fs::File> {
    let lock = sheprd_session::saved::lock_path(path);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let file = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(&lock)?;
    let started = std::time::Instant::now();
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(file),
            Err(std::fs::TryLockError::WouldBlock) if started.elapsed() < wait => {
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            Err(std::fs::TryLockError::WouldBlock) => {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::WouldBlock,
                    // i18n: data
                    "Saved tabs are being changed by another client; try opening Sheprd again shortly",
                ));
            }
            Err(std::fs::TryLockError::Error(error)) => return Err(error),
        }
    }
}

impl Store {
    pub(crate) fn path() -> Option<PathBuf> {
        crate::preferences::state_dir().map(|dir| dir.join("browser-tabs.json"))
    }

    /// Called before starting GPUI, like the window state. A missing or
    /// damaged file starts with no tabs.
    pub(crate) fn load() -> std::io::Result<Self> {
        Self::load_at(Self::path(), OWN_WAIT)
    }

    fn load_at(path: Option<PathBuf>, wait: std::time::Duration) -> std::io::Result<Self> {
        let owner = path.as_deref().map(|path| own(path, wait)).transpose()?;
        let saved = path
            .as_deref()
            .map(|path| {
                state_file::read(path, MAX_FILE_BYTES).and_then(|bytes| {
                    bytes.as_deref().map_or(
                        Ok(Saved {
                            tabs: Vec::new(),
                            workspaces: Vec::new(),
                            synced: Default::default(),
                        }),
                        parse,
                    )
                })
            })
            .transpose()
            .unwrap_or_else(|error| {
                tracing::warn!(%error, "Cannot restore browser tabs");
                None
            });
        let (tabs, workspaces, synced) = saved.map_or_else(Default::default, |saved| {
            (saved.tabs, saved.workspaces, saved.synced)
        });
        let (projects, project_writer, project_owner) =
            closed_projects::load(path.as_deref(), OWN_WAIT);
        let writer = path.and_then(
            |path| match state_file::Writer::start("browser-tabs", path) {
                Ok(writer) => Some(writer),
                Err(error) => {
                    tracing::warn!(%error, "Cannot start browser-tab worker");
                    None
                }
            },
        );
        let mut store = Self::with_tabs(tabs, writer);
        store.workspaces = workspaces;
        store.synced = synced;
        store.closed_projects = projects;
        store.closed_project_writer = project_writer;
        store._closed_project_owner = project_owner;
        store._owner = owner;
        Ok(store)
    }

    fn with_tabs(mut tabs: Vec<Tab>, writer: Option<state_file::Writer<Saved>>) -> Self {
        // Earlier builds hosted the orchestrator in a tab; its sections now
        // own it, so such tabs are dropped rather than restored.
        tabs.retain(|tab| !matches!(tab.location, Some(Location::Orchestrator { .. })));
        let next = tabs.iter().map(|tab| tab.id.0 + 1).max().unwrap_or(0);
        Self {
            _owner: None,
            tabs,
            workspaces: Vec::new(),
            closed_projects: Vec::new(),
            closed_project_writer: None,
            suppressed: VecDeque::new(),
            _closed_project_owner: None,
            next,
            dropped: Default::default(),
            synced: Default::default(),
            closed: Default::default(),
            writer,
            quitting: false,
            ending: Vec::new(),
            closing_herdr: Vec::new(),
            archiving_herdr: Vec::new(),
            promoted_herdr: Vec::new(),
        }
    }

    pub(crate) fn install(self, cx: &mut App) {
        cx.set_global(self);
        cx.on_app_quit(|cx| {
            let store = cx.global_mut::<Self>();
            store.quitting = true;
            let writer = store.writer.take();
            let project_writer = store.closed_project_writer.take();
            cx.background_executor().spawn(async move {
                if let Some(writer) = writer {
                    writer.finish();
                }
                if let Some(writer) = project_writer {
                    writer.finish();
                }
            })
        })
        .detach();
    }

    /// Runs `f` against the app's store, creating an unsaved one for
    /// fixtures that never installed it.
    pub(crate) fn update<R>(cx: &mut App, f: impl FnOnce(&mut Self) -> R) -> R {
        if !cx.has_global::<Self>() {
            cx.set_global(Self::default());
        }
        f(cx.global_mut::<Self>())
    }

    pub(super) fn save(&self) {
        if self.quitting {
            return;
        }
        if let Some(writer) = &self.writer {
            writer.save(Saved {
                tabs: self.tabs.clone(),
                workspaces: self.workspaces.clone(),
                synced: self.synced.clone(),
            });
        }
    }

    /// Every tab of every workspace, in the order they were opened.
    pub(crate) fn tabs(&self) -> impl Iterator<Item = &Tab> {
        self.tabs.iter()
    }

    pub(crate) fn get(&self, id: TabId) -> Option<&Tab> {
        self.tabs.iter().find(|tab| tab.id == id)
    }

    /// The tab strip tabs of one workspace, in the order they were opened,
    /// the VS Code tab among them while it is in the groups.
    pub(crate) fn in_workspace<'a>(
        &'a self,
        scope: &'a Scope,
        workspace_id: &'a str,
    ) -> impl Iterator<Item = &'a Tab> + 'a {
        self.tabs
            .iter()
            .filter(move |tab| &tab.scope == scope && tab.workspace_id == workspace_id)
    }

    /// Every tab of one host, in the order they were opened.
    pub(crate) fn in_scope<'a>(&'a self, scope: &'a Scope) -> impl Iterator<Item = &'a Tab> + 'a {
        self.tabs.iter().filter(move |tab| &tab.scope == scope)
    }

    /// The workspace's VS Code tab, if it has one.
    pub(crate) fn code_tab(&self, scope: &Scope, workspace_id: &str) -> Option<&Tab> {
        self.editor_tab(scope, workspace_id, Editor::VsCode)
    }

    pub(crate) fn px0_tab(&self, scope: &Scope, workspace_id: &str) -> Option<&Tab> {
        self.editor_tab(scope, workspace_id, Editor::Px0)
    }

    pub(crate) fn editor_tab(
        &self,
        scope: &Scope,
        workspace_id: &str,
        editor: Editor,
    ) -> Option<&Tab> {
        self.tabs.iter().find(|tab| {
            tab.place.editor() == Some(editor)
                && &tab.scope == scope
                && tab.workspace_id == workspace_id
        })
    }

    pub(crate) fn open_editor_tab(
        &mut self,
        scope: Scope,
        workspace_id: &str,
        editor: Editor,
        location: Option<Location>,
    ) -> Option<TabId> {
        if let Some(tab) = self.editor_tab(&scope, workspace_id, editor) {
            return Some(tab.id);
        }
        let waiting = location.is_none();
        let id = self.push(scope, workspace_id, location, None, Place::Editor(editor))?;
        if waiting {
            self.visited(id, None, Some(editor.name()));
        }
        Some(id)
    }

    pub(crate) fn open_location(
        &mut self,
        scope: Scope,
        workspace: &str,
        location: Location,
    ) -> Option<TabId> {
        self.opened_before(&scope, workspace, None, &location)
            .or_else(|| self.open(scope, workspace, Some(location), None))
    }

    /// Opens a tab for the strips, or returns `None` when the app already
    /// holds the most it keeps.
    pub(crate) fn open(
        &mut self,
        scope: Scope,
        workspace_id: &str,
        location: Option<Location>,
        origin: Option<String>,
    ) -> Option<TabId> {
        self.push(scope, workspace_id, location, origin, Place::Group)
    }

    fn push(
        &mut self,
        scope: Scope,
        workspace_id: &str,
        location: Option<Location>,
        origin: Option<String>,
        place: Place,
    ) -> Option<TabId> {
        let title = location
            .as_ref()
            // i18n: data
            .map_or_else(|| "New Tab".to_owned(), Location::default_title);
        self.restore_tab(Tab {
            id: TabId(0),
            scope,
            workspace_id: workspace_id.to_owned(),
            location,
            title,
            origin,
            place,
            space: None,
            zoom: Zoom::default(),
        })
    }

    /// How many more tabs the app can hold.
    pub(crate) fn room(&self) -> usize {
        MAX_TABS.saturating_sub(self.tabs.len())
    }

    pub(super) fn restore_tab(&mut self, mut tab: Tab) -> Option<TabId> {
        if self.tabs.len() >= MAX_TABS {
            return None;
        }
        let id = TabId(self.next);
        self.next += 1;
        tab.id = id;
        self.tabs.push(tab);
        self.save();
        Some(id)
    }

    /// The tab one agent, or the user when `origin` is None, already opened
    /// on this page, which showing the page again reuses rather than stacking
    /// another tab.
    pub(crate) fn opened_before(
        &self,
        scope: &Scope,
        workspace_id: &str,
        origin: Option<&str>,
        location: &Location,
    ) -> Option<TabId> {
        self.tabs
            .iter()
            .find(|tab| {
                tab.place == Place::Group
                    && &tab.scope == scope
                    && tab.workspace_id == workspace_id
                    && tab.origin.as_deref() == origin
                    && tab.location.as_ref() == Some(location)
            })
            .map(|tab| tab.id)
    }

    /// The tabs a pane's agent opened.
    pub(crate) fn opened_by<'a>(&'a self, pane_id: &'a str) -> impl Iterator<Item = &'a Tab> + 'a {
        self.tabs
            .iter()
            .filter(move |tab| tab.origin.as_deref() == Some(pane_id))
    }

    /// Moves a tab beside another; whether it moved. Workspaces list their
    /// tabs in store order, so landing beside one of the same workspace
    /// reorders that workspace's strip alone.
    pub(crate) fn move_tab(&mut self, id: TabId, beside: Beside<TabId>) -> bool {
        let (Beside::Before(anchor) | Beside::After(anchor)) = beside;
        if anchor == id {
            return false;
        }
        let Some(from) = self.tabs.iter().position(|tab| tab.id == id) else {
            return false;
        };
        let tab = self.tabs.remove(from);
        let Some(at) = self.tabs.iter().position(|tab| tab.id == anchor) else {
            self.tabs.insert(from, tab);
            return false;
        };
        let to = match beside {
            Beside::Before(_) => at,
            Beside::After(_) => at + 1,
        };
        self.tabs.insert(to, tab);
        if to == from {
            return false;
        }
        self.save();
        true
    }

    /// Closes a tab. A herdr-core tab's terminals end with it, as a Herdr
    /// tab's panes do, so it cannot be reopened; a mirror only stops
    /// watching.
    pub(crate) fn close(&mut self, id: TabId) -> Option<Tab> {
        let tab = self.detach(id)?;
        match &tab.location {
            Some(Location::CoreTerminal { .. }) => self.ending.extend(Self::driven_terminals(&tab)),
            _ => self.closed.push_page(tab.clone()),
        }
        Some(tab)
    }

    /// The herdr-core terminals `tab` types into; none for a mirror or a
    /// page.
    fn driven_terminals(tab: &Tab) -> Vec<Ending> {
        match &tab.location {
            Some(Location::CoreTerminal {
                panes,
                observe: false,
                ..
            }) => {
                let host = Host::of(&tab.scope);
                panes
                    .terminals()
                    .into_iter()
                    .map(|terminal| (host.clone(), terminal.clone()))
                    .collect()
            }
            _ => Vec::new(),
        }
    }

    /// Takes the terminals closed tabs left to end, each once, but those
    /// another tab of the same core still types into, as one a pane moved
    /// to.
    pub(crate) fn take_ending(&mut self) -> Vec<Ending> {
        let mut ending: Vec<Ending> = Vec::new();
        for queued in std::mem::take(&mut self.ending) {
            let (host, terminal) = &queued;
            let held = self.tabs.iter().any(|tab| {
                matches!(
                    &tab.location,
                    Some(Location::CoreTerminal { panes, observe: false, .. })
                        if panes.contains(terminal) && Host::of(&tab.scope) == *host
                )
            });
            if !held && !ending.contains(&queued) {
                ending.push(queued);
            }
        }
        ending
    }

    /// Queues `terminals` of a tab already closed to end, as a layout split
    /// after its last save still holds.
    pub(crate) fn end_terminals(&mut self, terminals: impl IntoIterator<Item = Ending>) {
        self.ending.extend(terminals);
    }

    /// Whether closed tabs left terminals to end.
    pub(crate) fn has_ending(&self) -> bool {
        !self.ending.is_empty()
    }

    /// Removes a tab without recording it as closed, as when its view moves
    /// into a detached window of its own.
    pub(crate) fn detach(&mut self, id: TabId) -> Option<Tab> {
        let index = self.tabs.iter().position(|tab| tab.id == id)?;
        let tab = self.tabs.remove(index);
        self.save();
        Some(tab)
    }

    /// Moves a tab to `workspace_id`, another workspace of its daemon, after
    /// that workspace's tabs. Returns whether it moved.
    pub(crate) fn move_to_workspace(&mut self, id: TabId, workspace_id: &str) -> bool {
        let Some(index) = self.tabs.iter().position(|tab| tab.id == id) else {
            return false;
        };
        if self.tabs[index].workspace_id == workspace_id || workspace_id.is_empty() {
            return false;
        }
        let mut tab = self.tabs.remove(index);
        tab.workspace_id = workspace_id.to_owned();
        self.tabs.push(tab);
        self.save();
        true
    }

    /// Records where a page went and what it calls itself. Returns whether
    /// anything changed.
    pub(crate) fn visited(
        &mut self,
        id: TabId,
        location: Option<Location>,
        title: Option<&str>,
    ) -> bool {
        let Some(tab) = self.tabs.iter_mut().find(|tab| tab.id == id) else {
            return false;
        };
        let mut changed = false;
        if let Some(location) = location
            && tab.location.as_ref() != Some(&location)
        {
            tab.location = Some(location);
            changed = true;
        }
        if let Some(title) = title.map(clean_title).filter(|title| !title.is_empty())
            && tab.title != title
        {
            tab.title = title;
            changed = true;
        }
        if changed {
            self.save();
        }
        changed
    }

    /// Zooms a tab's page. Returns whether its zoom changed.
    pub(crate) fn set_zoom(&mut self, id: TabId, zoom: Zoom) -> bool {
        let Some(tab) = self.tabs.iter_mut().find(|tab| tab.id == id) else {
            return false;
        };
        if tab.zoom == zoom {
            return false;
        }
        tab.zoom = zoom;
        self.save();
        true
    }

    /// Drops the tabs of workspaces the daemon closed.
    pub(crate) fn forget_workspaces(&mut self, scope: &Scope, closed: &[String]) -> bool {
        self.closing_herdr
            .retain(|(saved, workspace, _)| saved != scope || !closed.contains(workspace));
        self.archiving_herdr
            .retain(|entry| !entry.matches_any(scope, closed));
        self.closed.forget_workspaces(scope, closed);
        let before = self.tabs.len();
        let gone = |tab: &Tab| &tab.scope == scope && closed.contains(&tab.workspace_id);
        // A closed workspace's terminal tabs end with it, as its panes do.
        let ending: Vec<_> = self
            .tabs
            .iter()
            .filter(|tab| gone(tab))
            .flat_map(Self::driven_terminals)
            .collect();
        self.ending.extend(ending);
        self.tabs.retain(|tab| !gone(tab));
        let changed = self.tabs.len() != before;
        if changed {
            self.save();
        }
        changed
    }

    /// Moves the VS Code tabs, of every workspace, that are on another server
    /// than `server` to it, where they stay in their groups: `retarget` gives
    /// each one's address there. Returns whether any moved.
    pub(crate) fn follow_code_server(
        &mut self,
        server: &WebUrl,
        serves: impl Fn(&Scope) -> bool,
        retarget: impl Fn(&WebUrl) -> WebUrl,
    ) -> Vec<TabId> {
        let origin = server.origin();
        let mut moved = Vec::new();
        for tab in &mut self.tabs {
            if !tab.place.is_code() || !serves(&tab.scope) {
                continue;
            }
            if let Some(Location::Web { url }) = &tab.location
                && url.origin() != origin
            {
                tab.location = Some(Location::Web { url: retarget(url) });
                moved.push(tab.id);
            }
        }
        if !moved.is_empty() {
            self.save();
        }
        moved
    }

    /// Whether any tab or pending close mark belongs to one of `closed`,
    /// without claiming the store for writing, which would redraw every window.
    pub(crate) fn has_workspaces(&self, scope: &Scope, closed: &[String]) -> bool {
        self.closed.has_workspaces(scope, closed)
            || self
                .closing_herdr
                .iter()
                .any(|(saved, workspace, _)| saved == scope && closed.contains(workspace))
            || self
                .archiving_herdr
                .iter()
                .any(|entry| entry.matches_any(scope, closed))
            || self
                .tabs
                .iter()
                .any(|tab| &tab.scope == scope && closed.contains(&tab.workspace_id))
    }
}

#[cfg(test)]
mod tests;
