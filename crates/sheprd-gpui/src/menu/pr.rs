// i18n: migrated
use super::{Page, WorkspaceMenuAction};
use crate::i18n::fl;
use crate::{
    SheprdWindow,
    pull_request::{Input, Origin, Outcome, ReviewDecision, View, workspace_input},
};
use gpui::{prelude::*, *};
use sheprd_client::protocol::*;
use std::sync::Arc;

impl SheprdWindow {
    /// Where the selected device's checkouts live, if pull requests can be
    /// looked up for them: the verified local daemon, or a saved SSH device.
    /// Any other socket may be forwarded from an unknown machine.
    pub(crate) fn pr_origin(&self) -> Option<Origin> {
        self.endpoint_pr_origin(self.selected_endpoint)
    }

    /// Whose pull request answers a device's rows show: its checkouts' origin
    /// and the account set they are read with, which differs between devices
    /// signed in to their own accounts. Selected or not, so a device's rows
    /// keep the answers found while it was selected.
    pub(crate) fn endpoint_pr_view(&self, index: usize) -> Option<View> {
        let origin = self.endpoint_pr_origin(index)?;
        let tokens = self.tokens_over(self.endpoint_pr_profile(index));
        (!tokens.is_empty()).then(|| View {
            origin,
            login: tokens.key(),
        })
    }

    /// [`Self::pr_origin`] for any device, selected or not.
    fn endpoint_pr_origin(&self, index: usize) -> Option<Origin> {
        let endpoint = self.endpoints.get(index)?;
        let live = if index == self.selected_endpoint {
            &self.live
        } else {
            &endpoint.live
        };
        match &endpoint.connection.target {
            sheprd_client::ConnectTarget::Ssh { target, .. } => Some(Origin::Ssh(target.clone())),
            // With no Herdr 1 installed, the window's workspaces are the
            // app's own, in this computer's folders.
            target
                if index == 0
                    && !target.is_remote()
                    && (live.local_daemon_peer || live.missing_installation) =>
            {
                Some(Origin::Local)
            }
            _ => None,
        }
    }

    pub(super) fn refresh_workspace_pr(&mut self) {
        self.menu.pr.clear();
        let retained_pr = self
            .menu
            .target
            .as_ref()
            .filter(|target| target.retained)
            .and_then(|target| target.retained_pr.clone());
        if !self.pr_signed_in() {
            if let Some(saved) = retained_pr {
                self.menu.pr.value = Some(saved.to_pull_request());
            }
            return;
        }
        let result = (|| {
            let target = self
                .menu
                .target
                .as_ref()
                .ok_or(crate::Error::StaleWorkspace)?;
            let origin = self.pr_origin();
            // Only this machine can stand a workspace's directory in for
            // missing daemon metadata; see `workspace_input`.
            let has_repository = target.worktree.is_some()
                || matches!(target.source, super::workspace::Source::Repository { .. });
            if target.branch.as_deref().is_none_or(str::is_empty)
                || (!has_repository && origin != Some(Origin::Local))
            {
                return Err(sheprd_github::pull_request::Error::Metadata.into());
            }
            let origin = origin.ok_or(sheprd_github::pull_request::Error::UntrustedEndpoint)?;
            if !self.workspace_pr_target_current() {
                return Err(crate::Error::StaleWorkspace);
            }
            self.menu_target_input(&origin)
        })();
        match result {
            Ok(input) => {
                self.sync_pr_scope();
                self.menu.pr_connection = Some(Arc::downgrade(
                    &self.endpoints[self.selected_endpoint].connection.inbox,
                ));
                self.menu
                    .pr_cache
                    .present(&input, &mut self.menu.pr, std::time::Instant::now());
            }
            Err(error) => self.menu.pr.message = Some(error.to_string()),
        }
        if self.menu.pr.value.is_none()
            && let Some(saved) = retained_pr
        {
            self.menu.pr.value = Some(saved.to_pull_request());
            self.menu.pr.message = None;
        }
    }

