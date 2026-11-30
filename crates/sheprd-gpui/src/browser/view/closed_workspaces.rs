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
use sheprd_client::protocol::ClientShellSnapshot;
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
    is_selected: bool,
    seen_front: Option<String>,
    seen_snapshot: Arc<ClientShellSnapshot>,
    fallback_herdr: Option<String>,
    disappeared: Vec<sheprd_session::Workspace>,
    retain_projects: bool,
}

impl SheprdWindow {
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
            let should_promote = store(cx).is_some_and(|store| {
                !store.is_closing_herdr_workspace(&scope, &boot, id, now)
                    && store.has_driven_core_tabs(&scope, id)
            });
            if should_promote {
                let cwd = self.seen_workspace_cwd(&batch.seen_snapshot, &scope, &workspace, cx);
                let (label, custom) = promoted_label(&workspace, &cwd);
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
        let closed_ids: Vec<String> = closed
            .iter()
            .map(|workspace| workspace.id.clone())
            .collect();
        self.browser
            .layouts
            .retain(|(saved, workspace), _| saved != &scope || !closed_ids.contains(workspace));
        self.browser.hidden.forget_workspaces(&scope, &closed_ids);
        Layouts::forget_workspaces(cx, &scope, &closed_ids);
        if batch.retain_projects && closed.iter().any(|workspace| !workspace.tabs.is_empty()) {
            Store::update(cx, |store| {
                for workspace in closed.iter().filter(|workspace| !workspace.tabs.is_empty()) {
                    store.remember_closed_project(&scope, &boot, workspace);
                }
            });
            changed = true;
        }
        if store(cx).is_some_and(|store| store.has_workspaces(&scope, &closed_ids)) {
            Store::update(cx, |store| store.forget_workspaces(&scope, &closed_ids));
            changed = true;
        }
        (changed, promotion_full)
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
