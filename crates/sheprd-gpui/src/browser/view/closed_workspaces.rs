//! Reconciling Herdr 1 workspaces that disappeared from a daemon snapshot.
//!
//! When a Herdr 1 workspace closes because its last Herdr 1 pane/tab ended
//! while driving Herdr 2 terminal tabs remain, it is promoted into an app-kept
//! workspace (or rescued non-destructively when at the workspace cap) so live
//! Herdr 2 terminals are never terminated. Explicit workspace closes, worktree
//! removals, and in-flight archive-script removals tear down as requested.

use super::{scope, store};
use crate::{
    SheprdWindow,
    browser::{Layouts, Scope, Store, store::WorkspacePromotion},
    i18n::fl,
    window::Flash,
};
use gpui::{App, Context};
use sheprd_client::{ConnectTarget, protocol::ClientShellSnapshot};
use std::{collections::HashSet, path::Path, sync::Arc, time::Instant};

/// The last snapshot and Herdr 1 session observed for an endpoint.
pub(super) struct SeenEndpoint {
    pub(super) boot: String,
    pub(super) session: Arc<sheprd_session::Session>,
    pub(super) snapshot: Arc<ClientShellSnapshot>,
    pub(super) front: Option<String>,
}

struct DisappearedEndpoint {
    scope: Scope,
    boot: String,
    target: ConnectTarget,
    is_selected: bool,
    seen_front: Option<String>,
    seen_snapshot: Arc<ClientShellSnapshot>,
    fallback_herdr: Option<String>,
    disappeared: Vec<sheprd_session::Workspace>,
    retain_projects: bool,
}

struct ArchivedHerdrCheck {
    scope: Scope,
    boot: String,
    target: ConnectTarget,
    workspace: sheprd_session::Workspace,
    cwd: String,
    label: String,
    custom: bool,
    seen_front: Option<String>,
    /// Focus state right after `workspace` disappeared, so delayed promotion
    /// restores focus only if the user has not navigated since.
    focus_at_start: Option<(u64, Option<String>, Option<String>)>,
    fallback_herdr: Option<String>,
    retain_projects: bool,
    checkout: String,
}