    pub(super) fn sync_pr_scope(&mut self) -> bool {
        let endpoint = &self.endpoints[self.selected_endpoint];
        let same_connection = self
            .menu
            .pr_cache_connection
            .as_ref()
            .and_then(std::sync::Weak::upgrade)
            .is_some_and(|old| Arc::ptr_eq(&old, &endpoint.connection.inbox));
        // Another connection's lookups stop, but what they found stays shown
        // until this one refreshes it.
        if !same_connection {
            self.menu.pr_cache.suspend();
            self.menu.pr_cache_connection = Some(Arc::downgrade(&endpoint.connection.inbox));
        }
        if let (Some(boot), Some(tokens), Some(origin)) =
            (self.pr_boot(), self.pr_tokens(), self.prefetch_pr_origin())
        {
            let scope = (
                self.selection_epoch,
                self.endpoints[self.selected_endpoint].generation,
                boot,
            );
            // Answers belong to the whole account set: adding or signing in
            // an account may change which one reads a repository.
            let key = tokens.key();
            self.menu.pr_cache.scope(scope, tokens, &key, origin)
        } else {
            self.menu.pr_cache.suspend();
            !same_connection
        }
    }

    /// A shown local core checkout is independently trusted, but must not
    /// make an unknown/forwarded H1 socket's workspace paths local too.
    fn prefetch_pr_origin(&self) -> Option<Origin> {
        self.pr_origin().or_else(|| {
            (!self.selected_is_remote() && self.core_git_input().is_some()).then_some(Origin::Local)
        })
    }

    /// The Herdr 1 boot the PR lookups belong to, or none at all while
    /// only workspaces the app keeps for Herdr 2 are read: their checkouts
    /// need no daemon to answer. `None` while there is nothing to read.
    pub(crate) fn pr_boot(&self) -> Option<String> {
        if let Some(snapshot) = &self.live.snapshot {
            return Some(snapshot.boot_id.clone());
        }
        (self
            .sessions(self.selected_endpoint)
            .core
            .is_some_and(|core| !core.workspaces.is_empty())
            || self.core_git_input().is_some())
        .then(String::new)
    }

    fn workspace_pr_target_current(&self) -> bool {
        self.menu_target_current()
            && self.menu.pr_connection.as_ref().is_none_or(|old| {
                old.upgrade().is_some_and(|old| {
                    Arc::ptr_eq(
                        &old,
                        &self.endpoints[self.selected_endpoint].connection.inbox,
                    )
                })
            })
            && if self
                .menu
                .target
                .as_ref()
                .is_some_and(|target| target.retained)
            {
                true
            } else if self
                .menu
                .target
                .as_ref()
                .is_some_and(|target| target.keeper == sheprd_session::Keeper::App)
            {
                self.kept_pr_workspace().is_some()
            } else {
                self.live.status.is_connected() && self.menu_target_workspace().is_some()
            }
    }

    pub(super) fn kept_pr_workspace(&self) -> Option<sheprd_session::Workspace> {
        let target = self.menu.target.as_ref()?;
        let core = self.sessions(self.selected_endpoint).core?;
        let workspace = core.workspace(&target.id)?;
        let tree = workspace.worktree.as_ref()?;
        (workspace.branch == target.branch
            && target.worktree.as_ref().is_some_and(|old| {
                old.key == tree.key && old.is_linked_worktree == tree.linked
            })
            && matches!(&target.source, super::workspace::Source::Directory(cwd) if cwd == &workspace.cwd))
        .then(|| workspace.clone())
    }

    /// The menu's workspace as the live snapshot reports it, while it still
    /// has the repository and branch the menu was opened with.
    pub(super) fn menu_target_workspace(&self) -> Option<&ClientShellWorkspace> {
        let target = self.menu.target.as_ref()?;
        let snapshot = self
            .live
            .snapshot
            .as_ref()
            .filter(|snapshot| snapshot.boot_id == target.boot_id)?;
        snapshot.workspaces.iter().find(|workspace| {
            workspace.workspace_id == target.id
                && super::workspace::known_worktree(workspace) == target.worktree
                && workspace.branch == target.branch
                && target.addresses(snapshot, workspace)
        })
    }

