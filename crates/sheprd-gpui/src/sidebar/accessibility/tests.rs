use super::*;

#[test]
fn a_workspace_names_its_status_and_a_remote_device() {
    assert_eq!(
        workspace_name(
            "herdr",
            false,
            false,
            None,
            AgentStatus::Blocked,
            false,
            None
        ),
        "herdr, blocked"
    );
    assert_eq!(
        workspace_name(
            "herdr",
            false,
            false,
            None,
            AgentStatus::Unknown,
            false,
            Some("devbox")
        ),
        "herdr, devbox"
    );
    assert_eq!(
        workspace_name(
            "fix/rounding",
            true,
            false,
            None,
            AgentStatus::Working,
            false,
            None
        ),
        "fix/rounding, linked worktree, working"
    );
    assert_eq!(
        workspace_name(
            "herdr",
            false,
            false,
            None,
            AgentStatus::Done,
            true,
            Some("devbox")
        ),
        "herdr, done, notifications muted, devbox"
    );
    assert_eq!(
        workspace_name("memory", true, true, None, AgentStatus::Idle, false, None),
        "memory, linked worktree, closed folder"
    );
    let contended = Some(crate::shared_checkout::Sharing::Contended);
    assert_eq!(
        workspace_name(
            "relay fix",
            false,
            false,
            contended,
            AgentStatus::Working,
            false,
            None
        ),
        "relay fix, shares a main checkout with a working agent, working"
    );
}

#[test]
fn an_agent_names_its_state_and_place() {
    assert_eq!(
        agent_name(
            "claude",
            None,
            "working",
            Some(("herdr", Some("tests"))),
            None
        ),
        "claude, working, herdr, tests"
    );
    assert_eq!(
        agent_name("codex", None, "needs input", None, Some("devbox")),
        "codex, needs input, devbox"
    );
}

#[test]
fn a_pane_name_tells_same_named_agents_apart() {
    assert_eq!(
        agent_name("grok", Some("api"), "working", Some(("herdr", None)), None),
        "grok, api, working, herdr"
    );
}

#[test]
fn a_device_names_its_connection_and_working_agents() {
    assert_eq!(device_name("Local", true, None, false), "Local, connected");
    assert_eq!(
        device_name("devbox", false, Some("2/5"), false),
        "devbox, disconnected, \u{2068}2/5\u{2069} working"
    );
}

#[test]
fn blank_parts_leave_no_empty_commas() {
    assert_eq!(
        agent_name("claude", Some(" "), " ", Some(("", None)), None),
        "claude"
    );
}