impl SheprdWindow {
    /// Every endpoint scope in this window targeting the exact WSL distribution
    /// and session `(distro, session)`.
    pub(crate) fn wsl_herdr_scopes(&self, distro: &str, session: &str) -> Vec<Scope> {
        self.endpoints
            .iter()
            .filter(|endpoint| {
                matches!(
                    &endpoint.connection.target,
                    ConnectTarget::Wsl {
                        distro: endpoint_distro,
                        session: endpoint_session,
                    } if endpoint_distro == distro && endpoint_session == session
                )
            })
            .map(scope)
            .collect()
    }
    pub(super) fn forget_closed_workspaces(&mut self, cx: &mut Context<Self>) {
        let mut disappeared_endpoints = Vec::new();
        let mut archiving_reconciles = Vec::new();
        for (index, endpoint) in self.endpoints.iter().enumerate() {
            let is_selected = index == self.selected_endpoint;
            let live = if is_selected {
                &self.live
            } else {
                &endpoint.live
            };
            let Some(snapshot) = live.snapshot.as_ref().cloned() else {
                continue;
            };
            let scope = scope(endpoint);
            let Some(current) = live.session() else {
                continue;
            };
            let current_front = is_selected
                .then(|| self.herdr_workspace_in_front().map(str::to_owned))
                .flatten();
            if let Some(seen) = self.browser.workspaces.get_mut(&scope)
                && Arc::ptr_eq(&seen.session, &current)
            {
                if is_selected && seen.front != current_front {
                    seen.front = current_front;
                }
                continue;
            }
            let previous = self.browser.workspaces.insert(
                scope.clone(),
                SeenEndpoint {
                    boot: snapshot.boot_id.clone(),
                    session: current.clone(),
                    snapshot: snapshot.clone(),
                    front: current_front,
                },
            );
            let Some(SeenEndpoint {
                session: seen,
                snapshot: seen_snapshot,
                front: seen_front,
                ..
            }) = previous.filter(|seen| seen.boot == snapshot.boot_id)
            else {
                if store(cx).is_some_and(|store| store.has_archiving_herdr(&scope)) {
                    archiving_reconciles.push((scope, snapshot, None));
                }
                continue;
            };
            if store(cx).is_some_and(|store| store.has_archiving_herdr(&scope)) {
                archiving_reconciles.push((
                    scope.clone(),
                    snapshot.clone(),
                    Some(seen_snapshot.clone()),
                ));
            }
            let live_ids: HashSet<&str> = current
                .workspaces
                .iter()
                .map(|row| row.id.as_str())
                .collect();
            let disappeared: Vec<_> = seen
                .workspaces
                .iter()
                .filter(|row| !live_ids.contains(row.id.as_str()))
                .cloned()
                .collect();
            if !disappeared.is_empty() {
                let retain_projects = endpoint.id == crate::endpoint::LOCAL
                    && !endpoint.connection.target.is_remote();
                let fallback_herdr = snapshot
                    .focused_workspace_id
                    .as_deref()
                    .filter(|id| live_ids.contains(*id))
                    .or_else(|| {
                        snapshot
                            .workspaces
                            .first()
                            .map(|workspace| workspace.workspace_id.as_str())
                    })
                    .map(str::to_owned);
                disappeared_endpoints.push(DisappearedEndpoint {
                    scope,
                    boot: snapshot.boot_id.clone(),
                    target: endpoint.connection.target.clone(),
                    is_selected,
                    seen_front,
                    seen_snapshot,
                    fallback_herdr,
                    disappeared,
                    retain_projects,
                });
            }
        }
        let scopes: HashSet<Scope> = self.endpoints.iter().map(scope).collect();
        self.browser
            .workspaces
            .retain(|scope, _| scopes.contains(scope));

        for (scope, snapshot, seen_snapshot) in archiving_reconciles {
            let current_workspaces: HashSet<&str> = snapshot
                .workspaces
                .iter()
                .map(|workspace| workspace.workspace_id.as_str())
                .collect();
            let current_tabs: HashSet<&str> = snapshot
                .tabs
                .iter()
                .map(|tab| tab.tab_id.as_str())
                .collect();
            let previous_tabs: HashSet<&str> = seen_snapshot
                .iter()
                .flat_map(|seen| seen.tabs.iter().map(|tab| tab.tab_id.as_str()))
                .collect();
            Store::update(cx, |store| {
                store.reconcile_archiving_herdr(
                    &scope,
                    &snapshot.boot_id,
                    &previous_tabs,
                    &current_workspaces,
                    &current_tabs,
                );
            });
        }

        let mut changed = false;
        let mut promotion_full = false;
        let now = Instant::now();
        for batch in disappeared_endpoints {
            let (batch_changed, batch_full) = self.apply_disappeared_workspaces(batch, now, cx);
            changed |= batch_changed;
            promotion_full |= batch_full;
        }
        if promotion_full {
            self.show_flash(Flash::warning(fl!("core-workspaces-too-many")), cx);
            changed = true;
        }
        if changed {
            cx.notify();
        }
    }

