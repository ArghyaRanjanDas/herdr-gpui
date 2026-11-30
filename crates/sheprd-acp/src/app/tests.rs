use super::*;

#[test]
fn antigravity_auth_uses_explicit_method_then_configured_credentials() {
    assert_eq!(
        antigravity_auth_method_for(None, false, false),
        "oauth-personal"
    );
    assert_eq!(
        antigravity_auth_method_for(None, true, false),
        "gemini-api-key"
    );
    assert_eq!(
        antigravity_auth_method_for(None, false, true),
        "agent-platform"
    );
    assert_eq!(
        antigravity_auth_method_for(Some("oauth-business"), true, true),
        "oauth-business"
    );
}

#[test]
fn gemini_auth_uses_explicit_method_then_configured_credentials() {
    assert_eq!(
        gemini_auth_method_for(None, false, false, false),
        "oauth-personal"
    );
    assert_eq!(
        gemini_auth_method_for(None, true, false, false),
        "gemini-api-key"
    );
    assert_eq!(
        gemini_auth_method_for(None, false, true, false),
        "vertex-ai"
    );
    assert_eq!(gemini_auth_method_for(None, false, false, true), "gateway");
    assert_eq!(
        gemini_auth_method_for(Some("oauth-personal"), true, true, true),
        "oauth-personal"
    );
}

#[test]
fn choose_offers_antigravity() {
    let choices = choices_from(
        crate::agents::Agent::Claude,
        &[
            crate::agents::Agent::Antigravity,
            crate::agents::Agent::Gemini,
        ],
    );
    assert!(choices.contains(&crate::agents::Agent::Antigravity));
    assert!(choices.contains(&crate::agents::Agent::Claude));
    assert!(choices.contains(&crate::agents::Agent::Gemini));
}

#[test]
fn a_headless_chat_fails_unless_its_agent_ended_as_expected() {
    assert!(headless_result(true).is_ok());
    let error = headless_result(false).unwrap_err();
    assert!(matches!(
        error.downcast_ref::<crate::Error>(),
        Some(crate::Error::AgentEnded)
    ));
}

fn extra() -> crate::mcp::Server {
    crate::mcp::Server::parse(
        r#"{"name": "diagrams", "command": "/bin/moonframe", "args": [], "env": []}"#,
    )
    .unwrap()
}

#[test]
fn claude_and_codex_get_the_chat_s_mcp_servers_on_their_command_lines() {
    use crate::agents::Agent;
    let servers = [extra()];
    let text = |args: Vec<std::ffi::OsString>| {
        args.iter()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect::<Vec<_>>()
    };
    let (args, _, given) = native(Agent::Claude, None, &servers);
    let args = text(args);
    let at = args.iter().position(|arg| arg == "--mcp-config").unwrap();
    assert!(args[at + 1].contains(r#""diagrams""#), "{args:?}");
    assert!(given);
    let (args, _, given) = native(Agent::Codex, None, &servers);
    assert!(text(args).contains(&r#"mcp_servers.diagrams.command="/bin/moonframe""#.to_owned()));
    assert!(given);
    let (args, _, given) = native(Agent::Claude, None, &[]);
    assert!(!text(args).contains(&"--mcp-config".to_owned()) && !given);
    let (_, _, given) = native(Agent::Pi, None, &servers);
    assert!(!given);
}

#[test]
fn a_custom_command_gets_the_chat_s_mcp_servers_in_its_session() {
    let mut options = Options::command("goose".into(), vec!["acp".into()]);
    let cwd = std::path::Path::new("/");
    assert_eq!(agent(&options, cwd, &[]).given, crate::mcp::Given::Not);
    options.mcp_servers = vec![extra()];
    let given = agent(&options, cwd, &options.mcp_servers).given;
    assert_eq!(given, crate::mcp::Given::InSession(vec![extra()]));
    assert!(!given.reads());
}
