use super::*;

#[test]
fn hierarchy_uses_git_metadata_and_emits_each_workspace_once() {
    let mut workspaces = crate::session_model::of_snapshot(&layout_tests::snapshot(7)).workspaces;
    for workspace in &mut workspaces {
        workspace.worktree = None;
        workspace.label = "same label".into();
        workspace.branch = Some("main".into());
    }
    for (index, key, linked) in [
        (0, "/repo/.git", true),
        (2, "/repo/.git", false),
        (3, "/orphan/.git", true),
        (4, "/repo/.git", true),
        (5, "/other/.git", false),
        (6, "/orphan/.git", true),
    ] {
        workspaces[index].worktree = Some(sheprd_session::Worktree {
            key: key.into(),
            label: "same repo name".into(),
            linked,
        });
    }
    workspaces[2].branch = Some("develop".into());
    assert_eq!(
        workspace_entries(&workspaces),
        vec![
            (2, false),
            (0, true),
            (4, true),
            (1, false),
            (3, false),
            (5, false),
            (6, false),
        ]
    );
    workspaces[2].worktree = None;
    assert_eq!(
        workspace_entries(&workspaces),
        (0..7).map(|i| (i, false)).collect::<Vec<_>>()
    );
    assert!(workspace_entries(&[]).is_empty());
}

fn worktree(key: &str, linked: bool) -> Option<sheprd_session::Worktree> {
    Some(sheprd_session::Worktree {
        key: key.into(),
        label: "repo".into(),
        linked,
    })
}

/// Like the TUI, every checkout that is not a linked worktree is a parent:
/// two plain checkouts of one repository never nest, and only a linked
/// worktree turns a repository into a group.
#[test]
fn every_plain_checkout_is_a_parent_and_only_linked_worktrees_form_groups() {
    let mut workspaces = crate::session_model::of_snapshot(&layout_tests::snapshot(6)).workspaces;
    for workspace in &mut workspaces {
        workspace.worktree = None;
    }
    workspaces[0].worktree = worktree("/repo/.git", false);
    workspaces[2].worktree = worktree("/repo/.git", false);
    workspaces[4].worktree = worktree("/repo/.git", false);
    let flat: Vec<_> = (0..6).map(|i| (i, false)).collect();
    assert_eq!(workspace_entries(&workspaces), flat);
    let none = std::collections::HashSet::new();
    assert!(
        super::super::visible_workspace_entries(&workspaces, &none, &Default::default())
            .iter()
            .all(|entry| entry.2.is_none())
    );

    workspaces[5].worktree = worktree("/repo/.git", true);
    assert_eq!(
        workspace_entries(&workspaces),
        vec![
            (0, false),
            (2, false),
            (4, false),
            (5, true),
            (1, false),
            (3, false)
        ]
    );
    // Each parent folds the group; folding hides only linked worktrees.
    for collapsed in [none.clone(), ["/repo/.git".to_owned()].into()] {
        let entries =
            super::super::visible_workspace_entries(&workspaces, &collapsed, &Default::default());
        let groups: Vec<_> = entries
            .iter()
            .filter(|entry| entry.2.as_deref() == Some("/repo/.git"))
            .map(|entry| entry.0)
            .collect();
        assert_eq!(groups, [0, 2, 4]);
        assert_eq!(
            entries.iter().any(|entry| entry.0 == 5),
            collapsed.is_empty()
        );
        assert_eq!(entries.len(), 5 + usize::from(collapsed.is_empty()));
    }
}

/// The daemon keeps an unavailable checkout's saved repository membership
/// across a restart (Herdr #4770). The sidebar groups from that membership
/// alone, so a checkout without a branch or a reachable directory stays in
/// its group, under any parent of its repository.
#[test]
fn unavailable_checkouts_keep_their_saved_group() {
    let mut workspaces = crate::session_model::of_snapshot(&layout_tests::snapshot(7)).workspaces;
    for index in [4, 5] {
        workspaces[index].branch = None;
        workspaces[index].cwd = "/missing/checkout".into();
    }
    let expected = vec![
        (0, false),
        (1, false),
        (2, false),
        (3, false),
        (4, true),
        (5, true),
        (6, false),
    ];
    assert_eq!(workspace_entries(&workspaces), expected);
    assert_eq!(workspace_label(&workspaces[4], true), "agent-launcher");
    // An unavailable parent is still a parent.
    workspaces[3].branch = None;
    workspaces[3].cwd = "/missing/main".into();
    assert_eq!(workspace_entries(&workspaces), expected);
    // Without any parent open, restored linked worktrees stand alone.
    workspaces[3].worktree = None;
    assert_eq!(
        workspace_entries(&workspaces),
        (0..7).map(|i| (i, false)).collect::<Vec<_>>()
    );
}

