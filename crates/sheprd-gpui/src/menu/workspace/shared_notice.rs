//! The popover's notice for a workspace on a shared main checkout: what that
//! means, and a way out, the new worktree dialog, so the work gets a folder
//! of its own. The sidebar marks the same rows with a pill.

// i18n: migrated
use crate::i18n::fl;
use crate::{
    SheprdWindow,
    menu::{WorkspaceAction, WorkspaceMenuAction, accent},
    shared_checkout::{SharedCheckouts, Sharing},
};
use gpui::{prelude::*, *};

impl SheprdWindow {
    /// How the popover's workspace shares its checkout, and the name of the
    /// workspace it shares it with.
    fn workspace_sharing(&self) -> Option<(Sharing, String)> {
        let target = self.menu.target.as_ref()?;
        let sessions = self.sessions(self.selected_endpoint);
        sessions.each().find_map(|session| {
            let workspaces = &session.workspaces;
            let index = workspaces.iter().position(|workspace| {
                workspace.id == target.id && workspace.keeper == target.keeper
            })?;
            let shared = SharedCheckouts::of(workspaces);
            let sharing = shared.sharing(index)?;
            let partner = &workspaces[shared.partner(index)?];
            Some((
                sharing,
                crate::sidebar::workspace_label(partner, false).to_owned(),
            ))
        })
    }

    /// The notice under the popover's header, when its workspace shares its
    /// main checkout with another one.
    pub(in crate::menu) fn render_shared_checkout_notice(
        &self,
        items: &[(WorkspaceMenuAction, super::popover::Label)],
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let (sharing, partner) = self.workspace_sharing()?;
        let theme = &self.theme;
        let warning = theme.ink(theme.palette[3]);
        let contended = sharing == Sharing::Contended;
        let new_worktree = WorkspaceMenuAction::Dialog(WorkspaceAction::NewWorktree);
        let offered = items.iter().any(|(action, _)| *action == new_worktree);
        let text = match sharing {
            Sharing::Quiet => fl!(
                "worktree-popover-shared-checkout",
                workspace = partner.as_str()
            ),
            Sharing::Contended => fl!(
                "worktree-popover-shared-checkout-contended",
                workspace = partner.as_str()
            ),
        };
        let ink = accent(theme);
        Some(
            div()
                .debug_selector(|| "workspace-menu-shared-checkout".into())
                .mx(px(2.))
                .mb(px(6.))
                .px(px(8.))
                .py(px(6.))
                .rounded(px(crate::config::corners::CONTROL))
                .bg(if contended {
                    rgba((warning << 8) | 0x24)
                } else {
                    rgb(theme.surface).blend(rgba((theme.foreground << 8) | 0x0f))
                })
                .flex()
                .flex_col()
                .gap(px(6.))
                .text_size(px(self.config.ui.size * 0.9))
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(if contended { warning } else { theme.foreground }))
                        .child(fl!("worktree-popover-shared-checkout-title")),
                )
                .child(
                    div()
                        .whitespace_normal()
                        .text_color(rgb(theme.muted))
                        .child(text),
                )
                .when(offered, |notice| {
                    notice.child(
                        div()
                            .id("workspace-menu-shared-checkout-fix")
                            .debug_selector(|| "workspace-menu-shared-checkout-fix".into())
                            .role(Role::Button)
                            .aria_label(fl!("worktree-popover-shared-checkout-fix"))
                            .self_start()
                            .px(px(8.))
                            .py(px(3.))
                            .rounded(px(crate::config::corners::CONTROL))
                            .bg(Rgba { a: 0.16, ..ink })
                            .text_color(ink)
                            .cursor_pointer()
                            .hover(move |button| button.bg(Rgba { a: 0.26, ..ink }))
                            .child(fl!("worktree-popover-shared-checkout-fix"))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                cx.stop_propagation();
                                this.activate_workspace_menu(new_worktree, window, cx);
                            })),
                    )
                }),
        )
    }
}
