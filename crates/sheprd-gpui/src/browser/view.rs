//! The window side of browser tabs: their entries in the tab strip, the page
//! and its toolbar in a group where the terminal would be, and requests to
//! open one.
#[cfg(any(target_os = "macos", windows))]
use super::Annotations;
use super::{
    Location, Scope, Store, TabId, WebUrl,
    groups::{GroupId, GroupIds, Layout, Pick, SavedLayout},
};
use crate::i18n::fl;
use crate::{NavigationTarget, SheprdWindow, search_input::SearchInput, window::Flash};
use gpui::{prelude::*, *};
use std::{
    collections::{HashMap, HashSet},
    path::Path,
    sync::Arc,
};

mod agent_tab;
pub(in crate::browser) mod present;
mod render;
mod requests;

/// One window's browser state. How each workspace's view is split, and what
/// each group shows, is the window's own choice, like its focused workspace;
/// the tabs themselves are the app's.
pub(crate) struct Browser {
    /// Per workspace, its groups. A workspace missing here has one group
    /// following its terminal.
    pub(crate) layouts: HashMap<(Scope, String), Layout>,
    /// Layouts saved before this window opened, restored the first time it
    /// shows each workspace.
    pub(crate) saved: HashMap<(Scope, String), SavedLayout>,
    /// The workspace whose layout was just restored, whose group in use is
    /// taken back to its tab once, rather than following wherever the
    /// daemon's focus was left.
    pub(crate) restored: Option<(Scope, String)>,
    pub(super) group_ids: GroupIds,
    /// The group drawn before the window has a workspace to split.
    pub(super) fallback_group: GroupId,
    #[cfg(any(target_os = "macos", windows))]
    pub(super) pages: super::Pages,
    /// Each page's icon, as this window's page last reported it.
    #[cfg(any(target_os = "macos", windows))]
    pub(super) favicons: HashMap<TabId, Arc<RenderImage>>,
    /// Groups whose shown tab closed where their strips were not at hand:
    /// in another window, or in a workspace not on screen. Each is given
    /// another of its tabs, or closed, when its workspace next settles.
    pub(super) emptied: Vec<GroupId>,
    /// Tabs this window keeps out of its strips, as tearing one off does.
    pub(crate) hidden: super::hidden::Hidden,
    /// Tabs being closed one after another, as Close Others closes them.
    pub(crate) closing: Option<crate::close_modal::CloseRun>,
    /// Herdr tabs whose close waits for its undo window to pass.
    pub(crate) undo: super::undo_close::UndoClose,
    /// Where each group drew last frame, so a carried tab knows the group
    /// it is over.
    pub(crate) group_bounds: std::rc::Rc<std::cell::RefCell<HashMap<GroupId, Bounds<Pixels>>>>,
    /// Each group's address field, and the tab whose address it last showed.
    pub(super) addresses: HashMap<GroupId, (Entity<SearchInput>, Option<TabId>)>,
    /// The group whose "+" asked for a new Herdr tab, which it picks once
    /// the daemon focuses the tab.
    pub(super) new_tab_group: Option<((Scope, String), GroupId)>,
    /// The connection of each group that shows a terminal.
    pub(crate) terminals: crate::group_terminals::GroupTerminals,
    /// Tabs growing into the strip as they open.
    pub(super) appear: super::tab_appear::TabAppear,
    /// Each strip's sideways scroll.
    pub(super) tab_scroll: super::tab_scroll::TabScroll,
    /// Each strip's connected tab body, for layouts that draw one.
    pub(crate) tab_body: super::tab_body::TabBodies,
    /// Groups opening from a split and folding away as they close.
    pub(super) group_motion: super::group_motion::GroupMotion,
    /// Why each tab's page could not be created, shown in its place. One
    /// per tab, so a failure elsewhere never clears another's and sets it
    /// retrying; bounded by the tabs the store keeps.
    pub(super) failed: HashMap<TabId, SharedString>,
    /// Whether the VS Code server answers, asked before its pages open.
    pub(super) code_server: super::code::CodeServer,
    /// The same for each SSH host's own VS Code server, by its target.
    pub(super) host_code_servers: HashMap<String, super::code::CodeServer>,
    /// VS Code tabs that moved to their host's server from this computer's,
    /// where they could name no folder: each opens its workspace's folder
    /// once its workspace is focused, which is when that folder is known.
    pub(super) code_folderless: HashSet<TabId>,
    pub(super) px0: super::px0::Pages,
    /// The last Herdr 1 snapshot observed on the selected host and whichever
    /// of its workspaces was in front: one missing from the next snapshot of
    /// the same boot was closed.
    workspaces: Option<(
        Scope,
        Arc<sheprd_client::protocol::ClientShellSnapshot>,
        Option<String>,
    )>,
    /// The Herdr tabs of the last snapshot, with its boot and revision: one
    /// missing from the next snapshot of the same boot, in a workspace still
    /// open, was closed and can be reopened.
    pub(super) herdr_tabs: Option<(Scope, String, u64, Vec<super::ClosedHerdrTab>)>,
    #[cfg(any(target_os = "macos", windows))]
    pub(super) annotations: Annotations,
    /// The menu page open when pages were last presented, which the menu's
    /// measured cover belongs to. Windows pages draw above the window, so
    /// those a menu covers hide.
    #[cfg(windows)]
    pub(super) cover_page: Option<crate::menu::Page>,
    /// While the pointer is over the status bar, the band above it where
    /// the bar's tooltips show. The Windows pages in the band hide, as for a
    /// menu.
    #[cfg(windows)]
    pub(super) tooltip_band: Option<Bounds<Pixels>>,
    /// Where the status bar last drew, which the band sits above.
    #[cfg(windows)]
    pub(super) status_bar: std::rc::Rc<std::cell::Cell<Option<Bounds<Pixels>>>>,
    /// Where the window's toasts, notice cards, and file-transfer card drew.
    /// The Windows pages they reach hide, as for a menu.
    #[cfg(windows)]
    pub(super) overlays: std::rc::Rc<std::cell::RefCell<present::Overlays>>,
}

