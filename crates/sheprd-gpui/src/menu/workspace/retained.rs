use super::{Page, WorkspaceTarget};
use crate::SheprdWindow;
use gpui::{prelude::*, *};

impl SheprdWindow {
    /// Opens the minimal menu for a project row retained after tab closure.
    pub(crate) fn open_closed_project_menu(
        &mut self,
        endpoint: &str,
        id: &str,
        anchor: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.menu.page.is_some() {
            return;
        }
        let project = self
            .endpoints
            .iter()
            .find(|host| host.id == endpoint)
            .and_then(|host| {
                let scope = crate::browser::scope(host);
                cx.try_global::<crate::browser::Store>()
                    .and_then(|store| store.closed_project(&scope, id))
                    .cloned()
            });
        let Some(project) = project else {
            return;
        };
        if !self.select_endpoint(endpoint, cx) {
            return;
        }
        self.hover = None;
        self.hover_menu = None;
        self.menu.reset();
        self.menu.endpoint_target = (
            self.selection_epoch,
            self.endpoints[self.selected_endpoint].generation,
        );
        let worktree = project
            .worktree
            .map(|tree| sheprd_client::protocol::ClientShellWorktree {
                key: tree.key,
                label: tree.label,
                is_linked_worktree: tree.linked,
            });
        self.menu.target = Some(WorkspaceTarget {
            fold_key: self.sidebar_fold_key(id, cx),
            ..WorkspaceTarget::retained(
                project.id,
                project.label,
                project.cwd,
                project.branch,
                worktree,
                project.pr,
            )
        });
        self.menu.anchor = anchor;
        self.menu.page = Some(Page::Workspace);
        self.menu.opening_right_click = true;
        self.refresh_workspace_pr();
        self.discard_composition(cx);
        window.focus(&self.menu.focus, cx);
        cx.notify();
    }
}
