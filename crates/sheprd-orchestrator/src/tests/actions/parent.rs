use super::*;
use crate::actions::parent_of;
use sheprd_remote::teleport::{Envelope, HostSnapshot, SnapshotResult};

fn decoded(workspaces: &[(&str, bool)]) -> HostSnapshot {
    serde_json::from_str::<Envelope<SnapshotResult>>(&snapshot(workspaces))
        .unwrap()
        .result
        .snapshot
}

#[test]
fn a_linked_worktree_creates_through_its_repositorys_parent() {
    let open = decoded(&[("w1", true), ("w2", false), ("w3", true)]);
    assert_eq!(parent_of(&open, "w1", "/r"), Some("w2"));
    assert_eq!(parent_of(&open, "w2", "/r"), Some("w2"));
    assert_eq!(parent_of(&decoded(&[("w1", true)]), "w1", "/r"), None);
    // Herdr reports a workspace closed meanwhile.
    assert_eq!(parent_of(&open, "gone", "/r"), Some("gone"));
}

#[test]
fn another_repositorys_parent_is_never_used() {
    let mut snapshot = decoded(&[("other", false), ("w1", true), ("w2", false)]);
    if let Some(tree) = snapshot.workspaces[0].worktree.as_mut() {
        tree.repo_key = "/elsewhere/.git".into();
    }
    assert_eq!(parent_of(&snapshot, "w1", "/r"), Some("w2"));
    snapshot.workspaces.truncate(2);
    assert_eq!(parent_of(&snapshot, "w1", "/r"), None);
}

#[test]
fn dispatch_from_a_linked_worktree_uses_the_open_parent() {
    let dir = tempfile::tempdir().unwrap();
    let site = site(dir.path(), "");
    std::fs::write(
        dir.path().join("home/snapshot"),
        snapshot(&[("w1", true), ("w2", false)]),
    )
    .unwrap();
    perform(
        &site,
        &Action::Dispatch(Box::new(request())),
        &AtomicBool::new(false),
    )
    .unwrap();
    let calls = calls(dir.path());
    assert!(
        calls[1].starts_with("worktree create --workspace w2 --branch 377-icons "),
        "{calls:?}"
    );
}

#[test]
fn dispatch_without_an_open_parent_opens_the_main_checkout() {
    let dir = tempfile::tempdir().unwrap();
    let site = site(dir.path(), "");
    std::fs::write(dir.path().join("home/snapshot"), snapshot(&[("w1", true)])).unwrap();
    perform(
        &site,
        &Action::Dispatch(Box::new(request())),
        &AtomicBool::new(false),
    )
    .unwrap();
    let calls = calls(dir.path());
    assert_eq!(
        calls[1],
        format!("workspace create --cwd {} --no-focus", site.main_root)
    );
    assert!(
        calls[2].starts_with("worktree create --workspace w0 --branch 377-icons "),
        "{calls:?}"
    );
}

/// `decoded` with workspace `plain` added first, one Herdr's worktree
/// actions did not make, so its snapshot names no checkout: a terminal
/// opened on a folder of the repository.
fn with_plain(workspaces: &[(&str, bool)]) -> HostSnapshot {
    let mut snapshot = decoded(workspaces);
    snapshot.workspaces.insert(
        0,
        serde_json::from_value(serde_json::json!({"workspace_id": "plain"})).unwrap(),
    );
    snapshot
}

#[test]
fn a_workspace_without_a_checkout_goes_through_the_main_checkouts_parent() {
    // Herdr reads such a workspace from its folder and refuses a linked
    // worktree there, so the parent on the main checkout is asked instead.
    let snapshot = with_plain(&[("w1", true), ("w2", false)]);
    assert_eq!(parent_of(&snapshot, "plain", "/r"), Some("w2"));
    assert_eq!(parent_of(&snapshot, "plain", "/r/"), Some("w2"));
}

#[test]
fn a_workspace_without_a_checkout_and_no_parent_is_left_to_herdr() {
    // Its folder may well be the main checkout, which Herdr accepts.
    assert_eq!(
        parent_of(&with_plain(&[("w1", true)]), "plain", "/r"),
        Some("plain")
    );
    // Another repository's main checkout is never its parent.
    assert_eq!(
        parent_of(&with_plain(&[("w2", false)]), "plain", "/elsewhere"),
        Some("plain")
    );
}

#[test]
fn dispatch_from_a_workspace_without_a_checkout_uses_the_open_parent() {
    let dir = tempfile::tempdir().unwrap();
    let site = site(dir.path(), "");
    let mut snapshot: serde_json::Value =
        serde_json::from_str(&snapshot(&[("w1", true), ("w2", false)])).unwrap();
    let workspaces = snapshot["result"]["snapshot"]["workspaces"]
        .as_array_mut()
        .unwrap();
    for workspace in workspaces.iter_mut() {
        workspace["worktree"]["repo_root"] = site.main_root.clone().into();
    }
    workspaces.insert(0, serde_json::json!({"workspace_id": "w1-plain"}));
    std::fs::write(dir.path().join("home/snapshot"), snapshot.to_string()).unwrap();
    let mut request = request();
    request.workspace_id = "w1-plain".into();
    perform(
        &site,
        &Action::Dispatch(Box::new(request)),
        &AtomicBool::new(false),
    )
    .unwrap();
    let calls = calls(dir.path());
    assert!(
        calls[1].starts_with("worktree create --workspace w2 --branch 377-icons "),
        "{calls:?}"
    );
}