    /// The repository lookup for the menu's workspace, read through what the
    /// menu trusts of it. A main checkout whose shell left the repository
    /// Herdr keeps for it is looked up by its current directory, which
    /// `workspace_input` already prefers over that metadata. A linked
    /// checkout routed through such a main checkout is looked up by its
    /// repository's Git directory and its own branch, which belong together;
    /// so is a main checkout only one of whose panes wandered off, by its
    /// reported branch, which is still its repository's.
    pub(super) fn menu_target_input(&self, origin: &Origin) -> crate::Result<Input> {
        let target = self
            .menu
            .target
            .as_ref()
            .ok_or(crate::Error::StaleWorkspace)?;
        // Retained closed folders have no live snapshot row; look them up
        // through their saved repository key or local checkout path.
        if target.retained {
            if let Some(tree) = target.worktree.as_ref() {
                return Ok(crate::pull_request::key_input_on(
                    &tree.key,
                    target.branch.as_deref(),
                    origin,
                )?);
            }
            if *origin == Origin::Local
                && let super::workspace::Source::Directory(cwd) = &target.source
                && let Some(branch) = target.branch.as_deref()
            {
                crate::worktree::validate_branch(branch)?;
                return Ok(Input {
                    checkout: Some(cwd.clone()),
                    repo_key: None,
                    branch: branch.to_owned(),
                });
            }
            return Err(sheprd_github::pull_request::Error::Metadata.into());
        }
        // Git named the kept workspace on its own host, without an H1 snapshot.
        if target.keeper == sheprd_session::Keeper::App {
            let workspace = self
                .kept_pr_workspace()
                .ok_or(crate::Error::StaleWorkspace)?;
            return crate::pull_request::kept_input(&workspace, *origin != Origin::Local)
                .ok_or_else(|| sheprd_github::pull_request::Error::Metadata.into());
        }
        let snapshot = self
            .live
            .snapshot
            .as_deref()
            .ok_or(crate::Error::StaleWorkspace)?;
        let workspace = self
            .menu_target_workspace()
            .ok_or(crate::Error::StaleWorkspace)?;
        match (
            &target.source,
            target.base.as_ref().or(target.branch.as_ref()),
        ) {
            (super::workspace::Source::Repository { key, .. }, Some(branch)) => {
                crate::worktree::validate_branch(branch)?;
                Ok(crate::pull_request::key_input_on(
                    key,
                    Some(branch),
                    origin,
                )?)
            }
            _ => Ok(snapshot_workspace_input(snapshot, workspace, origin)?),
        }
    }

    #[cfg(test)]
    pub(crate) fn update_workspace_pr(&mut self) -> bool {
        self.update_workspace_pr_with_closed(&[])
    }

