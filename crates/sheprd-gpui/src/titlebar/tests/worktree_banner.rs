use super::*;

#[gpui::test]
fn hiding_the_worktree_banner_removes_its_row(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(header_window);
    assert_eq!(
        view.read_with(cx, |view, _| view.render_worktree_banner().is_some()),
        env!("HERDR_BUILD_WORKTREE") == "1"
    );
    view.update(cx, |view, _| {
        view.config.status_bar.worktree_banner = false;
    });
    assert!(view.read_with(cx, |view, _| view.render_worktree_banner().is_none()));
}
