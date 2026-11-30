use super::*;

/// A folder hub's repository child keeps its linked worktrees a step under
/// it: their guide hangs from the child's label, and the hub's own trunk
/// passes them on to the child's next sibling.
#[gpui::test]
fn a_hub_childs_worktrees_nest_under_it(cx: &mut gpui::TestAppContext) {
    let root = if cfg!(windows) {
        "C:/fixture"
    } else {
        "/fixture"
    };
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut view = fixture_window(window, cx);
        let mut snapshot = snapshot(7);
        // w0 is the hub; w3 (with linked worktrees w4 and w5) and w6 are its
        // Git projects.
        snapshot.workspaces[0].new_workspace_cwd = root.into();
        snapshot.workspaces[6].new_workspace_cwd = format!("{root}/zz");
        view.live.snapshot = Some(Arc::new(snapshot));
        view.live.status = crate::state::ConnectionStatus::Connected;
        view.live.supports_surface = true;
        view.endpoints[0].live = view.live.clone();
        view.sidebar_width = Some(320.);
        view
    });
    cx.simulate_resize(size(px(800.), px(900.)));
    cx.run_until_parked();
    cx.update(|window, cx| full_draw(window, cx).clear(cx));
    let parent = cx.debug_bounds("column-agent-launcher").unwrap();
    let child = cx.debug_bounds("column-sidebar-child").unwrap();
    let guide = cx.debug_bounds("tree-sidebar-child").unwrap();
    let hub_guide = cx.debug_bounds("tree-agent-launcher").unwrap();
    assert!(child.left() > parent.left(), "{child:?} under {parent:?}");
    assert_eq!(guide.left(), parent.left());
    let pass = cx.debug_bounds("trunk-pass-local-w4").unwrap();
    assert_eq!(pass.left(), hub_guide.left());
    // The last depth-1 child ends the hub's trunk, so nothing passes it on.
    view.update(cx, |view, cx| {
        let snapshot = Arc::make_mut(view.live.snapshot.as_mut().unwrap());
        snapshot.workspaces[6].new_workspace_cwd = "/tmp".into();
        view.endpoints[0].live = view.live.clone();
        cx.notify();
    });
    cx.update(|window, cx| full_draw(window, cx).clear(cx));
    assert!(cx.debug_bounds("trunk-pass-local-w4").is_none());
}