    fn apply_disappeared_workspaces(
        &mut self,
        batch: DisappearedEndpoint,
        now: Instant,
        cx: &mut Context<Self>,
    ) -> (bool, bool) {
        let scope = batch.scope;
        let boot = batch.boot;
        let mut changed = false;
        let mut promotion_full = false;
        let mut promoted: Vec<(String, String)> = Vec::new();
        let mut rescued: Vec<(String, String, bool)> = Vec::new();
        let mut closed: Vec<sheprd_session::Workspace> = Vec::new();

        for workspace in batch.disappeared {
            let id = &workspace.id;
            let already = store(cx)
                .and_then(|store| store.promoted_workspace(&scope, id, now))
                .map(|(target, is_new_kept)| (target.to_owned(), is_new_kept));
            if let Some((target, is_new_kept)) = already {
                if is_new_kept {
                    promoted.push((id.clone(), target));
                } else {
                    let kept = store(cx)
                        .is_some_and(|store| store.kept_workspace(&scope, &target).is_some());
                    rescued.push((id.clone(), target, kept));
                }
                continue;
            }
            let has_core_tabs =
                store(cx).is_some_and(|store| store.has_driven_core_tabs(&scope, id));
            if has_core_tabs {
                let explicitly_closing = store(cx).is_some_and(|store| {
                    store.is_explicitly_closing_herdr_workspace(&scope, id, now)
                });
                if !explicitly_closing {
                    let archive_checkout = store(cx).and_then(|store| {
                        store
                            .archiving_herdr_checkout(&scope, &boot, id)
                            .map(str::to_owned)
                    });
                    let cwd = self.seen_workspace_cwd(&batch.seen_snapshot, &scope, &workspace, cx);
                    let (label, custom) = promoted_label(&workspace, &cwd);
                    if let Some(checkout) = archive_checkout {
                        let focus_at_start = (batch.is_selected
                            && batch.seen_front.as_deref() == Some(workspace.id.as_str()))
                        .then(|| {
                            (
                                self.selection_epoch,
                                self.kept_in_front().map(str::to_owned),
                                self.herdr_workspace_in_front().map(str::to_owned),
                            )
                        });
                        self.verify_archived_herdr_workspace(
                            ArchivedHerdrCheck {
                                scope: scope.clone(),
                                boot: boot.clone(),
                                target: batch.target.clone(),
                                workspace,
                                cwd,
                                label,
                                custom,
                                seen_front: batch.seen_front.clone(),
                                focus_at_start,
                                fallback_herdr: batch.fallback_herdr.clone(),
                                retain_projects: batch.retain_projects,
                                checkout,
                            },
                            cx,
                        );
                        continue;
                    }
                    let outcome = Store::update(cx, |store| {
                        store.promote_or_rescue_workspace(
                            &scope,
                            id,
                            &label,
                            &cwd,
                            custom,
                            batch.fallback_herdr.as_deref(),
                        )
                    });
                    match outcome {
                        Some(WorkspacePromotion::Promoted(kept_id)) => {
                            promoted.push((id.clone(), kept_id));
                            continue;
                        }
                        Some(WorkspacePromotion::Rescued { target, kept }) => {
                            promotion_full = true;
                            rescued.push((id.clone(), target, kept));
                            continue;
                        }
                        Some(WorkspacePromotion::PreservedAtLimit) => {
                            promotion_full = true;
                            changed = true;
                            continue;
                        }
                        None => {}
                    }
                }
            }
            closed.push(workspace);
        }

        if !promoted.is_empty() || !rescued.is_empty() {
            self.migrate_promoted_workspaces(
                &scope,
                batch.is_selected,
                batch.seen_front.as_deref(),
                &promoted,
                &rescued,
                cx,
            );
            changed = true;
        }
        if closed.is_empty() {
            return (changed, promotion_full);
        }
        changed |=
            self.teardown_closed_workspaces(&scope, &boot, batch.retain_projects, &closed, cx);
        (changed, promotion_full)
    }

    /// Verifies off the UI thread whether an archive-script removal actually
    /// removed its checkout before tearing down surviving Herdr 2 tabs. A
    /// failed or cancelled archive leaves its checkout on disk, so exiting its
    /// last Herdr 1 shell promotes the workspace instead of killing terminals.
    fn verify_archived_herdr_workspace(
        &mut self,
        check: ArchivedHerdrCheck,
        cx: &mut Context<Self>,
    ) {
        let target = check.target.clone();
        let checkout = check.checkout.clone();
        let removed = cx
            .background_executor()
            .spawn(async move { crate::worktree_scripts::checkout_removed(&target, &checkout) });
        cx.spawn(async move |this, cx| {
            let removed = removed.await;
            let _ = this.update(cx, |this, cx| {
                this.finish_archived_herdr_workspace(check, removed, cx);
            });
        })
        .detach();
    }