#[test]
fn collapse_uses_repository_identity_without_mutating_selection() {
    let mut workspaces = crate::session_model::of_snapshot(&layout_tests::snapshot(7)).workspaces;
    workspaces[4].label = "renamed".into();
    let before = workspaces.clone();
    let collapsed = std::collections::HashSet::from([layout_tests::REPO_KEY.into()]);
    let entries =
        super::super::visible_workspace_entries(&workspaces, &collapsed, &Default::default());
    assert_eq!(
        entries.iter().map(|entry| entry.0).collect::<Vec<_>>(),
        vec![0, 1, 2, 3, 6]
    );
    assert_eq!(entries.iter().filter(|entry| entry.2.is_some()).count(), 1);
    assert_eq!(workspaces, before);
    workspaces[3].label = "renamed".into();
    assert_eq!(
        super::super::visible_workspace_entries(&workspaces, &collapsed, &Default::default()).len(),
        5
    );
    workspaces.remove(5);
    workspaces.remove(4);
    assert!(
        super::super::visible_workspace_entries(&workspaces, &collapsed, &Default::default())
            .iter()
            .all(|entry| entry.2.is_none())
    );
    workspaces.remove(3);
    assert_eq!(
        super::super::visible_workspace_entries(&workspaces, &collapsed, &Default::default()).len(),
        4
    );
}

#[test]
fn child_labels_follow_upstream_custom_label_and_branch_rules() {
    let mut workspace = crate::session_model::of_snapshot(&layout_tests::snapshot(1))
        .workspaces
        .remove(0);
    workspace.branch = Some("worktree/fix-sidebar".into());
    workspace.worktree = worktree("/repo/.git", true);
    assert_eq!(workspace_label(&workspace, true), "fix-sidebar");
    assert_eq!(workspace_label(&workspace, false), "herdr");
    workspace.custom_label = true;
    assert_eq!(workspace_label(&workspace, true), "herdr");
    workspace.custom_label = false;
    workspace.branch = None;
    assert_eq!(workspace_label(&workspace, true), "herdr");
    // A plain project nested under a folder hub keeps its own name, however
    // its branch reads.
    workspace.worktree = None;
    workspace.branch = Some("worktree/fix-sidebar".into());
    assert_eq!(workspace_label(&workspace, true), "herdr");
}

#[test]
fn configured_folder_groups_nest_direct_project_workspaces_and_collapse_them() {
    let mut workspaces = crate::session_model::of_snapshot(&layout_tests::snapshot(4)).workspaces;
    for workspace in &mut workspaces {
        workspace.worktree = None;
    }
    let root = "/work/Chrome";
    workspaces[0].cwd = root.into();
    workspaces[0].label = "Chrome".into();
    workspaces[1].cwd = "/work/Chrome/PKshortcuts".into();
    workspaces[1].label = "PKshortcuts".into();
    workspaces[1].custom_label = true;
    workspaces[2].cwd = "/work/Chrome/PKtraduction".into();
    workspaces[2].label = "PKtraduction".into();
    workspaces[2].custom_label = true;
    workspaces[3].cwd = "/work/Other".into();
    let roots = crate::config::WorkspaceGroups::from(vec![root.to_owned()]);
    let open = super::super::visible_workspace_entries(&workspaces, &Default::default(), &roots);
    assert_eq!(
        open,
        vec![
            (0, false, Some("folder:/work/Chrome".into())),
            (1, true, None),
            (2, true, None),
            (3, false, None),
        ]
    );
    let collapsed = std::collections::HashSet::from(["folder:/work/Chrome".into()]);
    assert_eq!(
        super::super::visible_workspace_entries(&workspaces, &collapsed, &roots),
        vec![
            (0, false, Some("folder:/work/Chrome".into())),
            (3, false, None)
        ]
    );
    workspaces[0].status = AgentStatus::Idle;
    workspaces[1].status = AgentStatus::Blocked;
    workspaces[2].status = AgentStatus::Working;
    let folders = super::super::workspaces::FolderStatuses::of(&workspaces, &collapsed, &roots);
    assert_eq!(
        super::super::workspaces::displayed_workspace_status(
            &workspaces,
            &workspaces[0],
            &collapsed,
            &folders,
        ),
        AgentStatus::Blocked
    );
    // Nothing folder-collapsed, so no hub status is computed at all.
    let open =
        super::super::workspaces::FolderStatuses::of(&workspaces, &Default::default(), &roots);
    assert_eq!(
        super::super::workspaces::displayed_workspace_status(
            &workspaces,
            &workspaces[0],
            &Default::default(),
            &open,
        ),
        AgentStatus::Idle
    );
}

