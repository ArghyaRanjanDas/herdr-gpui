//! Where a row says its agent runs, from the daemon's snapshot.

use super::*;
use crate::{
    overview::{
        Sections,
        place::{Checkout, Place, repeats},
    },
    sidebar::layout_tests::{REPO_KEY, snapshot},
};

/// The fixture's snapshot with its first agent in workspace `workspace`.
fn place_in(workspace: usize) -> Place {
    let mut shown = snapshot(6);
    shown.agents[0].workspace_id = format!("w{workspace}");
    Place::of(&shown, &shown.agents[0])
}

#[test]
fn a_main_checkout_names_its_repository_and_folder() {
    let place = place_in(3);
    assert_eq!(place.repository.as_deref(), Some("agent-launcher"));
    assert_eq!(place.checkout, Some(Checkout::Main));
    assert_eq!(
        place.folder.as_deref(),
        Some(REPO_KEY.trim_end_matches("/.git"))
    );
}

#[test]
fn a_linked_worktree_is_named_by_its_folder() {
    let mut shown = snapshot(6);
    shown.agents[0].workspace_id = "w4".into();
    shown.workspaces[4].new_workspace_cwd =
        "/worktrees/agent-launcher/worktree-calm-forest-d1a0/".into();
    let place = Place::of(&shown, &shown.agents[0]);
    assert_eq!(
        place.checkout,
        Some(Checkout::Linked("calm-forest-d1a0".into()))
    );
    assert_eq!(place.worktree(), Some("calm-forest-d1a0"));
    // The shell's own folder is the one shown, once the snapshot has it.
    shown.panes = serde_json::from_value(serde_json::json!([{
        "pane_id": "p0", "workspace_id": "w4", "tab_id": "t0", "label": null,
        "cwd": "/worktrees/agent-launcher/worktree-calm-forest-d1a0/crates",
        "foreground_cwd": null, "focused": false, "right_click_passthrough": false
    }]))
    .unwrap();
    let place = Place::of(&shown, &shown.agents[0]);
    assert_eq!(
        place.folder.as_deref(),
        Some("/worktrees/agent-launcher/worktree-calm-forest-d1a0/crates")
    );
    assert_eq!(place.worktree(), Some("calm-forest-d1a0"));
}

#[test]
fn a_workspace_herdr_named_no_repository_for_claims_no_checkout() {
    let place = place_in(0);
    assert_eq!(place.repository, None);
    assert_eq!(place.checkout, None);
    assert_eq!(place.folder.as_deref(), Some("/tmp"));
}

#[test]
fn a_branch_named_after_its_worktree_is_not_repeated() {
    assert!(repeats("worktree/calm-forest", "calm-forest"));
    assert!(repeats("calm-forest", "calm-forest"));
    assert!(!repeats("feat/tool-card", "calm-forest"));
}

#[test]
fn one_host_alone_keeps_only_its_rows() {
    let mut remote = row("remote", State::Working);
    remote.endpoint = "ssh:remote".into();
    let rows = vec![
        row("here", State::Blocked),
        remote,
        row("done", State::Done),
    ];
    let mut sections = Sections::of(rows, None, at(0));
    sections.only_host("ssh:remote");
    assert!(sections.needs.is_empty() && sections.ready.is_empty());
    assert_eq!(sections.working.len(), 1);
}