impl Browser {
    pub(crate) fn new(cx: &mut App) -> Self {
        let mut group_ids = GroupIds::default();
        Self {
            layouts: HashMap::new(),
            saved: super::Layouts::snapshot(cx),
            restored: None,
            fallback_group: group_ids.next(),
            group_ids,
            #[cfg(any(target_os = "macos", windows))]
            pages: Default::default(),
            #[cfg(any(target_os = "macos", windows))]
            favicons: HashMap::new(),
            emptied: Vec::new(),
            hidden: Default::default(),
            closing: None,
            undo: Default::default(),
            group_bounds: Default::default(),
            addresses: HashMap::new(),
            new_tab_group: None,
            terminals: Default::default(),
            appear: Default::default(),
            tab_scroll: Default::default(),
            tab_body: Default::default(),
            group_motion: Default::default(),
            failed: HashMap::new(),
            code_server: Default::default(),
            host_code_servers: HashMap::new(),
            code_folderless: HashSet::new(),
            px0: Default::default(),
            workspaces: None,
            herdr_tabs: None,
            #[cfg(any(target_os = "macos", windows))]
            annotations: Annotations::default(),
            #[cfg(windows)]
            cover_page: None,
            #[cfg(windows)]
            tooltip_band: None,
            #[cfg(windows)]
            status_bar: Default::default(),
            #[cfg(windows)]
            overlays: Default::default(),
        }
    }

    /// Returns native keyboard ownership to GPUI before its click is handled.
    #[cfg(any(target_os = "macos", windows))]
    pub(crate) fn blur_page_keyboard(&self) {
        if let Some(id) = self.pages.keyboard_page() {
            self.pages.blur(id);
        }
    }

