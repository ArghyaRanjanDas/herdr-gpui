//! Where a Herdr space or tab was created from: an Orchestrator item (GitHub,
//! GitLab, or Azure DevOps issue/PR, or a Beads task) or a worktree created
//! from the New Worktree dialog's Pull requests / Issues tab. Clicking the
//! indicator opens the item inside Sheprd's Orchestrator, falling back to its
//! web URL when the item is not listed or the activity bar is off.
// i18n: migrated

mod cache;
#[cfg(test)]
mod tests;

pub(crate) use cache::WorktreeOriginCache;

use crate::{
    SheprdWindow,
    browser::{Location, Pick, Store, WebUrl},
    config::Theme,
    i18n::fl,
    notifications::safe_text,
    orchestrator::{
        Item, ItemKey, List, OrchestratorView, PaneQuery, Provider, WorkspaceQuery, actions,
    },
    repo_items::{Kind, SavedContext},
    sidebar::ActivityPanel,
    window::Flash,
};
use gpui::{App, Context, Window};
use sheprd_client::ConnectTarget;
use sheprd_session::{Keeper, Workspace};
use std::path::Path;

/// The kind of work item a space or tab was created from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum OriginKind {
    Issue,
    PullRequest,
    Task,
}

impl OriginKind {
    pub(crate) fn icon(self) -> &'static str {
        match self {
            Self::Issue => "icons/issue.svg",
            Self::PullRequest => "icons/pull-request.svg",
            Self::Task => "icons/beads.svg",
        }
    }

    pub(crate) fn color(self, theme: &Theme) -> u32 {
        let index = match self {
            Self::Issue => 2,       // green
            Self::PullRequest => 5, // magenta
            Self::Task => 6,        // cyan
        };
        theme.ink(theme.palette[index])
    }

    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Issue => "issue",
            Self::PullRequest => "pull_request",
            Self::Task => "task",
        }
    }
}

/// Where clicking a [`SpaceOrigin`] navigates.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum OriginTarget {
    /// An item known to the window's Orchestrator view, by canonical `ItemKey`.
    OrchestratorItem { key: String, url: Option<String> },
    /// A worktree note or closed/unlisted forge item; tries matching a live
    /// Orchestrator item by URL first, else opens `url` in the browser.
    ExternalItem { url: String },
}

/// Display metadata and navigation target for where a space or tab came from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SpaceOrigin {
    pub(crate) kind: OriginKind,
    pub(crate) identifier: String,
    pub(crate) title: Option<String>,
    pub(crate) target: OriginTarget,
}

impl SpaceOrigin {
    pub(crate) fn from_orchestrator_item(item: &Item) -> Self {
        let is_pr = item.pull_request.is_some() || item.key.native_id.starts_with("pr/");
        let kind = if is_pr {
            OriginKind::PullRequest
        } else if item.key.source.provider == Provider::Beads {
            OriginKind::Task
        } else {
            OriginKind::Issue
        };
        let unlisted = item.state == "unlisted";
        let title = (!unlisted)
            .then(|| safe_text(&item.title, 160))
            .filter(|text| !text.is_empty());
        let url = item.url.clone().or_else(|| derived_url(&item.key));
        // An unlisted stand-in has no row or description in Orchestrator; prefer
        // opening its web URL (still checking live items by URL on click) rather
        // than an empty placeholder page. Items without a web URL (such as
        // Beads tasks) still open their Orchestrator stand-in with run controls.
        let target = if unlisted && let Some(url) = url {
            OriginTarget::ExternalItem { url }
        } else {
            OriginTarget::OrchestratorItem {
                key: item.key.canonical(),
                url,
            }
        };
        Self {
            kind,
            identifier: safe_text(&item.identifier, 64),
            title,
            target,
        }
    }

    pub(crate) fn from_saved_context(
        saved: &SavedContext,
        view: Option<&OrchestratorView>,
    ) -> Self {
        if let Some(item) = view.and_then(|view| view.item_by_url(&saved.url)) {
            return Self::from_orchestrator_item(item);
        }
        let kind = match saved.kind {
            Kind::Issue => OriginKind::Issue,
            Kind::PullRequest => OriginKind::PullRequest,
        };
        let title = Some(safe_text(&saved.title, 160)).filter(|text| !text.is_empty());
        Self {
            kind,
            identifier: saved.identifier(),
            title,
            target: OriginTarget::ExternalItem {
                url: saved.url.clone(),
            },
        }
    }
}

