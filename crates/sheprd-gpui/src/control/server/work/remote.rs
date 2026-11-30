//! The remote-label boundary never impersonates a local socket caller.
use super::{Source, find, flows, mute, notes, worktrees};
use crate::{
    SheprdWindow,
    browser::{Location, Store},
    control::{
        protocol::{
            ErrorCode, Response,
            work::{WorkOp, remote::Request},
        },
        server::tabs::finished::{
            REMOTE_BUDGET, SpaceCaller, close_finished_in_space, list_in_space,
        },
    },
    core_terminals::Host,
    remote_work::Target,
};
use gpui::{Context, Window};
use sheprd_backend::{TerminalId, TerminalInfo};
use std::collections::HashMap;

impl SheprdWindow {
    #[cfg(test)]
    pub(crate) fn serve_remote_work(
        &mut self,
        target: Target<'_>,
        request: Request,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Response {
        self.serve_remote_work_with_snapshot(target, request, None, window, cx)
    }

    pub(crate) fn serve_remote_work_with_snapshot(
        &mut self,
        target: Target<'_>,
        request: Request,
        fresh: Option<&HashMap<TerminalId, TerminalInfo>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Response {
        let Target {
            scope,
            tab,
            terminal,
            workspace,
        } = target;
        if request
            .window
            .is_some_and(|id| id != window.window_handle().window_id().as_u64())
        {
            return Response::error(
                ErrorCode::WorkspaceNotFound,
                "The requested window does not hold this caller",
            );
        }
        let Some(stored) = cx.try_global::<Store>().and_then(|store| store.get(tab)) else {
            return Response::error(ErrorCode::WorkspaceNotFound, "The caller's tab is gone");
        };
        let driven = matches!(&stored.location, Some(Location::CoreTerminal { panes, observe: false, .. }) if panes.contains(terminal));
        if scope.is_local()
            || stored.scope != *scope
            || stored.workspace_id != workspace
            || !driven
            || self.core_terminals.host_of(tab) != Host::Remote(scope.clone())
            || !self.core_terminals.tab_terminals(tab).contains(&terminal)
        {
            return Response::error(
                ErrorCode::WorkspaceNotFound,
                "This window does not drive the caller's terminal on its host",
            );
        }
        let workspace = stored.workspace_id.clone();
        let Some(index) = self
            .endpoints
            .iter()
            .position(|endpoint| crate::browser::scope(endpoint) == *scope)
        else {
            return Response::error(ErrorCode::WorkspaceNotFound, "The caller's host is gone");
        };
        match request.operation {
            WorkOp::Tabs {} => {
                return list_in_space(
                    self,
                    SpaceCaller {
                        scope,
                        workspace: &workspace,
                        caller_tab: Some(tab),
                        caller_terminal: Some(terminal),
                    },
                    false,
                    REMOTE_BUDGET,
                    fresh,
                    cx,
                );
            }
            WorkOp::CloseFinishedTabs { ids, dry_run } => {
                let empty = HashMap::new();
                return close_finished_in_space(
                    self,
                    SpaceCaller {
                        scope,
                        workspace: &workspace,
                        caller_tab: Some(tab),
                        caller_terminal: Some(terminal),
                    },
                    ids,
                    dry_run,
                    REMOTE_BUDGET,
                    fresh.unwrap_or(&empty),
                    window,
                    cx,
                );
            }
            _ => {}
        }
        let source = Source::Remote {
            index,
            scope,
            workspace: &workspace,
        };
        // Resolve every operation, including reads, before accessing app data.
        let found = match find(self, source) {
            Ok(found) => found,
            Err(response) => return response,
        };
        let checkout = notes::checkout_of(&self.endpoints[index].id, &found.workspace);
        let dialog = matches!(
            &request.operation,
            WorkOp::Restore { .. }
                | WorkOp::Teleport { .. }
                | WorkOp::FanOut(_)
                | WorkOp::KeptCreate { .. }
                | WorkOp::KeptOpen {}
                | WorkOp::KeptDelete {}
        );
        if dialog && self.menu.page.is_some() {
            return Response::error(
                ErrorCode::WindowBusy,
                "Close the window's existing dialog first",
            );
        }
        match request.operation {
            WorkOp::Notes => notes::list_on(&self.endpoints[index].id, cx),
            WorkOp::Note | WorkOp::SetNote { .. } if checkout.is_none() => Response::error(
                ErrorCode::InvalidRequest,
                "Notes need a Git checkout on a branch",
            ),
            WorkOp::Note => checkout.map_or_else(
                || Response::error(ErrorCode::InvalidRequest, "Missing checkout"),
                |checkout| notes::get_at(&checkout, cx),
            ),
            WorkOp::SetNote { text } => checkout.map_or_else(
                || Response::error(ErrorCode::InvalidRequest, "Missing checkout"),
                |checkout| notes::set_at(checkout, &text, cx),
            ),
            WorkOp::MuteStatus => mute::status(self, source, cx),
            WorkOp::Mute { muted } => mute::set(self, source, muted, cx),
            WorkOp::Restore { id } => flows::restore(self, source, id, window, cx),
            WorkOp::Script { kind } => flows::script(self, source, kind, cx),
            WorkOp::Teleport { host } => flows::teleport(self, source, &host, window, cx),
            WorkOp::FanOut(request) => flows::fan_out(self, source, request, window, cx),
            WorkOp::ProjectGroups {} => Response::error(
                ErrorCode::Unsupported,
                "Project groups belong to the local desktop",
            ),
            WorkOp::KeptList {} => worktrees::list(self, source),
            WorkOp::KeptCreate { branch, backend } => worktrees::dialog(
                self,
                source,
                worktrees::Dialog::Create(branch, backend),
                window,
                cx,
            ),
            WorkOp::KeptOpen {} => {
                worktrees::dialog(self, source, worktrees::Dialog::Open, window, cx)
            }
            WorkOp::KeptDelete {} => {
                worktrees::dialog(self, source, worktrees::Dialog::Delete, window, cx)
            }
            WorkOp::Tabs {} | WorkOp::CloseFinishedTabs { .. } => unreachable!(),
        }
    }
}