    /// Where each page drew in the frame being drawn, which the window's
    /// backgrounds leave unpainted.
    #[cfg(target_os = "macos")]
    pub(crate) fn drawn_pages(&self) -> super::page::Drawn {
        self.pages.drawn()
    }
}

/// Names the daemon behind an endpoint the way browser tabs remember it.
pub(crate) fn scope(endpoint: &crate::endpoint::Endpoint) -> Scope {
    match endpoint.connection.target.socket_path() {
        Ok(path) => Scope::local(&path),
        Err(_) => Scope::endpoint(&endpoint.id),
    }
}

/// Page titles run long; a tab shows the start of one.
pub(super) fn tab_label(title: &str) -> SharedString {
    crate::truncate::tab_title(title).into()
}

pub(super) fn store(cx: &App) -> Option<&Store> {
    cx.try_global::<Store>()
}

/// Name and custom-label flag for a kept workspace promoted from a closing
/// Herdr 1 workspace.
fn promoted_label(
    workspace: &sheprd_client::protocol::ClientShellWorkspace,
    cwd: &str,
) -> (String, bool) {
    if !workspace.label.trim().is_empty() {
        return (workspace.label.clone(), workspace.custom_label);
    }
    let folder = (!cwd.is_empty()).then(|| Path::new(cwd));
    crate::core_terminals::kept_label(None, folder)
}

/// What [`SheprdWindow::open_workspace_page`] did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PageOpened {
    /// In a tab of the workspace, shown once its navigation lands.
    Tab,
    /// In the system browser, on a build without page tabs.
    SystemBrowser,
    /// Not opened: too many tabs are open.
    Full,
    /// Not opened: the window has no such host, or cannot go to the workspace.
    Unreachable,
}

impl SheprdWindow {
    /// The workspace tabs belong to: a workspace the app keeps for Herdr 2
    /// when one is in front, else the one Herdr 1 focuses.
    pub(crate) fn browser_key(&self) -> Option<(Scope, String)> {
        let endpoint = &self.endpoints[self.selected_endpoint];
        if let Some(kept) = self.kept_in_front() {
            return Some((scope(endpoint), kept.to_owned()));
        }
        let workspace = match &self.live.snapshot {
            Some(snapshot) => snapshot.focused_workspace_id.clone()?,
            None if self.live.missing_installation => crate::core_terminals::WORKSPACE.to_owned(),
            None => return None,
        };
        Some((scope(endpoint), workspace))
    }

    /// Herdr 1's focused workspace, while it is in front rather than one the
    /// app keeps for Herdr 2.
    pub(crate) fn herdr_workspace_in_front(&self) -> Option<&str> {
        if self.kept_in_front().is_some() {
            return None;
        }
        self.live.snapshot.as_ref()?.focused_workspace_id.as_deref()
    }

    /// Herdr 1's tabs of the workspace in front, in its order: none while a
    /// workspace the app keeps is in front.
    pub(crate) fn herdr_tabs_in_front(
        &self,
    ) -> impl Iterator<Item = &sheprd_client::protocol::ClientShellTab> {
        let workspace = self.herdr_workspace_in_front();
        self.live
            .snapshot
            .iter()
            .flat_map(|snapshot| &snapshot.tabs)
            .filter(move |tab| Some(tab.workspace_id.as_str()) == workspace)
    }

    /// The focused workspace's browser tabs, in the order they opened.
    pub(crate) fn browser_tab_ids(&self, cx: &App) -> Vec<TabId> {
        let (Some((scope, workspace)), Some(store)) = (self.browser_key(), store(cx)) else {
            return Vec::new();
        };
        store
            .in_workspace(&scope, &workspace)
            .map(|tab| tab.id)
            .collect()
    }

