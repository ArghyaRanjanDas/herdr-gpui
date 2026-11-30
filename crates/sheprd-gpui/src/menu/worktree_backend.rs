//! Per-creation backend in the New worktree form.
use super::worktree_source::{Pending, pick_request};
use crate::{SheprdWindow, config::TerminalBackend, dispatch::Destination, i18n::fl};
use gpui::{prelude::*, *};
use sheprd_session::Keeper;

pub(crate) use sheprd_backend::WorktreeBackend as Backend;

impl SheprdWindow {
    pub(crate) fn worktree_backend(&self) -> Backend {
        if let Some(choice) = self.menu.worktree.as_ref().and_then(|form| form.backend) {
            return choice;
        }
        let keeps = match self
            .menu
            .dispatch
            .as_ref()
            .filter(|_| !self.worktree_listing())
            .map(|p| p.destination())
        {
            Some(Destination::Host(host)) => self.dispatch_keeps(&host.endpoint_id),
            Some(Destination::Sandbox(_)) => self.new_workspaces_use_core(),
            _ => self
                .menu
                .target
                .as_ref()
                .is_some_and(|t| t.keeper == Keeper::App),
        };
        if !keeps {
            Backend::HERDR
        } else if self.config.terminal_backend == TerminalBackend::Tmux {
            Backend::TMUX
        } else {
            Backend::CORE
        }
    }