/// Derives a validated web URL from an unlisted GitHub or GitLab [`ItemKey`]
/// when the Orchestrator only holds a stand-in without a stored URL.
fn derived_url(key: &ItemKey) -> Option<String> {
    let host = key.source.host.trim();
    let repo = key.source.repository.trim().trim_matches('/');
    if host.is_empty() || repo.is_empty() {
        return None;
    }
    let (is_pr, number) = match key.native_id.strip_prefix("pr/") {
        Some(n) => (true, n),
        None => (false, key.native_id.as_str()),
    };
    if number.is_empty() || !number.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let candidate = match (key.source.provider, is_pr) {
        (Provider::Github, true) => format!("https://{host}/{repo}/pull/{number}"),
        (Provider::Github, false) => format!("https://{host}/{repo}/issues/{number}"),
        (Provider::Gitlab, true) => format!("https://{host}/{repo}/-/merge_requests/{number}"),
        (Provider::Gitlab, false) => format!("https://{host}/{repo}/-/issues/{number}"),
        (Provider::Azure | Provider::Beads, _) => return None,
    };
    WebUrl::try_from(candidate.as_str())
        .ok()
        .map(|url| url.as_str().to_owned())
}

impl SheprdWindow {
    /// Where `workspace` on `endpoint_index` was created from, if known.
    /// Read-only: uses snapshots and cached context already in memory.
    pub(crate) fn workspace_origin(
        &self,
        endpoint_index: usize,
        workspace: &Workspace,
        cx: &App,
    ) -> Option<SpaceOrigin> {
        let endpoint = self.endpoints.get(endpoint_index)?;
        let view = self.section_view();
        let saved = self.worktree_origins.get(&endpoint.id, &workspace.cwd);
        if let Some(view) = &view {
            let view = view.read(cx);
            let target = &endpoint.connection.target;
            let (host, session) = actions::place(target);
            let owned_terminals: Vec<String> = if workspace.keeper == Keeper::App {
                let scope = crate::browser::scope(endpoint);
                cx.try_global::<Store>()
                    .map(|store| workspace_terminals(store, &scope, &workspace.id))
                    .unwrap_or_default()
            } else {
                Vec::new()
            };
            let terminal_refs: Vec<&str> = owned_terminals.iter().map(String::as_str).collect();
            let query = WorkspaceQuery {
                target,
                host: host.as_deref(),
                session: session.as_deref(),
                workspace_id: &workspace.id,
                cwd: &workspace.cwd,
                branch: workspace.branch.as_deref(),
                repo_key: workspace.worktree.as_ref().map(|tree| tree.key.as_str()),
                terminals: &terminal_refs,
            };
            if let Some(item) = view.item_for_workspace(&query) {
                if item.state != "unlisted" {
                    return Some(SpaceOrigin::from_orchestrator_item(item));
                }
                // Saved context carries the real title, kind, and URL, so prefer
                // it over an unlisted stand-in placeholder when available.
                if let Some(saved) = saved {
                    return Some(SpaceOrigin::from_saved_context(saved, Some(view)));
                }
                return Some(SpaceOrigin::from_orchestrator_item(item));
            }
        }
        let saved = saved?;
        let orchestrator = view.as_ref().map(|view| view.read(cx));
        Some(SpaceOrigin::from_saved_context(saved, orchestrator))
    }

    /// Where the active tab or focused space was created from, for the title
    /// bar / tab strip origin chip. Checks a tab-specific run first, then
    /// falls back to the focused workspace's origin.
    pub(crate) fn active_origin(&self, cx: &App) -> Option<SpaceOrigin> {
        let endpoint = self.endpoints.get(self.selected_endpoint)?;
        let sessions = self.sessions(self.selected_endpoint);
        let (_, workspace_id) = self.browser_key()?;
        let workspace = sessions.workspace(&workspace_id);

        if let Some(view) = self.section_view() {
            let view = view.read(cx);
            let target = &endpoint.connection.target;
            let (host, session) = actions::place(target);
            let pick = self.active_group().and_then(|group| self.group_pick(group));
            let (panes, terminals) = self.active_tab_targets(pick.as_ref(), cx);
            let pane_refs: Vec<&str> = panes.iter().map(String::as_str).collect();
            let terminal_refs: Vec<&str> = terminals.iter().map(String::as_str).collect();
            let query = PaneQuery {
                target,
                host: host.as_deref(),
                session: session.as_deref(),
                workspace_id: &workspace_id,
                panes: &pane_refs,
                terminals: &terminal_refs,
            };
            if let Some(item) = view.item_for_pane(&query) {
                if item.state != "unlisted" {
                    return Some(SpaceOrigin::from_orchestrator_item(item));
                }
                if let Some(saved) =
                    workspace.and_then(|ws| self.worktree_origins.get(&endpoint.id, &ws.cwd))
                {
                    return Some(SpaceOrigin::from_saved_context(saved, Some(view)));
                }
                return Some(SpaceOrigin::from_orchestrator_item(item));
            }
        }

        let workspace = workspace?;
        self.workspace_origin(self.selected_endpoint, workspace, cx)
    }