    fn finish_archived_herdr_workspace(
        &mut self,
        check: ArchivedHerdrCheck,
        removed: bool,
        cx: &mut Context<Self>,
    ) {
        let now = Instant::now();
        let id = check.workspace.id.clone();
        Store::update(cx, |store| {
            store.unmark_archiving_herdr_workspace(&check.scope, &check.boot, &id);
        });
        let is_selected = self
            .endpoints
            .get(self.selected_endpoint)
            .is_some_and(|endpoint| scope(endpoint) == check.scope);
        let restore_front = check
            .focus_at_start
            .as_ref()
            .filter(|(epoch, kept_front, herdr_front)| {
                is_selected
                    && self.selection_epoch == *epoch
                    && self.pending_navigation.is_none()
                    && self.kept_in_front() == kept_front.as_deref()
                    && self.herdr_workspace_in_front() == herdr_front.as_deref()
            })
            .and(check.seen_front.as_deref());
        // If the user already navigated away while this check ran, drop the
        // deferred front watch so follow_removed_front does not later jump to
        // the old workspace's sidebar neighbour.
        if check.focus_at_start.is_some() && restore_front.is_none() {
            self.front_watch
                .forget_workspace(self.selected_endpoint, &id);
        }
        let already = store(cx)
            .and_then(|store| store.promoted_workspace(&check.scope, &id, now))
            .map(|(target, is_new_kept)| (target.to_owned(), is_new_kept));
        if let Some((target, is_new_kept)) = already {
            let (promoted, rescued) = if is_new_kept {
                (vec![(id, target)], Vec::new())
            } else {
                let kept = store(cx)
                    .is_some_and(|store| store.kept_workspace(&check.scope, &target).is_some());
                (Vec::new(), vec![(id, target, kept)])
            };
            self.migrate_promoted_workspaces(
                &check.scope,
                is_selected,
                restore_front,
                &promoted,
                &rescued,
                cx,
            );
            cx.notify();
            return;
        }
        if !removed && store(cx).is_some_and(|store| store.has_driven_core_tabs(&check.scope, &id))
        {
            let outcome = Store::update(cx, |store| {
                store.promote_or_rescue_workspace(
                    &check.scope,
                    &id,
                    &check.label,
                    &check.cwd,
                    check.custom,
                    check.fallback_herdr.as_deref(),
                )
            });
            match outcome {
                Some(WorkspacePromotion::Promoted(kept_id)) => {
                    self.migrate_promoted_workspaces(
                        &check.scope,
                        is_selected,
                        restore_front,
                        &[(id, kept_id)],
                        &[],
                        cx,
                    );
                    cx.notify();
                    return;
                }
                Some(WorkspacePromotion::Rescued { target, kept }) => {
                    self.migrate_promoted_workspaces(
                        &check.scope,
                        is_selected,
                        restore_front,
                        &[],
                        &[(id, target, kept)],
                        cx,
                    );
                    self.show_flash(Flash::warning(fl!("core-workspaces-too-many")), cx);
                    cx.notify();
                    return;
                }
                Some(WorkspacePromotion::PreservedAtLimit) => {
                    self.show_flash(Flash::warning(fl!("core-workspaces-too-many")), cx);
                    cx.notify();
                    return;
                }
                None => {}
            }
        }
        if removed {
            Store::update(cx, |store| {
                store.mark_closing_herdr_workspaces(&check.scope, std::slice::from_ref(&id));
            });
        }
        if self.teardown_closed_workspaces(
            &check.scope,
            &check.boot,
            check.retain_projects,
            std::slice::from_ref(&check.workspace),
            cx,
        ) {
            cx.notify();
        }
    }

    fn teardown_closed_workspaces(
        &mut self,
        scope: &Scope,
        boot: &str,
        retain_projects: bool,
        closed: &[sheprd_session::Workspace],
        cx: &mut Context<Self>,
    ) -> bool {
        let mut changed = false;
        let closed_ids: Vec<String> = closed
            .iter()
            .map(|workspace| workspace.id.clone())
            .collect();
        self.browser
            .layouts
            .retain(|(saved, workspace), _| saved != scope || !closed_ids.contains(workspace));
        self.browser.hidden.forget_workspaces(scope, &closed_ids);
        Layouts::forget_workspaces(cx, scope, &closed_ids);
        if store(cx).is_some_and(|store| store.has_archiving_herdr(scope)) {
            Store::update(cx, |store| {
                for id in &closed_ids {
                    store.unmark_archiving_herdr_workspace(scope, boot, id);
                }
            });
        }
        if retain_projects && closed.iter().any(|workspace| !workspace.tabs.is_empty()) {
            let pr_view = self
                .endpoints
                .iter()
                .position(|host| crate::browser::scope(host) == *scope)
                .and_then(|index| self.endpoint_pr_view(index));
            let remembered: Vec<_> = closed
                .iter()
                .filter(|workspace| !workspace.tabs.is_empty())
                .map(|workspace| {
                    let pr = pr_view
                        .as_ref()
                        .and_then(|view| self.cached_workspace_pr(view, workspace))
                        .map(|pr| crate::pull_request::SavedPullRequest::from_pr(&pr));
                    (workspace, pr)
                })
                .collect();
            Store::update(cx, |store| {
                for (workspace, pr) in remembered {
                    store.remember_closed_project(scope, boot, workspace, pr);
                }
            });
            changed = true;
        }
        if store(cx).is_some_and(|store| store.has_workspaces(scope, &closed_ids)) {
            Store::update(cx, |store| store.forget_workspaces(scope, &closed_ids));
            changed = true;
        }
        changed
    }