#[test]
fn a_closed_project_stays_under_its_hub_and_can_be_folded() {
    let mut workspaces = crate::session_model::of_snapshot(&layout_tests::snapshot(2)).workspaces;
    let root = "/work/Chrome";
    workspaces[0].cwd = root.into();
    workspaces[0].label = "Chrome".into();
    workspaces.truncate(1);
    workspaces.push(sheprd_session::Workspace {
        ahead_behind: None,
        branch: Some("main".into()),
        cwd: "/work/Chrome/PKshortcuts".into(),
        custom_label: false,
        id: "closed-project-1".into(),
        keeper: sheprd_session::Keeper::Herdr1,
        label: "PKshortcuts".into(),
        status: AgentStatus::Idle,
        tabs: Vec::new(),
        tokens: Vec::new(),
        worktree: None,
    });
    let roots = crate::config::WorkspaceGroups::from(vec![root.to_owned()]);
    assert_eq!(
        super::super::visible_workspace_entries(&workspaces, &Default::default(), &roots),
        vec![
            (0, false, Some("folder:/work/Chrome".into())),
            (1, true, None),
        ]
    );
    let collapsed = std::collections::HashSet::from(["folder:/work/Chrome".into()]);
    assert_eq!(
        super::super::visible_workspace_entries(&workspaces, &collapsed, &roots),
        vec![(0, false, Some("folder:/work/Chrome".into()))]
    );
}

#[test]
fn folders_with_git_children_and_named_prefixes_become_groups_automatically() {
    let mut workspaces = crate::session_model::of_snapshot(&layout_tests::snapshot(4)).workspaces;
    for workspace in &mut workspaces {
        workspace.worktree = None;
    }
    workspaces[0].cwd = "/work/Hub".into();
    workspaces[1].cwd = "/work/Hub/repo-one".into();
    workspaces[2].cwd = "/work/Hub/repo-two".into();
    workspaces[3].cwd = "/work/Other".into();
    workspaces[1].worktree = worktree("/work/Hub/repo-one/.git", false);
    workspaces[2].worktree = worktree("/work/Hub/repo-two/.git", false);
    assert_eq!(
        super::super::visible_workspace_entries(
            &workspaces,
            &Default::default(),
            &Default::default()
        ),
        vec![
            (0, false, Some("folder:/work/Hub".into())),
            (1, true, None),
            (2, true, None),
            (3, false, None),
        ]
    );

    // A folder named Chrome also groups direct Hello_ children without Git.
    workspaces[0].cwd = "/work/Chrome".into();
    workspaces[1].cwd = "/work/Chrome/Chrome_one".into();
    workspaces[2].cwd = "/work/Chrome/Chrome_two".into();
    workspaces[1].worktree = None;
    workspaces[2].worktree = None;
    assert_eq!(
        super::super::visible_workspace_entries(
            &workspaces,
            &Default::default(),
            &Default::default()
        )[0]
        .2,
        Some("folder:/work/Chrome".into())
    );
}

/// A folder hub must not flatten a repository group it contains: the child
/// keeps its fold, and its linked worktrees follow it under the hub, hidden
/// when the hub or their repository is folded.
#[test]
fn a_hubs_repository_child_keeps_its_linked_worktrees_and_fold() {
    let mut workspaces = crate::session_model::of_snapshot(&layout_tests::snapshot(5)).workspaces;
    workspaces[0].cwd = "/hub".into();
    workspaces[1].cwd = "/hub/repo-a".into();
    workspaces[1].worktree = worktree("/hub/repo-a/.git", false);
    workspaces[2].cwd = "/trees/feature".into();
    workspaces[2].worktree = worktree("/hub/repo-a/.git", true);
    workspaces[3].cwd = "/hub/repo-b".into();
    workspaces[3].worktree = worktree("/hub/repo-b/.git", false);
    workspaces[4].cwd = "/elsewhere".into();
    workspaces[4].worktree = None;
    let entries = super::super::visible_workspace_entries(
        &workspaces,
        &Default::default(),
        &Default::default(),
    );
    assert_eq!(
        entries,
        vec![
            (0, false, Some("folder:/hub".into())),
            (1, true, Some("/hub/repo-a/.git".into())),
            (2, true, None),
            (3, true, None),
            (4, false, None),
        ]
    );
    // Folding repo-a hides its worktree alone; the hub keeps its children.
    let collapsed = std::collections::HashSet::from(["/hub/repo-a/.git".into()]);
    assert_eq!(
        super::super::visible_workspace_entries(&workspaces, &collapsed, &Default::default()),
        vec![
            (0, false, Some("folder:/hub".into())),
            (1, true, Some("/hub/repo-a/.git".into())),
            (3, true, None),
            (4, false, None),
        ]
    );
    // Folding the hub hides the repository and its worktrees with it.
    let collapsed = std::collections::HashSet::from(["folder:/hub".into()]);
    assert_eq!(
        super::super::visible_workspace_entries(&workspaces, &collapsed, &Default::default()),
        vec![(0, false, Some("folder:/hub".into())), (4, false, None)]
    );
}