    pub(in crate::menu) fn render_worktree_backend(
        &self,
        busy: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let selected = self.worktree_backend();
        let theme = &self.theme;
        let mut row = div()
            .id("worktree-backends")
            .flex()
            .flex_wrap()
            .gap(px(4.))
            .role(Role::RadioGroup)
            .aria_label(fl!("workspace-dialog-backend"));
        for choice in [Backend::HERDR, Backend::CORE, Backend::TMUX, Backend::T3] {
            let label = match choice {
                Backend::HERDR => fl!("settings-tabs-backend-herdr"),
                Backend::CORE => fl!("settings-tabs-backend-core"),
                Backend::TMUX => fl!("settings-tabs-backend-tmux"),
                Backend::T3 => fl!("workspace-dialog-backend-t3"),
            };
            let on = selected == choice;
            let enabled = !busy
                && (choice != Backend::TMUX || cfg!(feature = "tmux"))
                && (choice != Backend::T3 || self.config.features.acp_chats);
            row = row.child(
                crate::accessibility::disabled(
                    div()
                        .id(choice.label())
                        .debug_selector(move || format!("worktree-backend-{}", choice.label()))
                        .role(Role::RadioButton)
                        .aria_label(label.clone())
                        .aria_toggled(if on { Toggled::True } else { Toggled::False }),
                    !enabled,
                )
                .px(px(8.))
                .py(px(4.))
                .rounded(px(crate::config::corners::CONTROL))
                .border_1()
                .border_color(rgb(if on { theme.primary() } else { theme.active }))
                .when(on, |b| b.bg(rgb(theme.primary_wash())))
                .when(!enabled, |b| b.opacity(0.45))
                .when(enabled, |b| {
                    b.cursor_pointer()
                        .hover(|b| b.bg(rgb(theme.active)))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            if let Some(form) = &mut this.menu.worktree {
                                form.backend = Some(choice);
                                this.menu.error = None;
                                cx.notify();
                            }
                        }))
                })
                .child(label),
            );
        }
        row
    }

    /// Resolve the source separately from the new workspace's keeper. In
    /// particular, a forwarded socket's daemon paths are not local paths.
    pub(in crate::menu) fn creation_checkout(&self) -> crate::Result<String> {
        if !self.menu_target_current() {
            return Err(crate::Error::StaleConnection);
        }
        if self
            .menu
            .target
            .as_ref()
            .is_some_and(|target| target.keeper == Keeper::App)
        {
            return self
                .kept_pr_workspace()
                .map(|workspace| workspace.cwd)
                .ok_or(crate::Error::StaleWorkspace);
        }
        if !self.live.status.is_connected()
            || (!self.selected_is_remote() && !self.live.local_daemon_peer)
        {
            return Err(sheprd_github::pull_request::Error::UntrustedEndpoint.into());
        }
        let target = self
            .menu
            .target
            .as_ref()
            .ok_or(crate::Error::StaleWorkspace)?;
        let snapshot = self
            .live
            .snapshot
            .as_deref()
            .ok_or(crate::Error::NoSnapshot)?;
        target.validate_repository(snapshot)?;
        let workspace = self
            .menu_target_workspace()
            .ok_or(crate::Error::StaleWorkspace)?;
        let path = match &target.source {
            super::workspace::Source::Directory(path) => path,
            super::workspace::Source::Repository { root, .. } => root,
            super::workspace::Source::Workspace => &workspace.new_workspace_cwd,
        };
        if path.is_empty() {
            return Err(crate::Error::WorkspaceRepositoryChanged);
        }
        Ok(path.to_owned())
    }

    pub(in crate::menu) fn herdr_create_from_kept(
        &self,
        text: &str,
    ) -> crate::Result<(sheprd_client::Method, serde_json::Value)> {
        let target = self
            .menu
            .target
            .as_ref()
            .ok_or(crate::Error::StaleWorkspace)?;
        if !self.selected_is_remote() && !self.live.local_daemon_peer {
            return Err(sheprd_github::pull_request::Error::UntrustedEndpoint.into());
        }
        let checkout = self.creation_checkout()?;
        let (cwd, base) = match target
            .worktree
            .as_ref()
            .filter(|tree| tree.is_linked_worktree)
        {
            Some(tree) => {
                let root = crate::worktree::checkout_root(&tree.key)
                    .ok_or(crate::Error::WorkspaceRepositoryChanged)?;
                let branch = target
                    .branch
                    .as_deref()
                    .ok_or(crate::Error::InvalidBranchName)?;
                crate::worktree::validate_branch(branch)?;
                (root.to_owned(), format!("refs/heads/{branch}"))
            }
            None => (checkout, target.base_ref()?),
        };
        let mut params =
            serde_json::json!({"cwd": cwd, "base": base, "focus": true, "trust_repository": false});
        if !text.trim().is_empty() {
            crate::worktree::validate_branch(text.trim())?;
            params["branch"] = text.trim().into();
        }
        Ok((sheprd_client::Method::WorktreeCreate, params))
    }

    /// Queue the daemon request for a picked row, under the same fences a
    /// typed branch submission uses.
    pub(in crate::menu) fn submit_pick(&mut self, pending: &Pending, cx: &mut Context<Self>) {
        let from_kept = self.kept_checkout().is_some();
        if (pending.opens() && from_kept)
            || (!pending.opens() && self.worktree_backend() != Backend::HERDR)
        {
            let ask = self
                .menu
                .target
                .as_ref()
                .ok_or(crate::Error::StaleWorkspace)
                .and_then(|target| target.base_ref())
                .and_then(|base| super::workspace::Ask::of(pending, base));
            match ask {
                Ok(ask) => self.submit_kept_checkout(ask, cx),
                Err(error) => {
                    if let Some(source) = &mut self.menu.worktree {
                        source.pending = None;
                    }
                    self.menu.error = Some(error.to_string());
                    cx.notify();
                }
            }
            return;
        }
        let result = (|| {
            if !self.menu_target_current() {
                return Err(crate::Error::StaleConnection);
            }
            if !self.live.status.is_connected() {
                return Err(crate::Error::NotConnected);
            }
            let target = self
                .menu
                .target
                .as_ref()
                .ok_or(crate::Error::StaleWorkspace)?;
            let snapshot = self
                .live
                .snapshot
                .as_ref()
                .ok_or(crate::Error::NoSnapshot)?;
            let (method, params) = if from_kept {
                let ask = super::workspace::Ask::of(pending, target.base_ref()?)?;
                let super::workspace::Ask::Create { branch, label, .. } = ask else {
                    return Err(crate::Error::WorktreeSelection);
                };
                let (method, mut params) = self.herdr_create_from_kept(&branch)?;
                if let Pending::Item(item) = pending
                    && item.head.is_some()
                {
                    params["base"] = item.base_ref().into();
                }
                if let Some(label) = label {
                    params["label"] = label.into();
                }
                (method, params)
            } else {
                pick_request(target, snapshot, pending)?
            };
            let boot = snapshot.boot_id.clone();
            if from_kept && let Some(target) = &mut self.menu.target {
                target.boot_id.clone_from(&boot);
            }
            self.request_checkout(&boot, method, params, pending.opens())
        })();
        match result {
            Ok(id) => {
                self.menu.creation = Some(id);
                self.menu.error = None;
                self.local_error = None;
                if let Some(source) = &mut self.menu.worktree {
                    source.superseded();
                }
                self.fence_focus_change(None);
                cx.notify();
            }
            Err(error) => {
                if let Some(source) = &mut self.menu.worktree {
                    source.pending = None;
                }
                self.menu.error = Some(error.to_string());
                cx.notify();
            }
        }
    }
}