    pub(crate) fn forget_browser_tabs(&mut self, mut gone: impl FnMut(TabId) -> bool) {
        let browser = &mut self.browser;
        for layout in browser.layouts.values_mut() {
            let closed: Vec<Pick> = layout
                .tabs()
                .filter(|pick| matches!(pick, Pick::Page(id) if gone(*id)))
                .cloned()
                .collect();
            for pick in closed {
                browser.emptied.extend(layout.forget(&pick));
            }
        }
        #[cfg(any(target_os = "macos", windows))]
        self.browser.pages.retain(|id| !gone(id));
        self.browser.failed.retain(|id, _| !gone(*id));
        #[cfg(any(target_os = "macos", windows))]
        let annotated: Vec<TabId> = self
            .browser
            .annotations
            .ids()
            .filter(|id| gone(*id))
            .collect();
        #[cfg(any(target_os = "macos", windows))]
        for id in annotated {
            self.browser.annotations.forget(id);
        }
    }

    /// Opens a tab in the focused workspace, or tells the user why not.
    pub(crate) fn open_browser_tab(
        &mut self,
        url: Option<WebUrl>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !super::EMBEDDED {
            match url {
                Some(url) => cx.open_url(url.as_str()),
                None => self.show_flash(Flash::warning(fl!("browser-unsupported")), cx),
            }
            return;
        }
        let Some((scope, workspace)) = self.browser_key() else {
            self.show_flash(Flash::warning(fl!("browser-open-workspace-first")), cx);
            return;
        };
        let location = url.map(|url| Location::Web { url });
        match Store::update(cx, |store| store.open(scope, &workspace, location, None)) {
            Some(id) => self.show_browser_tab(id, window, cx),
            None => self.show_flash(Flash::warning(fl!("browser-too-many-tabs")), cx),
        }
    }

