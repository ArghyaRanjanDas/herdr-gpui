use super::*;
use sheprd_backend::WorktreeBackend as Backend;

#[gpui::test]
fn worktree_backend_clicks_are_scoped_to_the_dialog(cx: &mut gpui::TestAppContext) {
    let (view, cx) = cx.add_window_view(sidebar::layout_tests::fixture_window);
    cx.simulate_resize(gpui::size(gpui::px(900.), gpui::px(700.)));
    cx.update(|_, cx| view.update(cx, |view, _| view.config.features.acp_chats = true));
    open_dialog(&view, cx, false, Tab::New);
    let selected = |cx: &mut VisualTestContext| cx.update(|_, cx| view.read(cx).worktree_backend());
    assert_eq!(selected(cx), Backend::HERDR);
    for (choice, selector) in [
        (Backend::CORE, "worktree-backend-Herdr 2"),
        (Backend::T3, "worktree-backend-T3 Code"),
        (Backend::TMUX, "worktree-backend-tmux"),
        (Backend::HERDR, "worktree-backend-Herdr 1"),
    ] {
        let tile = cx.debug_bounds(selector).unwrap();
        cx.simulate_click(tile.center(), gpui::Modifiers::none());
        draw(cx);
        let expected = if choice == Backend::TMUX && !cfg!(feature = "tmux") {
            Backend::T3
        } else {
            choice
        };
        assert_eq!(selected(cx), expected);
    }
    let core = cx.debug_bounds("worktree-backend-Herdr 2").unwrap();
    cx.simulate_click(core.center(), gpui::Modifiers::none());
    open_dialog(&view, cx, false, Tab::New);
    assert_eq!(selected(cx), Backend::HERDR);
}

#[gpui::test]
fn worktree_backend_only_uses_daemon_paths_on_the_verified_host(cx: &mut gpui::TestAppContext) {
    let (view, cx) = cx.add_window_view(sidebar::layout_tests::fixture_window);
    open_dialog(&view, cx, false, Tab::New);
    cx.update(|_, cx| {
        view.update(cx, |view, _| {
            assert_eq!(
                view.creation_checkout().unwrap(),
                sidebar::layout_tests::REPO_KEY.trim_end_matches("/.git")
            );
            view.live.local_daemon_peer = false;
            assert!(view.creation_checkout().is_err());
        })
    });
}