    pub(crate) fn update_workspace_pr_with_closed(&mut self, closed: &[Input]) -> bool {
        let mut changed = false;
        if !self.pr_signed_in() {
            self.menu.pr_cache.clear();
            let keeping_retained = self
                .menu
                .target
                .as_ref()
                .is_some_and(|target| target.retained && target.retained_pr.is_some());
            if !keeping_retained {
                self.menu.pr.clear();
                if self.menu.workspace_selected == Some(WorkspaceMenuAction::PullRequest) {
                    self.menu.workspace_selected = None;
                    changed = true;
                }
            }
            return changed;
        }
        let kept = self.kept_checkout_inputs();
        let core = self.core_git_input();
        let origin = self.prefetch_pr_origin().filter(|_| {
            (self.live.status.is_connected() && self.live.snapshot.is_some())
                || !kept.is_empty()
                || core.is_some()
                || !closed.is_empty()
        });
        if let Some(origin) = origin {
            changed |= self.sync_pr_scope();
            self.menu.pr_cache.idle = !self.active;
            let now = std::time::Instant::now();
            if let Some(snapshot) = self
                .live
                .snapshot
                .as_ref()
                .filter(|_| self.live.status.is_connected() && self.pr_origin().is_some())
            {
                if self
                    .menu
                    .pr_snapshot
                    .as_ref()
                    .and_then(std::sync::Weak::upgrade)
                    .is_none_or(|old| !Arc::ptr_eq(&old, snapshot))
                {
                    self.menu.pr_snapshot = Some(Arc::downgrade(snapshot));
                    self.menu.pr_cache.retain(|input| {
                        core.as_ref() == Some(input)
                            || kept.iter().any(|(_, kept)| kept == input)
                            || closed.iter().any(|retained| retained == input)
                            || snapshot.workspaces.iter().any(|workspace| {
                                snapshot_workspace_input(snapshot, workspace, &origin)
                                    .is_ok_and(|candidate| &candidate == input)
                            })
                    });
                }
                if self.menu.pr_cache.scan_due(now) {
                    let priority = self
                        .menu
                        .target
                        .as_ref()
                        .filter(|_| self.menu.page == Some(Page::Workspace))
                        .map(|target| target.id.as_str())
                        .or(snapshot.focused_workspace_id.as_deref());
                    if let Some(workspace) = snapshot
                        .workspaces
                        .iter()
                        .find(|workspace| Some(workspace.workspace_id.as_str()) == priority)
                        && let Ok(input) = snapshot_workspace_input(snapshot, workspace, &origin)
                    {
                        self.menu.pr_cache.expire_viewed(&input, now);
                    }
                    if let Some(input) = &core {
                        self.menu.pr_cache.expire_viewed(input, now);
                    }
                    let inputs =
                        workspace_pr_inputs(snapshot, &origin, priority, self.menu.pr_cache.cursor);
                    // The shown herdr-core pane's checkout is asked first, as
                    // the workspace being looked at is.
                    let kept = kept.iter().map(|(_, input)| input.clone());
                    self.menu.pr_cache.schedule(
                        core.clone()
                            .into_iter()
                            .chain(inputs)
                            .chain(kept)
                            .chain(closed.iter().cloned()),
                        now,
                    );
                }
            } else if self.menu.pr_cache.scan_due(now) {
                // Only the workspaces the app keeps for Herdr 2, the checkout
                // of the herdr-core pane the window shows, and retained closed
                // folders whose PRs are not yet merged.
                if let Some(input) = &core {
                    self.menu.pr_cache.expire_viewed(input, now);
                }
                let kept = kept.into_iter().map(|(_, input)| input);
                self.menu.pr_cache.schedule(
                    core.clone()
                        .into_iter()
                        .chain(kept)
                        .chain(closed.iter().cloned()),
                    now,
                );
            }
            changed |= self.menu.pr_cache.poll(now);
        } else {
            // A dropped connection keeps the last answers for its return.
            self.menu.pr_cache.suspend();
        }
        if self.menu.page == Some(Page::Workspace) && !self.workspace_pr_target_current() {
            let changed_message = fl!("pr-menu-workspace-changed");
            if self.menu.pr.message.as_deref() != Some(changed_message.as_str()) {
                self.menu.pr.clear();
                self.menu.pr.message = Some(changed_message);
                changed = true;
            }
        } else if changed && self.menu.page == Some(Page::Workspace) {
            self.refresh_workspace_pr();
        }
        if self.menu.pr.value.is_none()
            && self.menu.workspace_selected == Some(WorkspaceMenuAction::PullRequest)
        {
            self.menu.workspace_selected = None;
            changed = true;
        }
        changed
    }

    pub(super) fn open_workspace_pr(&self, cx: &mut Context<Self>) {
        let retained_pr = self
            .menu
            .target
            .as_ref()
            .is_some_and(|target| target.retained && target.retained_pr.is_some());
        if (self.pr_signed_in() || retained_pr)
            && self.workspace_pr_target_current()
            && let Some(pr) = &self.menu.pr.value
        {
            cx.open_url(&pr.url);
        }
    }

    /// Cached pull request for `workspace` on `view`, checking its repository
    /// key first and falling back to its local checkout path.
    pub(crate) fn cached_workspace_pr(
        &self,
        view: &View,
        workspace: &sheprd_session::Workspace,
    ) -> Option<crate::pull_request::PullRequest> {
        let branch = workspace.branch.as_deref()?;
        if let Some(tree) = workspace.worktree.as_ref() {
            let input = Input {
                checkout: None,
                repo_key: Some(tree.key.clone()),
                branch: branch.to_owned(),
            };
            if let Some(pr) = self.menu.pr_cache.peek_input(view, &input) {
                return Some(pr.clone());
            }
        }
        let input = Input {
            checkout: Some(workspace.cwd.clone()),
            repo_key: None,
            branch: branch.to_owned(),
        };
        self.menu
            .pr_cache
            .peek_input(view, &input)
            .map(|pr| pr.clone())
    }

