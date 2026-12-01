use super::*;

#[gpui::test]
fn a_hubs_context_menu_folds_the_same_children_as_its_chevron(cx: &mut gpui::TestAppContext) {
    let (view, cx) = cx.add_window_view(sidebar::layout_tests::fixture_window);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            let mut snapshot = sidebar::layout_tests::snapshot(7);
            snapshot.workspaces[3].new_workspace_cwd = "/hub".into();
            snapshot.workspaces[0].new_workspace_cwd = "/hub/project".into();
            view.config.sidebar_style.workspace_groups = vec!["/hub".into()].into();
            view.live.snapshot = Some(snapshot.into());
            view.live.status = crate::state::ConnectionStatus::Connected;
            for collapsed in [true, false] {
                view.open_workspace_menu("w3", Default::default(), window, cx);
                assert_eq!(
                    view.menu.target.as_ref().unwrap().fold_key.as_deref(),
                    Some("folder:/hub")
                );
                view.toggle_selected_group(cx);
                assert_eq!(
                    view.collapsed_repos_for_selection().contains("folder:/hub"),
                    collapsed
                );
                assert!(
                    !view
                        .collapsed_repos_for_selection()
                        .contains(sidebar::layout_tests::REPO_KEY)
                );
            }
        });
    });
}

/// A later workspace on the same main checkout nests under the first, so
/// only the first one's menu folds the repository, as a linked worktree's
/// does not.
#[gpui::test]
fn only_the_first_main_checkout_menu_folds_the_shared_repository(cx: &mut gpui::TestAppContext) {
    let (view, cx) = cx.add_window_view(sidebar::layout_tests::fixture_window);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            let mut snapshot = sidebar::layout_tests::snapshot(7);
            let mut duplicate = snapshot.workspaces[3].clone();
            duplicate.workspace_id = "w7".into();
            snapshot.workspaces.push(duplicate);
            view.live.snapshot = Some(snapshot.into());
            view.live.status = crate::state::ConnectionStatus::Connected;
            for (id, fold) in [("w3", Some(sidebar::layout_tests::REPO_KEY)), ("w7", None)] {
                view.open_workspace_menu(id, Default::default(), window, cx);
                assert_eq!(view.menu.target.as_ref().unwrap().fold_key.as_deref(), fold);
                view.dismiss_menu(window, cx);
            }
        });
    });
}
