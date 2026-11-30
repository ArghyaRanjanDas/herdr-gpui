use super::*;
use sheprd_session::{Agent, Keeper, Worktree};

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

fn session(workspaces: Vec<Workspace>) -> Session {
    Session {
        workspaces,
        ..Session::default()
    }
}

fn agent(workspace: &str, status: AgentStatus) -> Agent {
    Agent {
        focused: false,
        identity: None,
        name: "pi".into(),
        pane: format!("{workspace}:p1"),
        status,
        tab: format!("{workspace}:t1"),
        workspace: workspace.into(),
    }
}

fn marks(sharing: &HostSharing, number: usize, count: usize) -> Vec<Option<(Sharing, &str)>> {
    (0..count)
        .map(|index| {
            sharing
                .mark(number, index)
                .map(|mark| (mark.sharing, mark.partner.as_str()))
        })
        .collect()
}

const KEY: &str = "/code/sheprd/.git";

#[test]
fn a_later_workspace_on_the_main_checkout_shares_it() {
    let workspaces = vec![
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
    assert!(!shared.is_later(3), "another repository");
    let sharing = HostSharing::of_sessions([&session(workspaces)]);
    assert_eq!(
        marks(&sharing, 0, 4),
        [None, None, Some((Sharing::Quiet, "main")), None],
        "nothing collides while only one works"
    );
}

/// The contended rows name another working workspace, never an idle one.
#[test]
fn agents_working_on_one_checkout_at_once_contend_and_name_each_other() {
    let workspaces = vec![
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
    let sharing = HostSharing::of_sessions([&session(workspaces)]);
    assert_eq!(
        marks(&sharing, 0, 3),
        [
            Some((Sharing::Contended, "fix")),
            Some((Sharing::Quiet, "main")),
            Some((Sharing::Contended, "main")),
        ]
    );
}

/// A blocked agent takes the workspace's status, but a working agent beside
/// it still changes the checkout's files.
#[test]
fn a_working_agent_behind_a_blocked_one_still_contends() {
    let mut first = session(vec![
        workspace(
            "main",
            "/code/sheprd",
            Some(KEY),
            false,
            AgentStatus::Blocked,
        ),
        workspace(
            "fix",
            "/code/sheprd",
            Some(KEY),
            false,
            AgentStatus::Working,
        ),
    ]);
    first.agents = vec![
        agent("main", AgentStatus::Blocked),
        agent("main", AgentStatus::Working),
        agent("fix", AgentStatus::Working),
    ];
    let sharing = HostSharing::of_sessions([&first]);
    assert_eq!(
        marks(&sharing, 0, 2),
        [
            Some((Sharing::Contended, "fix")),
            Some((Sharing::Contended, "main")),
        ]
    );
}

/// Herdr 1 and the app's own herdr-core workspaces can open one folder: the
/// rows do not nest across sessions, but both are marked.
#[test]
fn sharing_reaches_across_a_hosts_sessions() {
    let herdr_1 = session(vec![workspace(
        "main",
        "/code/sheprd",
        Some(KEY),
        false,
        AgentStatus::Working,
    )]);
    let mut kept = workspace("kept", "/code/sheprd", Some(KEY), false, AgentStatus::Idle);
    kept.keeper = Keeper::App;
    let core = session(vec![kept]);
    assert!(!SharedCheckouts::of(&core.workspaces).is_later(0));
    let sharing = HostSharing::of_sessions([&herdr_1, &core]);
    assert_eq!(marks(&sharing, 0, 1), [None]);
    assert_eq!(marks(&sharing, 1, 1), [Some((Sharing::Quiet, "main"))]);
    let mut core = core;
    core.agents = vec![agent("kept", AgentStatus::Working)];
    let sharing = HostSharing::of_sessions([&herdr_1, &core]);
    assert_eq!(marks(&sharing, 0, 1), [Some((Sharing::Contended, "kept"))]);
    assert_eq!(marks(&sharing, 1, 1), [Some((Sharing::Contended, "main"))]);
}

#[test]
fn a_shell_that_left_the_checkout_shares_nothing() {
    let workspaces = vec![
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
    assert!(!SharedCheckouts::of(&workspaces).is_later(1));
    let sharing = HostSharing::of_sessions([&session(workspaces)]);
    assert_eq!(marks(&sharing, 0, 2), [None, None]);
}
