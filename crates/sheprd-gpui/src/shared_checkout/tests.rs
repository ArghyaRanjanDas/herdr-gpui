use super::*;
use sheprd_session::{Keeper, Worktree};

fn workspace(
    id: &str,
    cwd: &str,
    key: Option<&str>,
    linked: bool,
    status: AgentStatus,
) -> Workspace {
    Workspace {
        ahead_behind: None,
        branch: Some("main".into()),
        cwd: cwd.into(),
        custom_label: false,
        id: id.into(),
        keeper: Keeper::Herdr1,
        label: id.into(),
        status,
        tabs: Vec::new(),
        tokens: Vec::new(),
        worktree: key.map(|key| Worktree {
            key: key.into(),
            label: "sheprd".into(),
            linked,
        }),
    }
}

const KEY: &str = "/code/sheprd/.git";

#[test]
fn a_later_workspace_on_the_main_checkout_shares_it() {
    let workspaces = [
        workspace("main", "/code/sheprd", Some(KEY), false, AgentStatus::Idle),
        workspace("tree", "/trees/a", Some(KEY), true, AgentStatus::Idle),
        workspace(
            "fix",
            "/code/sheprd",
            Some(KEY),
            false,
            AgentStatus::Working,
        ),
        workspace(
            "other",
            "/code/other",
            Some("/code/other/.git"),
            false,
            AgentStatus::Idle,
        ),
    ];
    let shared = SharedCheckouts::of(&workspaces);
    assert!(!shared.is_later(0), "the first one stands for the checkout");
    assert!(!shared.is_later(1), "a linked worktree has its own folder");
    assert!(shared.is_later(2));
    assert_eq!(shared.partner(2), Some(0));
    assert_eq!(shared.partner(0), Some(2), "the first names the later one");
    assert_eq!(shared.partner(1), None);
    assert!(!shared.is_later(3), "another repository");
    assert_eq!(shared.sharing(0), None, "nothing collides while one works");
    assert_eq!(shared.sharing(2), Some(Sharing::Quiet));
}

#[test]
fn agents_working_on_one_checkout_at_once_contend() {
    let workspaces = [
        workspace(
            "main",
            "/code/sheprd",
            Some(KEY),
            false,
            AgentStatus::Working,
        ),
        workspace(
            "idle",
            "/code/sheprd/crates",
            Some(KEY),
            false,
            AgentStatus::Idle,
        ),
        workspace(
            "fix",
            "/code/sheprd",
            Some(KEY),
            false,
            AgentStatus::Working,
        ),
    ];
    let shared = SharedCheckouts::of(&workspaces);
    assert_eq!(shared.sharing(0), Some(Sharing::Contended));
    assert_eq!(shared.sharing(1), Some(Sharing::Quiet), "its agent is idle");
    assert_eq!(shared.sharing(2), Some(Sharing::Contended));
}

#[test]
fn a_shell_that_left_the_checkout_shares_nothing() {
    let workspaces = [
        workspace(
            "main",
            "/code/sheprd",
            Some(KEY),
            false,
            AgentStatus::Working,
        ),
        workspace(
            "away",
            "/code/elsewhere",
            Some(KEY),
            false,
            AgentStatus::Working,
        ),
    ];
    let shared = SharedCheckouts::of(&workspaces);
    assert!(!shared.is_later(1));
    assert_eq!(shared.sharing(0), None);
    assert_eq!(shared.sharing(1), None);
}