    fn active_tab_targets(&self, pick: Option<&Pick>, cx: &App) -> (Vec<String>, Vec<String>) {
        match pick {
            Some(Pick::Herdr(tab_id)) => {
                let panes = self
                    .live
                    .snapshot
                    .as_deref()
                    .map(|snapshot| {
                        snapshot
                            .panes
                            .iter()
                            .filter(|pane| pane.tab_id == *tab_id)
                            .map(|pane| pane.pane_id.clone())
                            .collect()
                    })
                    .unwrap_or_default();
                (panes, Vec::new())
            }
            Some(Pick::Page(id)) => {
                let terminals = cx
                    .try_global::<Store>()
                    .and_then(|store| store.get(*id))
                    .and_then(|tab| match &tab.location {
                        Some(Location::CoreTerminal { panes, .. }) => Some(
                            panes
                                .terminals()
                                .into_iter()
                                .map(|terminal| terminal.as_str().to_owned())
                                .collect(),
                        ),
                        _ => None,
                    })
                    .unwrap_or_default();
                (Vec::new(), terminals)
            }
            None => (Vec::new(), Vec::new()),
        }
    }

    /// Navigates to the item `origin` names: opens it in Sheprd's Orchestrator
    /// when listed and the activity bar is shown, falling back to its web URL.
    pub(crate) fn open_space_origin(
        &mut self,
        origin: &SpaceOrigin,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.dismiss_menu(window, cx);
        let (key, fallback_url) = match &origin.target {
            OriginTarget::OrchestratorItem { key, url } => (Some(key.clone()), url.clone()),
            OriginTarget::ExternalItem { url } => {
                let key = self.section_view().and_then(|view| {
                    view.read(cx)
                        .item_by_url(url)
                        .map(|item| item.key.canonical())
                });
                (key, Some(url.clone()))
            }
        };

        if let Some(key) = key
            && self.activity_bar_shown()
            && let Some(view) = self.section_view()
        {
            let target_tab = view.read(cx).tab_for_item(&key);
            if let Some(tab) = target_tab {
                let (panel, resolved_tab) = match tab {
                    List::PullRequests => (ActivityPanel::PullRequests, List::PullRequests),
                    List::Tasks if self.activity_panel_listed(ActivityPanel::Tasks) => {
                        (ActivityPanel::Tasks, List::Tasks)
                    }
                    List::Issues | List::Tasks => (ActivityPanel::Issues, List::Issues),
                };
                // Switch the section first so `sync_activity_section` does not
                // clear the detail pane opened right after.
                self.show_activity_panel(panel, window, cx);
                let opened = view.update(cx, |view, cx| view.open_item_in(&key, resolved_tab, cx));
                if opened {
                    return;
                }
            }
        }

        if let Some(url) = fallback_url.filter(|url| WebUrl::try_from(url.as_str()).is_ok()) {
            cx.open_url(&url);
            return;
        }
        if !self.activity_bar_shown() {
            self.show_flash(Flash::warning(fl!("orchestrator-activity-bar-off")), cx);
        }
    }

    /// Probes local checkouts' `herdr/context.json` files off the UI thread so
    /// worktrees created from New Worktree → Pull requests / Issues show their
    /// origin without blocking rendering.
    pub(crate) fn poll_worktree_origins(&mut self, cx: &mut Context<Self>) {
        let Some(local) = self.endpoints.first() else {
            return;
        };
        if !matches!(local.connection.target, ConnectTarget::Local) {
            return;
        }
        let endpoint_id = local.id.clone();
        let sessions = self.sessions(0);
        let checkouts: Vec<String> = sessions
            .workspaces()
            .filter(|workspace| {
                !workspace.cwd.is_empty() && Path::new(&workspace.cwd).is_absolute()
            })
            .map(|workspace| workspace.cwd.clone())
            .collect();
        let pending = self
            .worktree_origins
            .take_unprobed(&endpoint_id, &checkouts);
        if pending.is_empty() {
            return;
        }
        let task = cx.background_executor().spawn(async move {
            pending
                .into_iter()
                .map(|(endpoint, checkout)| {
                    let found = crate::repo_items::read_local_context(Path::new(&checkout));
                    (endpoint, checkout, found)
                })
                .collect::<Vec<_>>()
        });
        cx.spawn(async move |this, cx| {
            let results = task.await;
            let _ = this.update(cx, |this, cx| {
                let mut found_any = false;
                for (endpoint, checkout, value) in results {
                    found_any |= value.is_some();
                    this.worktree_origins
                        .finish_probe(endpoint, checkout, value);
                }
                if found_any {
                    cx.notify();
                }
            });
        })
        .detach();
    }
}

fn workspace_terminals(
    store: &Store,
    scope: &crate::browser::Scope,
    workspace_id: &str,
) -> Vec<String> {
    store
        .in_workspace(scope, workspace_id)
        .filter_map(|tab| match &tab.location {
            Some(Location::CoreTerminal { panes, .. }) => Some(
                panes
                    .terminals()
                    .into_iter()
                    .map(|terminal| terminal.as_str().to_owned()),
            ),
            _ => None,
        })
        .flatten()
        .collect()
}