    /// Lookup keys for local retained closed folders whose pull request is not
    /// yet merged, so the regular PR cache scan keeps refreshing them until
    /// they merge (even if an older open PR is already cached).
    pub(crate) fn closed_project_pr_inputs(&self, cx: &App) -> Vec<Input> {
        if self.selected_endpoint != 0 {
            return Vec::new();
        }
        let Some(endpoint) = self.endpoints.first() else {
            return Vec::new();
        };
        if endpoint.id != crate::endpoint::LOCAL || endpoint.connection.target.is_remote() {
            return Vec::new();
        }
        let scope = crate::browser::scope(endpoint);
        let Some(store) = cx.try_global::<crate::browser::Store>() else {
            return Vec::new();
        };
        store
            .closed_projects(&scope)
            .filter(|project| {
                project
                    .pr
                    .as_ref()
                    .is_none_or(|pr| pr.state != crate::pull_request::State::Merged)
            })
            .filter_map(|project| {
                let branch = project.branch.as_deref()?;
                if let Some(tree) = project.worktree.as_ref() {
                    crate::pull_request::key_input(&tree.key, Some(branch)).ok()
                } else if crate::worktree::validate_branch(branch).is_ok() {
                    Some(Input {
                        checkout: Some(project.cwd.clone()),
                        repo_key: None,
                        branch: branch.to_owned(),
                    })
                } else {
                    None
                }
            })
            .collect()
    }

    /// Persists refreshed PR summaries from `pr_cache` onto local retained
    /// closed folders (for example, when an open PR merges after tab closure).
    pub(crate) fn sync_closed_project_prs(&mut self, cx: &mut App) -> bool {
        let Some(endpoint) = self.endpoints.first() else {
            return false;
        };
        if endpoint.id != crate::endpoint::LOCAL || endpoint.connection.target.is_remote() {
            return false;
        }
        let scope = crate::browser::scope(endpoint);
        let Some(view) = self.endpoint_pr_view(0) else {
            return false;
        };
        let projects: Vec<_> = cx
            .try_global::<crate::browser::Store>()
            .map(|store| store.closed_projects(&scope).cloned().collect())
            .unwrap_or_default();
        if projects.is_empty() {
            return false;
        }
        let mut updates = Vec::new();
        for project in &projects {
            let workspace = project.workspace();
            if let Some(pr) = self.cached_workspace_pr(&view, &workspace) {
                let saved = crate::pull_request::SavedPullRequest::from_pr(&pr);
                if project.pr.as_ref() != Some(&saved) {
                    updates.push((project.id.clone(), saved));
                }
            }
        }
        if updates.is_empty() {
            return false;
        }
        let mut changed = false;
        crate::browser::Store::update(cx, |store| {
            for (id, saved) in updates {
                changed |= store.update_closed_project_pr(&scope, &id, saved);
            }
        });
        changed
    }

