//! A later workspace on a repository's main checkout, such as one made with
//! `herdr workspace create` in it, is listed under the first one there, before
//! the repository's linked worktrees, and folds with them.

use super::*;
use crate::sidebar::workspaces::{visible_workspace_entries, visible_workspace_rows};

fn worktree(key: &str, linked: bool) -> Option<sheprd_session::Worktree> {
    Some(sheprd_session::Worktree {
        key: key.into(),
        label: "repo".into(),
        linked,
    })
}

fn workspaces() -> Vec<sheprd_session::Workspace> {
    let mut workspaces = crate::session_model::of_snapshot(&layout_tests::snapshot(6)).workspaces;
    for workspace in &mut workspaces {
        workspace.worktree = None;
        workspace.cwd = "/elsewhere".into();
    }
    workspaces[0].cwd = "/code/repo".into();
    workspaces[0].worktree = worktree("/code/repo/.git", false);
    workspaces[2].cwd = "/code/repo".into();
    workspaces[2].worktree = worktree("/code/repo/.git", false);
    workspaces[3].cwd = "/trees/a".into();
    workspaces[3].worktree = worktree("/code/repo/.git", true);
    workspaces
}

#[test]
fn a_later_workspace_on_the_main_checkout_nests_before_linked_worktrees() {
    let mut workspaces = workspaces();
    assert_eq!(
        workspace_entries(&workspaces),
        vec![
            (0, false),
            (2, true),
            (3, true),
            (1, false),
            (4, false),
            (5, false)
        ]
    );
    let collapsed = std::collections::HashSet::from(["/code/repo/.git".to_owned()]);
    let folded = visible_workspace_entries(&workspaces, &collapsed, &Default::default());
    assert_eq!(
        folded.iter().map(|entry| entry.0).collect::<Vec<_>>(),
        [0, 1, 4, 5],
        "folding the repository hides both"
    );
    // With no linked worktree open, the shared checkout alone forms the group.
    workspaces[3].worktree = None;
    assert_eq!(
        &workspace_entries(&workspaces)[..2],
        [(0, false), (2, true)]
    );
    // A label stays the workspace's own, not its branch.
    assert_eq!(workspace_label(&workspaces[2], true), workspaces[2].label);
}

#[test]
fn a_hub_childs_shared_checkout_nests_under_it() {
    let mut workspaces = workspaces();
    workspaces[1].cwd = "/code".into();
    workspaces[4].cwd = "/code/other".into();
    let roots = crate::config::WorkspaceGroups::from(vec!["/code".to_owned()]);
    let rows: Vec<_> = visible_workspace_rows(&workspaces, &Default::default(), &roots)
        .into_iter()
        .map(|(index, depth, _)| (index, depth))
        .collect();
    assert_eq!(
        rows,
        [(1, 0), (0, 1), (2, 2), (3, 2), (4, 1), (5, 0)],
        "the hub lists the checkout once, with its later workspace under it"
    );
}