    /// Opens `url` in a tab of one endpoint's workspace and shows it there,
    /// as clicking a listening port does. The page's tab is reused when the
    /// workspace already has one on that address. Builds that cannot embed a
    /// page hand it to the system browser.
    pub(crate) fn open_workspace_page(
        &mut self,
        endpoint: &str,
        workspace: &str,
        url: WebUrl,
        focus: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> PageOpened {
        if focus && !super::EMBEDDED {
            cx.open_url(url.as_str());
            return PageOpened::SystemBrowser;
        }
        let Some(index) = self.endpoints.iter().position(|e| e.id == endpoint) else {
            return PageOpened::Unreachable;
        };
        let scope = scope(&self.endpoints[index]);
        let location = Location::Web { url };
        let opened = Store::update(cx, |store| store.open_location(scope, workspace, location));
        let Some(id) = opened else {
            self.show_flash(Flash::warning(fl!("browser-too-many-tabs")), cx);
            return PageOpened::Full;
        };
        if !focus {
            cx.notify();
            return PageOpened::Tab;
        }
        if !self.navigate_endpoint(endpoint, NavigationTarget::Workspace(workspace), cx) {
            return PageOpened::Unreachable;
        }
        // Recorded against the workspace, so the tab shows once the
        // navigation lands even if it is still in flight.
        self.show_browser_tab(id, window, cx);
        cx.notify();
        PageOpened::Tab
    }

    /// Applies page reports, drops tabs other windows closed, and forgets the
    /// tabs of workspaces the daemon closed. Runs on every window tick.
    pub(crate) fn poll_browser(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Also here, not only as the window draws: a window macOS does not
        // draw, as while the screen is locked, still makes pages, and each
        // takes the theme's light or dark as it is made. Cheap when unchanged.
        #[cfg(any(target_os = "macos", windows))]
        self.browser.pages.set_theme(&self.theme);
        #[cfg(any(target_os = "macos", windows))]
        self.apply_page_events(window, cx);
        #[cfg(any(target_os = "macos", windows))]
        self.forget_favicons(window, cx);
        if let Some(store) = store(cx) {
            let gone: HashSet<TabId> = self
                .browser
                .layouts
                .values()
                .flat_map(Layout::tabs)
                .filter_map(|pick| match pick {
                    Pick::Page(id) => Some(*id),
                    Pick::Herdr(_) => None,
                })
                .filter(|id| store.get(*id).is_none())
                .collect();
            #[cfg(any(target_os = "macos", windows))]
            let gone: HashSet<TabId> = gone
                .into_iter()
                .chain(
                    self.browser
                        .pages
                        .ids()
                        // A chat's panel page has no tab; its chat owns it.
                        .filter(|id| store.get(*id).is_none() && !id.is_panel()),
                )
                .collect();
            if !gone.is_empty() {
                self.forget_browser_tabs(|id| gone.contains(&id));
                cx.notify();
            }
        }
        self.observe_closed_herdr_tabs(cx);
        self.forget_closed_workspaces(cx);
        self.settle_groups(window, cx);
        #[cfg(any(target_os = "macos", windows))]
        self.ensure_shown_pages(window, cx);
        self.advance_close_run(window, cx);
        self.poll_undo_close(cx);
        self.ensure_code_page(window, cx);
        self.ensure_px0_page(window, cx);
        self.poll_deliveries(cx);
        self.poll_reveal(window, cx);
        self.poll_reviews(cx);
        self.poll_code_views(cx);
        self.poll_orchestrators(window, cx);
        self.sync_addresses(false, window, cx);
    }

    fn forget_closed_workspaces(&mut self, cx: &mut Context<Self>) {
        let Some(snapshot) = self.live.snapshot.as_ref().cloned() else {
            return;
        };
        let scope = scope(&self.endpoints[self.selected_endpoint]);
        let current_front = self.herdr_workspace_in_front().map(str::to_owned);
        if let Some((seen_scope, seen_snapshot, seen_front)) = &mut self.browser.workspaces
            && seen_scope == &scope
            && Arc::ptr_eq(seen_snapshot, &snapshot)
        {
            if *seen_front != current_front {
                *seen_front = current_front;
            }
            return;
        }
        let previous =
            self.browser
                .workspaces
                .replace((scope.clone(), snapshot.clone(), current_front));
        // A restarted daemon or another session proves nothing was closed.
        let Some((_, seen_snapshot, seen_front)) = previous.filter(|(seen_scope, seen, _)| {
            seen_scope == &scope && seen.boot_id == snapshot.boot_id
        }) else {
            return;
        };
        let current: HashSet<&str> = snapshot
            .workspaces
            .iter()
            .map(|workspace| workspace.workspace_id.as_str())
            .collect();
        let disappeared: Vec<&sheprd_client::protocol::ClientShellWorkspace> = seen_snapshot
            .workspaces
            .iter()
            .filter(|workspace| !current.contains(workspace.workspace_id.as_str()))
            .collect();
        if disappeared.is_empty() {
            return;
        }
        // A Herdr 1 workspace that closed because its last Herdr 1 pane/tab
        // ended while Herdr 2 terminal tabs remain is promoted to an app-kept
        // workspace so the worktree stays open and its Herdr 2 terminals survive.
        let mut promoted: Vec<(String, String)> = Vec::new();
        let mut closed: Vec<String> = Vec::new();
        let mut promotion_full = false;
        let now = std::time::Instant::now();
        for workspace in disappeared {
            let id = &workspace.workspace_id;
            let already_promoted = store(cx)
                .and_then(|store| store.promoted_workspace(&scope, id, now))
                .map(str::to_owned);
            if let Some(kept_id) = already_promoted {
                promoted.push((id.clone(), kept_id));
                continue;
            }
            let should_promote = store(cx).is_some_and(|store| {
                !store.is_closing_herdr_workspace(&scope, id, now)
                    && store.has_driven_core_tabs(&scope, id)
            });
            if should_promote {
                let cwd = self.seen_workspace_cwd(&seen_snapshot, &scope, workspace, cx);
                let (label, custom) = promoted_label(workspace, &cwd);
                let kept = Store::update(cx, |store| {
                    store.promote_workspace(&scope, id, &label, &cwd, custom)
                });
                if let Some(kept_id) = kept {
                    promoted.push((id.clone(), kept_id));
                    continue;
                }
                promotion_full = true;
            }
            closed.push(id.clone());
        }
        if promotion_full {
            self.show_flash(Flash::warning(fl!("core-workspaces-too-many")), cx);
        }
        if !promoted.is_empty() {
            for (old_id, kept_id) in &promoted {
                let old_key = (scope.clone(), old_id.clone());
                let new_key = (scope.clone(), kept_id.clone());
                if let Some(layout) = self.browser.layouts.remove(&old_key) {
                    self.browser.layouts.insert(new_key.clone(), layout);
                }
                if let Some(saved) = self.browser.saved.remove(&old_key) {
                    self.browser.saved.insert(new_key.clone(), saved);
                }
                if self.browser.restored.as_ref() == Some(&old_key) {
                    self.browser.restored = Some(new_key);
                }
                if let Some(run) = &mut self.browser.closing {
                    run.retarget_workspace(&scope, old_id, kept_id);
                }
                self.browser
                    .hidden
                    .promote_workspace(&scope, old_id, kept_id);
                super::Layouts::move_workspace(cx, &scope, old_id, kept_id);
            }
            self.refresh_core_session(cx);
            if let Some(front) = seen_front.as_deref()
                && let Some((_, kept_id)) = promoted.iter().find(|(old, _)| old == front)
            {
                self.front_watch
                    .retarget_workspace(self.selected_endpoint, front, kept_id);
                if self.focus_kept_workspace(kept_id, cx)
                    && let Some((_, _, saved_front)) = &mut self.browser.workspaces
                {
                    *saved_front = None;
                }
            }
            cx.notify();
        }
        if closed.is_empty() {
            return;
        }
        self.browser
            .layouts
            .retain(|(saved, workspace), _| saved != &scope || !closed.contains(workspace));
        self.browser.hidden.forget_workspaces(&scope, &closed);
        super::Layouts::forget_workspaces(cx, &scope, &closed);
        if !store(cx).is_some_and(|store| store.has_workspaces(&scope, &closed)) {
            return;
        }
        Store::update(cx, |store| store.forget_workspaces(&scope, &closed));
        cx.notify();
    }

    fn seen_workspace_cwd(
        &self,
        snapshot: &sheprd_client::protocol::ClientShellSnapshot,
        scope: &Scope,
        workspace: &sheprd_client::protocol::ClientShellWorkspace,
        cx: &App,
    ) -> String {
        if !workspace.new_workspace_cwd.is_empty() {
            return workspace.new_workspace_cwd.clone();
        }
        if let Some(cwd) = snapshot
            .panes
            .iter()
            .filter(|pane| pane.workspace_id == workspace.workspace_id)
            .find_map(|pane| pane.cwd.as_deref().or(pane.foreground_cwd.as_deref()))
            .filter(|cwd| !cwd.is_empty())
        {
            return cwd.to_owned();
        }
        store(cx)
            .and_then(|store| self.core_workspace_cwd(store, scope, &workspace.workspace_id))
            .map(str::to_owned)
            .unwrap_or_default()
    }

    #[cfg(any(target_os = "macos", windows))]
    fn apply_page_events(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        use super::native::Event;
        while let Some(event) = self.browser.pages.next_event() {
            match event {
                Event::Title(id, title) => {
                    Store::update(cx, |store| store.visited(id, None, Some(&title)));
                }
                // The field follows on the next sync, unless someone is
                // typing in it.
                Event::Loaded(id, url) => {
                    let visited = store(cx)
                        .and_then(|store| store.get(id))
                        .and_then(|tab| tab.location.as_ref()?.visited(&url));
                    if let Some(location) = visited {
                        Store::update(cx, |store| store.visited(id, Some(location), None));
                    }
                    self.page_loaded(id);
                    self.browser.pages.script(id, &super::favicon::script());
                }
                Event::Posted(id, body, from) => match super::favicon::Favicon::parse(&body) {
                    Some(favicon) => self.page_favicon(id, favicon, window, cx),
                    None => self.page_posted(id, &body, from, window, cx),
                },
                #[cfg(target_os = "macos")]
                Event::Captured(id, capture, tiff) => self.page_captured(id, capture, tiff, cx),
                Event::NewWindow(id, url) => {
                    if let Ok(url) = WebUrl::try_from(url.as_str())
                        && let Some((Some(group), opened)) = self.open_beside(id, url, cx)
                    {
                        self.show_browser_tab_in(Some(group), opened, window, cx);
                    }
                }
                #[cfg(target_os = "macos")]
                Event::Opened(id, url, source, popup) => {
                    // Without a tab the popup is dropped, and with it the
                    // opener's link to it.
                    if let Some((group, opened)) = self.open_beside(id, url, cx) {
                        if let Err(error) = self.browser.pages.adopt(opened, source, popup, window)
                        {
                            tracing::warn!(%error, "Cannot show a popup's page");
                            self.browser
                                .failed
                                .insert(opened, crate::i18n::Localize::localize(&error).into());
                        }
                        if let Some(group) = group {
                            self.show_browser_tab_in(Some(group), opened, window, cx);
                        }
                    }
                }
                #[cfg(target_os = "macos")]
                Event::Closed(id) => self.close_browser_tab(id, window, cx),
            }
        }
    }

    /// Shows the icon tab `id`'s page reported, or the globe again when it
    /// has none.
    #[cfg(any(target_os = "macos", windows))]
    fn page_favicon(
        &mut self,
        id: TabId,
        favicon: super::favicon::Favicon,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let replaced = match favicon {
            super::favicon::Favicon::Icon(icon) => self.browser.favicons.insert(id, Arc::new(icon)),
            super::favicon::Favicon::Missing => self.browser.favicons.remove(&id),
        };
        // The old icon's texture is freed rather than kept for the window's life.
        if let Some(old) = replaced {
            let _ = window.drop_image(old);
        }
        cx.notify();
    }

    /// Frees the icons of tabs the app no longer has.
    #[cfg(any(target_os = "macos", windows))]
    fn forget_favicons(&mut self, window: &mut Window, cx: &App) {
        let Some(store) = store(cx) else {
            return;
        };
        self.browser.favicons.retain(|id, icon| {
            let live = store.get(*id).is_some();
            if !live {
                let _ = window.drop_image(icon.clone());
            }
            live
        });
    }

    /// The icon to show on tab `id` in place of the globe, if its page
    /// reported one.
    pub(super) fn tab_favicon(&self, id: TabId) -> Option<Arc<RenderImage>> {
        #[cfg(any(target_os = "macos", windows))]
        return self.browser.favicons.get(&id).cloned();
        #[cfg(not(any(target_os = "macos", windows)))]
        {
            let _ = id;
            None
        }
    }

    /// Opens a tab on `url` for a page of tab `opener`, in its workspace and
    /// in the group showing it. Returns that group and the new tab.
    #[cfg(any(target_os = "macos", windows))]
    fn open_beside(
        &mut self,
        opener: TabId,
        url: WebUrl,
        cx: &mut Context<Self>,
    ) -> Option<(Option<GroupId>, TabId)> {
        let parent = store(cx).and_then(|store| store.get(opener)).cloned()?;
        let group = self.group_showing(&Pick::Page(opener), cx);
        let opened = Store::update(cx, |store| {
            store.open(
                parent.scope,
                &parent.workspace_id,
                Some(Location::Web { url }),
                parent.origin,
            )
        })?;
        Some((group, opened))
    }

    /// Whether a notes panel or a note is still moving, so the window draws
    /// another frame. Only builds that show pages have either.
    pub(crate) fn annotations_moving(&self) -> bool {
        #[cfg(any(target_os = "macos", windows))]
        return self.browser.annotations.moving(crate::motion::now());
        #[cfg(not(any(target_os = "macos", windows)))]
        false
    }
}

#[cfg(test)]
mod tests;