    /// The pull request section: a card with the PR's state, title, checks,
    /// review, and size, which opens the PR; or one line saying why there is
    /// none to show.
    pub(super) fn render_workspace_pr(&self, text_width: Pixels, cx: &mut Context<Self>) -> Div {
        let theme = &self.theme;
        let pr = &self.menu.pr;
        let small = px((self.config.ui.size - 1.).max(8.));
        let mut section = div()
            .debug_selector(|| "workspace-pr".into())
            .mt(px(8.))
            .pt(px(4.))
            .pb(px(2.))
            .border_t_1()
            .border_color(rgb(theme.active))
            .flex_none()
            .min_w_0()
            .child(
                div()
                    .px(px(8.))
                    .pt(px(4.))
                    .pb(px(4.))
                    .text_size(small)
                    .text_color(rgb(theme.muted))
                    .child(fl!("pr-menu-heading")),
            );
        let card = || {
            div()
                .mx(px(2.))
                .p(px(8.))
                .flex_none()
                .min_w_0()
                .border_1()
                .border_color(rgb(theme.active))
                .rounded(px(crate::config::corners::CONTROL))
        };
        let pill = |text: SharedString, color: u32| {
            div()
                .flex_none()
                .px(px(6.))
                .rounded(px(crate::config::corners::CONTROL))
                .bg(rgba((color << 8) | 0x20))
                .text_color(rgb(color))
                .child(text)
        };
        if let Some(value) = &pr.value {
            let action = WorkspaceMenuAction::PullRequest;
            let selected = self.menu.workspace_selected == Some(action);
            let checks = match value.checks_outcome() {
                Some(Outcome::Failed) => theme.ink(theme.palette[1]),
                Some(Outcome::Pending) => theme.ink(theme.palette[3]),
                Some(Outcome::Passed) => theme.ink(theme.palette[2]),
                _ => theme.muted,
            };
            let review = match value.review_decision {
                ReviewDecision::Approved => theme.ink(theme.palette[2]),
                ReviewDecision::ChangesRequested => theme.ink(theme.palette[1]),
                ReviewDecision::ReviewRequired => theme.ink(theme.palette[3]),
                ReviewDecision::None => theme.muted,
            };
            section =
                section.child(
                    card()
                        .id("workspace-pr-card")
                        .debug_selector(|| "workspace-pr-card".into())
                        .cursor_pointer()
                        .when(selected, |card| card.bg(rgb(theme.active)))
                        .on_hover(cx.listener(move |this, hovered, _, cx| {
                            if *hovered {
                                this.menu.workspace_selected = Some(action);
                            } else if this.menu.workspace_selected == Some(action) {
                                this.menu.workspace_selected = None;
                            }
                            cx.notify();
                        }))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            this.activate_workspace_menu(action, window, cx);
                        }))
                        .child(
                            div()
                                .w(text_width)
                                .flex()
                                .items_center()
                                .gap(px(8.))
                                .child(pill(
                                    value.lifecycle().into(),
                                    crate::pull_request::color(value, theme),
                                ))
                                .child(
                                    div()
                                        .id("workspace-pr-title")
                                        .debug_selector(|| "workspace-pr-title".into())
                                        .flex_1()
                                        .min_w_0()
                                        .truncate()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(crate::sidebar::label_text(&format!(
                                            "#{} {}",
                                            value.number, value.title
                                        ))),
                                )
                                .child(
                                    svg()
                                        .path("icons/external.svg")
                                        .size(px(14.))
                                        .flex_none()
                                        .text_color(rgb(if selected {
                                            theme.foreground
                                        } else {
                                            theme.muted
                                        })),
                                ),
                        )
                        .child(
                            div()
                                .mt(px(2.))
                                .w(text_width)
                                .truncate()
                                .text_size(small)
                                .text_color(rgb(theme.muted))
                                .child(crate::sidebar::label_text(&format!(
                                    "{} -> {}",
                                    value.head_ref_name, value.base_ref_name
                                ))),
                        )
                        .child(
                            div()
                                .mt(px(8.))
                                .w(text_width)
                                .flex()
                                .flex_wrap()
                                .items_center()
                                .gap(px(6.))
                                .text_size(small)
                                .child(pill(value.checks_summary.clone().into(), checks))
                                .child(pill(value.review().into(), review))
                                .child(
                                    div()
                                        .flex()
                                        .gap(px(6.))
                                        .child(
                                            div()
                                                .text_color(rgb(theme.ink(theme.palette[2])))
                                                .child(crate::sidebar::label_text(&format!(
                                                    "+{}",
                                                    value.additions
                                                ))),
                                        )
                                        .child(
                                            div()
                                                .text_color(rgb(theme.ink(theme.palette[1])))
                                                .child(crate::sidebar::label_text(&format!(
                                                    "-{}",
                                                    value.deletions
                                                ))),
                                        )
                                        .child(div().text_color(rgb(theme.muted)).child(fl!(
                                            "pr-menu-files",
                                            count = value.changed_files
                                        ))),
                                ),
                        )
                        .child(
                            div()
                                .mt(px(6.))
                                .w(text_width)
                                .truncate()
                                .text_size(small)
                                .text_color(rgb(theme.muted))
                                .child(value.merge_status()),
                        ),
                );
        }
        let note = if pr.loading {
            Some(fl!("pr-menu-checking"))
        } else if let Some(message) = &pr.message {
            Some(if pr.value.is_some() {
                fl!("pr-menu-stale", message = message.as_str())
            } else {
                message.clone()
            })
        } else if pr.value.is_none() {
            Some(fl!("pr-menu-none"))
        } else {
            None
        };
        if let Some(note) = note {
            // Without a PR the note is the card; beside one it annotates it.
            let line = div()
                .flex()
                .items_center()
                .gap(px(8.))
                .text_color(rgb(theme.muted))
                .when(pr.value.is_none(), |line| {
                    line.child(
                        svg()
                            .path("icons/git-branch.svg")
                            .size(px(14.))
                            .flex_none()
                            .text_color(rgb(theme.muted)),
                    )
                })
                .child(div().flex_1().min_w_0().child(note));
            section = section.child(if pr.value.is_none() {
                card().child(line)
            } else {
                div().px(px(8.)).pt(px(6.)).child(line)
            });
        }
        section
    }

    #[cfg(any(test, all(feature = "integration-test", target_os = "macos")))]
    pub(crate) fn workspace_pr_fixture(
        &mut self,
        value: crate::pull_request::PullRequest,
    ) -> crate::Result<()> {
        let snapshot = self
            .live
            .snapshot
            .as_deref()
            .ok_or(crate::Error::StaleWorkspace)?;
        let workspace = self
            .menu_target_workspace()
            .ok_or(crate::Error::StaleWorkspace)?;
        let input = snapshot_workspace_input(snapshot, workspace, &Origin::Local)?;
        self.menu.github = crate::github::Auth::connected_fixture();
        self.seed_pr(input, value, std::time::Instant::now());
        self.refresh_workspace_pr();
        Ok(())
    }

    #[cfg(all(feature = "integration-test", target_os = "macos"))]
    pub(crate) fn native_workspace_dialog_steps(
        &self,
        action: super::WorkspaceAction,
    ) -> Option<usize> {
        let actions = self.workspace_menu_actions();
        let target = actions
            .iter()
            .position(|item| *item == WorkspaceMenuAction::Dialog(action))?;
        let selected = self
            .menu
            .workspace_selected
            .and_then(|selected| actions.iter().position(|item| *item == selected));
        Some(selected.map_or(target + 1, |selected| {
            (target + actions.len() - selected) % actions.len()
        }))
    }

    /// Records `value` as the prefetch would: signed in, under the selected
    /// device's view, which on this machine needs a verified local daemon.
    #[cfg(any(test, all(feature = "integration-test", target_os = "macos")))]
    pub(crate) fn seed_pr(
        &mut self,
        input: Input,
        value: crate::pull_request::PullRequest,
        now: std::time::Instant,
    ) {
        if !self.menu.github.connected() {
            self.menu.github = crate::github::Auth::connected_fixture();
        }
        if self.selected_endpoint == 0 {
            self.live.local_daemon_peer = true;
        }
        self.sync_pr_scope();
        self.menu.pr_cache.seed(input, value, now);
    }

    /// [`Self::seed_pr`] for a finished lookup that found no pull request.
    #[cfg(test)]
    pub(crate) fn seed_no_pr(&mut self, input: Input, now: std::time::Instant) {
        if !self.menu.github.connected() {
            self.menu.github = crate::github::Auth::connected_fixture();
        }
        if self.selected_endpoint == 0 {
            self.live.local_daemon_peer = true;
        }
        self.sync_pr_scope();
        self.menu.pr_cache.seed_none(input, now);
    }

    #[cfg(any(test, feature = "integration-test"))]
    pub(crate) fn github_fixture(
        &mut self,
        waiting: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_menu(window, cx);
        self.menu.page = Some(Page::GitHub);
        self.menu.github = crate::github::Auth::fixture(waiting);
        cx.notify();
    }
}

