use super::*;

/// The popover of a second workspace on the main checkout says it is not a
/// linked worktree and offers the new worktree dialog; a linked worktree's
/// popover says nothing of the kind.
#[gpui::test]
fn a_shared_checkouts_popover_explains_it_and_offers_a_worktree(cx: &mut gpui::TestAppContext) {
    let (view, cx) = cx.add_window_view(|window, cx| {
        crate::bind_keys(cx);
        let mut view = fixture_window(window, cx);
        let mut local = snapshot(7);
        let mut duplicate = local.workspaces[3].clone();
        duplicate.workspace_id = "w7".into();
        duplicate.label = "agent-launcher-fix".into();
        duplicate.focused = false;
        local.workspaces.push(duplicate);
        view.live.snapshot = Some(Arc::new(local));
        view.live.status = crate::state::ConnectionStatus::Connected;
        view
    });
    cx.simulate_resize(size(px(800.), px(900.)));
    for (id, shared) in [("w7", true), ("w4", false)] {
        cx.update(|window, cx| {
            view.update(cx, |view, cx| {
                view.dismiss_menu(window, cx);
                view.open_workspace_menu(id, point(px(20.), px(100.)), window, cx);
            });
            full_draw(window, cx).clear(cx);
        });
        assert_eq!(
            cx.debug_bounds("workspace-menu-shared-checkout").is_some(),
            shared,
            "{id}"
        );
        assert_eq!(
            cx.debug_bounds("workspace-menu-shared-checkout-fix")
                .is_some(),
            shared,
            "{id}"
        );
    }
}