/// Inside a hub, a repository child's linked worktrees sit a step deeper than
/// the child, so they read as its own rather than as the hub's other projects.
#[test]
fn a_hub_childs_linked_worktrees_sit_one_level_deeper() {
    let mut workspaces = crate::session_model::of_snapshot(&layout_tests::snapshot(5)).workspaces;
    workspaces[0].cwd = "/hub".into();
    workspaces[1].cwd = "/hub/repo-a".into();
    workspaces[1].worktree = worktree("/hub/repo-a/.git", false);
    workspaces[2].cwd = "/trees/feature".into();
    workspaces[2].worktree = worktree("/hub/repo-a/.git", true);
    workspaces[3].cwd = "/hub/repo-b".into();
    workspaces[3].worktree = worktree("/hub/repo-b/.git", false);
    workspaces[4].cwd = "/elsewhere".into();
    workspaces[4].worktree = None;
    let rows = super::super::workspaces::visible_workspace_rows(
        &workspaces,
        &Default::default(),
        &Default::default(),
    );
    assert_eq!(
        rows.iter().map(|row| (row.0, row.1)).collect::<Vec<_>>(),
        [(0, 0), (1, 1), (2, 2), (3, 1), (4, 0)]
    );
}

/// With automatic groups off, only a listed folder heads a group: an open
/// parent folder and its Git projects stay top-level rows.
#[test]
fn automatic_folder_groups_can_be_turned_off() {
    let mut workspaces = crate::session_model::of_snapshot(&layout_tests::snapshot(4)).workspaces;
    workspaces[0].cwd = "/hub".into();
    workspaces[0].worktree = None;
    for (index, name) in [(1, "repo-a"), (2, "repo-b"), (3, "repo-c")] {
        workspaces[index].cwd = format!("/hub/{name}");
        workspaces[index].worktree = worktree(&format!("/hub/{name}/.git"), false);
    }
    let off = crate::config::WorkspaceGroups {
        roots: Vec::new(),
        automatic: false,
    };
    assert_eq!(
        super::super::visible_workspace_entries(&workspaces, &Default::default(), &off),
        (0..4).map(|i| (i, false, None)).collect::<Vec<_>>()
    );
    let listed = crate::config::WorkspaceGroups {
        roots: vec!["/hub".into()],
        automatic: false,
    };
    assert_eq!(
        super::super::visible_workspace_entries(&workspaces, &Default::default(), &listed)[0].2,
        Some("folder:/hub".into())
    );
}

/// Two plain projects under one folder keep their own names, whatever
/// branch each is on: the branch-naming rule is for linked worktrees.
#[test]
fn folder_children_keep_their_project_names() {
    let mut workspaces = crate::session_model::of_snapshot(&layout_tests::snapshot(4)).workspaces;
    for workspace in &mut workspaces {
        workspace.worktree = None;
    }
    workspaces[0].cwd = "/work/Chrome".into();
    workspaces[0].label = "Chrome".into();
    workspaces[1].cwd = "/work/Chrome/PKshortcuts".into();
    workspaces[1].label = "PKshortcuts".into();
    workspaces[1].branch = Some("main".into());
    workspaces[2].cwd = "/work/Chrome/PKtraduction".into();
    workspaces[2].label = "PKtraduction".into();
    workspaces[2].branch = Some("main".into());
    assert_eq!(workspace_label(&workspaces[1], true), "PKshortcuts");
    assert_eq!(workspace_label(&workspaces[2], true), "PKtraduction");
}