/// The pull request lookup key for `workspace` in `snapshot`: like
/// `workspace_input`, except a main checkout whose focused pane wandered off
/// while its first tab's root pane stayed in the kept repository is still
/// looked up by that repository's Git directory and its reported branch.
pub(crate) fn snapshot_workspace_input(
    snapshot: &ClientShellSnapshot,
    workspace: &ClientShellWorkspace,
    origin: &Origin,
) -> sheprd_github::Result<Input> {
    if let super::workspace::Source::Repository { key, .. } =
        super::workspace::Source::of(snapshot, workspace)
    {
        return crate::pull_request::key_input_on(&key, workspace.branch.as_deref(), origin);
    }
    workspace_input(workspace, origin)
}

pub(super) fn workspace_pr_inputs<'a>(
    snapshot: &'a ClientShellSnapshot,
    origin: &'a Origin,
    open: Option<&'a str>,
    cursor: usize,
) -> impl Iterator<Item = Input> + 'a {
    let count = snapshot.workspaces.len();
    let start = cursor % count.max(1);
    let priority = open.or(snapshot.focused_workspace_id.as_deref());
    // Alternate priority and round-robin admission so focus changes cannot
    // starve the rest of the live workspace list. Cache scheduling deduplicates.
    snapshot
        .workspaces
        .iter()
        .filter(move |workspace| {
            cursor.is_multiple_of(2) && Some(workspace.workspace_id.as_str()) == priority
        })
        .chain(snapshot.workspaces.iter().cycle().skip(start).take(count))
        .filter_map(|workspace| snapshot_workspace_input(snapshot, workspace, origin).ok())
}

#[cfg(test)]
mod tests;