    fn migrate_promoted_workspaces(
        &mut self,
        scope: &Scope,
        is_selected: bool,
        seen_front: Option<&str>,
        promoted: &[(String, String)],
        rescued: &[(String, String, bool)],
        cx: &mut Context<Self>,
    ) {
        for (old_id, kept_id) in promoted {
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
                run.retarget_workspace(scope, old_id, kept_id);
            }
            self.browser
                .hidden
                .promote_workspace(scope, old_id, kept_id);
            Layouts::move_workspace(cx, scope, old_id, kept_id);
        }
        for (old_id, target, _) in rescued {
            let old_key = (scope.clone(), old_id.clone());
            self.browser.layouts.remove(&old_key);
            self.browser.saved.remove(&old_key);
            if self.browser.restored.as_ref() == Some(&old_key) {
                self.browser.restored = None;
            }
            if let Some(run) = &mut self.browser.closing {
                run.retarget_workspace(scope, old_id, target);
            }
            self.browser
                .hidden
                .forget_workspaces(scope, std::slice::from_ref(old_id));
            Layouts::forget_workspaces(cx, scope, std::slice::from_ref(old_id));
        }
        self.refresh_core_session(cx);
        if is_selected && let Some(front) = seen_front {
            let promoted_target = promoted
                .iter()
                .find(|(old, _)| old == front)
                .map(|(_, kept_id)| (kept_id.as_str(), true))
                .or_else(|| {
                    rescued
                        .iter()
                        .find(|(old, _, _)| old == front)
                        .map(|(_, target, kept)| (target.as_str(), *kept))
                });
            if let Some((target, kept)) = promoted_target {
                self.front_watch
                    .retarget_workspace(self.selected_endpoint, front, target);
                if kept
                    && self.focus_kept_workspace(target, cx)
                    && let Some(seen) = self.browser.workspaces.get_mut(scope)
                {
                    seen.front = None;
                }
            }
        }
    }

    fn seen_workspace_cwd(
        &self,
        snapshot: &ClientShellSnapshot,
        scope: &Scope,
        workspace: &sheprd_session::Workspace,
        cx: &App,
    ) -> String {
        if !workspace.cwd.is_empty() {
            return workspace.cwd.clone();
        }
        if let Some(cwd) = snapshot
            .panes
            .iter()
            .filter(|pane| pane.workspace_id == workspace.id)
            .find_map(|pane| pane.cwd.as_deref().or(pane.foreground_cwd.as_deref()))
            .filter(|cwd| !cwd.is_empty())
        {
            return cwd.to_owned();
        }
        store(cx)
            .and_then(|store| self.core_workspace_cwd(store, scope, &workspace.id))
            .map(str::to_owned)
            .unwrap_or_default()
    }
}

/// Name and custom-label flag for a kept workspace promoted from a closing
/// Herdr 1 workspace.
fn promoted_label(workspace: &sheprd_session::Workspace, cwd: &str) -> (String, bool) {
    if !workspace.label.trim().is_empty() {
        return (workspace.label.clone(), workspace.custom_label);
    }
    let folder = (!cwd.is_empty()).then(|| Path::new(cwd));
    crate::core_terminals::kept_label(None, folder)
}