/// A repository whose row sits before its hub in the daemon's order still
/// keeps its linked worktrees under the hub, hidden when the hub folds:
/// the daemon's order must not let them escape.
#[test]
fn a_hub_claims_its_childrens_worktrees_whatever_the_daemon_order() {
    let mut workspaces = crate::session_model::of_snapshot(&layout_tests::snapshot(5)).workspaces;
    // repo-a arrives before the hub workspace itself.
    workspaces[0].cwd = "/hub/repo-a".into();
    workspaces[0].worktree = worktree("/hub/repo-a/.git", false);
    workspaces[1].cwd = "/trees/feature".into();
    workspaces[1].worktree = worktree("/hub/repo-a/.git", true);
    workspaces[2].cwd = "/hub".into();
    workspaces[3].cwd = "/hub/repo-b".into();
    workspaces[3].worktree = worktree("/hub/repo-b/.git", false);
    workspaces[4].cwd = "/elsewhere".into();
    workspaces[4].worktree = None;
    let entries = super::super::visible_workspace_entries(
        &workspaces,
        &Default::default(),
        &Default::default(),
    );
    assert_eq!(
        entries,
        vec![
            (2, false, Some("folder:/hub".into())),
            (0, true, Some("/hub/repo-a/.git".into())),
            (1, true, None),
            (3, true, None),
            (4, false, None),
        ]
    );
    // Folding the hub hides the repository and its worktrees with it.
    let collapsed = std::collections::HashSet::from(["folder:/hub".into()]);
    assert_eq!(
        super::super::visible_workspace_entries(&workspaces, &collapsed, &Default::default()),
        vec![(2, false, Some("folder:/hub".into())), (4, false, None)]
    );
}

/// A folded hub's head speaks for the blocked work its hidden linked
/// worktrees carry, not only for its children's own statuses.
#[test]
fn a_folded_hubs_status_covers_its_childrens_worktrees() {
    use crate::config::ChangeCounts;
    let mut workspaces = crate::session_model::of_snapshot(&layout_tests::snapshot(5)).workspaces;
    workspaces[0].cwd = "/hub".into();
    workspaces[0].status = AgentStatus::Idle;
    workspaces[1].cwd = "/hub/repo-a".into();
    workspaces[1].worktree = worktree("/hub/repo-a/.git", false);
    workspaces[1].status = AgentStatus::Idle;
    workspaces[2].cwd = "/trees/feature".into();
    workspaces[2].worktree = worktree("/hub/repo-a/.git", true);
    workspaces[2].status = AgentStatus::Blocked;
    // A second Git child, so the hub forms at all; its own work rests.
    workspaces[3].cwd = "/hub/repo-b".into();
    workspaces[3].worktree = worktree("/hub/repo-b/.git", false);
    workspaces[3].status = AgentStatus::Idle;
    workspaces[4].cwd = "/elsewhere".into();
    workspaces[4].worktree = None;
    let collapsed = std::collections::HashSet::from(["folder:/hub".into()]);
    let folders =
        super::super::workspaces::FolderStatuses::of(&workspaces, &collapsed, &Default::default());
    assert_eq!(
        super::super::workspaces::displayed_workspace_status(
            &workspaces,
            &workspaces[0],
            &collapsed,
            &folders,
        ),
        AgentStatus::Blocked
    );
    // The setting only moves statuses; it plays no part here, but the badge
    // caller passes one, so name it once for the reader.
    let _mode = ChangeCounts::Local;
}

/// Projects Herdr opened as plain folders carry no worktree metadata, but a
/// branch they report still says Git: two of them under one folder group,
/// and their rows keep their project names.
#[test]
fn a_hubs_directory_projects_group_on_their_reported_branches() {
    let mut workspaces = crate::session_model::of_snapshot(&layout_tests::snapshot(4)).workspaces;
    for workspace in &mut workspaces {
        workspace.worktree = None;
    }
    workspaces[0].cwd = "/hub".into();
    workspaces[0].label = "hub".into();
    workspaces[1].cwd = "/hub/one".into();
    workspaces[1].label = "one".into();
    workspaces[1].branch = Some("main".into());
    workspaces[2].cwd = "/hub/two".into();
    workspaces[2].label = "two".into();
    workspaces[2].branch = Some("main".into());
    workspaces[3].cwd = "/elsewhere".into();
    let entries = super::super::visible_workspace_entries(
        &workspaces,
        &Default::default(),
        &Default::default(),
    );
    assert_eq!(
        entries,
        vec![
            (0, false, Some("folder:/hub".into())),
            (1, true, None),
            (2, true, None),
            (3, false, None),
        ]
    );
    // Plain projects keep their names as folder children.
    assert_eq!(workspace_label(&workspaces[1], true), "one");
    assert_eq!(workspace_label(&workspaces[2], true), "two");
    // A child without any Git signal stays out of the count.
    workspaces[2].branch = None;
    assert_eq!(
        super::super::visible_workspace_entries(
            &workspaces,
            &Default::default(),
            &Default::default()
        ),
        vec![
            (0, false, None),
            (1, false, None),
            (2, false, None),
            (3, false, None),
        ]
    );
}
