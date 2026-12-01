use super::*;

fn spaces() -> Vec<Workspace> {
    [
        ("project", "/hub/project", Some(("repo", false))),
        ("outside", "/outside", None),
        ("hub", "/hub", None),
        ("link", "/trees/link", Some(("repo", true))),
        ("sibling", "/hub/sibling", None),
        ("last", "/last", None),
    ]
    .into_iter()
    .map(|(id, cwd, tree)| {
        let mut w = workspace(id, tree);
        w.cwd = cwd.into();
        w
    })
    .collect()
}

#[test]
fn dropping_on_a_hub_uses_its_visible_position_and_carries_nested_checkouts() {
    let rows = spaces();
    let roots = WorkspaceGroups::from(vec!["/hub".to_owned()]);
    let plan = |id| Plan::new(&rows, rows.len(), &roots, id).unwrap();
    let hub = plan("hub");
    assert_eq!(hub.units, [vec![1], vec![2, 0, 3, 4], vec![5]]);
    assert_eq!(
        hub.request(&rows, 0),
        request(&["hub", "project", "link", "sibling"], Some("outside"))
    );
    let moved = plan("last").request(&rows, 1).unwrap();
    assert_eq!(Some(moved.clone()), request(&["last"], Some("hub")));
    let mut after = rows.clone();
    let last = after.pop().unwrap();
    let anchor = after
        .iter()
        .position(|w| Some(&w.id) == moved.before.as_ref())
        .unwrap();
    after.insert(anchor, last);
    let drawn: Vec<_> = visible_workspace_entries(&after, &Default::default(), &roots)
        .into_iter()
        .map(|(i, _, _)| after[i].id.as_str())
        .collect();
    assert_eq!(
        drawn,
        ["outside", "last", "hub", "project", "link", "sibling"]
    );
    assert_eq!(plan("project").units, [vec![0, 3], vec![4]]);
    assert_eq!(
        plan("sibling").request(&rows, 0),
        request(&["sibling"], Some("project"))
    );
    assert!(Plan::new(&rows, rows.len(), &roots, "link").is_none());
}

#[test]
fn retained_rows_help_form_the_group_but_never_enter_a_daemon_request() {
    let mut rows = spaces();
    rows[4].branch = Some("main".into());
    rows.swap(4, 5); // the final, retained sibling makes the hub qualify automatically
    let live = rows.len() - 1;
    let hub = Plan::new(&rows, live, &Default::default(), "hub").unwrap();
    assert!(hub.unit_of(live).is_some());
    assert_eq!(
        hub.request(&rows, 0),
        request(&["hub", "project", "link"], Some("outside"))
    );
    assert!(Plan::new(&rows, live, &Default::default(), "sibling").is_none());
    assert!(Plan::new(&rows, live, &Default::default(), "project").is_none());
}
