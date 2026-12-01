use super::*;
use sheprd_session::{Keeper, Worktree};

mod folder_drop;
mod host_drop;
mod single_move;

fn workspace(id: &str, tree: Option<(&str, bool)>) -> Workspace {
    Workspace {
        ahead_behind: None,
        branch: None,
        cwd: String::new(),
        custom_label: false,
        id: id.into(),
        keeper: Keeper::Herdr1,
        label: id.into(),
        status: sheprd_client::protocol::AgentStatus::Idle,
        tabs: Vec::new(),
        tokens: Vec::new(),
        worktree: tree.map(|(key, linked)| Worktree {
            key: key.into(),
            label: key.into(),
            linked,
        }),
    }
}

/// `a` heads a group whose child `a2` sits after `b` in daemon order.
fn list() -> Vec<Workspace> {
    vec![
        workspace("a", Some(("repo-a", false))),
        workspace("a1", Some(("repo-a", true))),
        workspace("b", None),
        workspace("a2", Some(("repo-a", true))),
        workspace("c", None),
    ]
}

fn request(ids: &[&str], before: Option<&str>) -> Option<MoveBlock> {
    Some(MoveBlock {
        workspace_ids: ids.iter().map(|&id| id.into()).collect(),
        before: before.map(Into::into),
    })
}

/// A later workspace on the group's main checkout is carried with it, as its
/// linked worktrees are, and with no sibling like it has nowhere to go alone.
#[test]
fn a_group_carries_a_later_workspace_on_its_checkout() {
    let mut list = list();
    list.push(workspace("a3", Some(("repo-a", false))));
    let plan = Plan::new(&list, list.len(), &Default::default(), "a").unwrap();
    assert_eq!(plan.units, [vec![0, 5, 1, 3], vec![2], vec![4]]);
    assert_eq!(plan.dragged, 0);
    assert_eq!(
        plan.request(&list, 3),
        request(&["a", "a3", "a1", "a2"], None)
    );
    assert!(Plan::new(&list, list.len(), &Default::default(), "a3").is_none());
    // A child still moves only among its siblings.
    let plan = Plan::new(&list, list.len(), &Default::default(), "a2").unwrap();
    assert_eq!(plan.units, [vec![1], vec![3]]);

    // The shared checkout alone keeps the group together.
    list.retain(|w| !w.worktree.as_ref().is_some_and(|t| t.linked));
    let plan = Plan::new(&list, list.len(), &Default::default(), "a").unwrap();
    assert_eq!(plan.units, [vec![0, 3], vec![1], vec![2]]);
    assert_eq!(plan.request(&list, 3), request(&["a", "a3"], None));
    list.push(workspace("a4", Some(("repo-a", false))));
    let plan = Plan::new(&list, list.len(), &Default::default(), "a4").unwrap();
    assert_eq!(plan.units, [vec![3], vec![4]], "among its own kind");
}

#[test]
fn a_top_level_row_carries_its_whole_group() {
    let list = list();
    let plan = Plan::new(&list, list.len(), &Default::default(), "a").unwrap();
    assert_eq!(plan.units, [vec![0, 1, 3], vec![2], vec![4]]);
    assert_eq!(plan.dragged, 0);
    // The gaps around the group itself move nothing.
    assert_eq!(plan.request(&list, 0), None);
    assert_eq!(plan.request(&list, 1), None);
    assert_eq!(
        plan.request(&list, 2),
        request(&["a", "a1", "a2"], Some("c"))
    );
    assert_eq!(plan.request(&list, 3), request(&["a", "a1", "a2"], None));
    assert_eq!(plan.request(&list, 4), None);
}

#[test]
fn a_standalone_row_lands_before_a_group_s_earliest_member() {
    let mut list = list();
    // The group shows where `a1` sits, ahead of its own main checkout.
    list.swap(0, 1);
    let plan = Plan::new(&list, list.len(), &Default::default(), "c").unwrap();
    assert_eq!(plan.units, [vec![1, 0, 3], vec![2], vec![4]]);
    assert_eq!(plan.request(&list, 0), request(&["c"], Some("a1")));
}

#[test]
fn a_child_moves_only_among_its_siblings() {
    let list = list();
    let plan = Plan::new(&list, list.len(), &Default::default(), "a1").unwrap();
    assert!(plan.children);
    assert_eq!(plan.units, [vec![1], vec![3]]);
    assert_eq!(plan.unit_of(2), None);
    assert_eq!(plan.request(&list, 0), None);
    assert_eq!(plan.request(&list, 1), None);
    // Last among siblings stays ahead of what follows the group.
    assert_eq!(plan.request(&list, 2), request(&["a1"], Some("c")));
    let plan = Plan::new(&list, list.len(), &Default::default(), "a2").unwrap();
    assert_eq!(plan.request(&list, 0), request(&["a2"], Some("a1")));
}

#[test]
fn a_last_child_moved_to_the_end_of_the_list_needs_no_anchor() {
    let list = vec![
        workspace("a", Some(("repo-a", false))),
        workspace("a1", Some(("repo-a", true))),
        workspace("a2", Some(("repo-a", true))),
    ];
    let plan = Plan::new(&list, list.len(), &Default::default(), "a1").unwrap();
    assert_eq!(plan.request(&list, 2), request(&["a1"], None));
}

#[test]
fn rows_with_nowhere_to_go_do_not_arm() {
    let list = vec![
        workspace("a", Some(("repo-a", false))),
        workspace("a1", Some(("repo-a", true))),
    ];
    assert_eq!(Plan::new(&list, list.len(), &Default::default(), "a"), None);
    assert_eq!(
        Plan::new(&list, list.len(), &Default::default(), "a1"),
        None
    );
    assert_eq!(
        Plan::new(&list, list.len(), &Default::default(), "missing"),
        None
    );
}
