use super::*;

fn thread() -> Server {
    Server {
        args: vec![
            "thread-mcp".to_owned(),
            "--thread".to_owned(),
            "x".to_owned(),
        ],
        env: Vec::new(),
        name: crate::thread_mcp::NAME.to_owned(),
        program: r#"C:\Program "Files"\sheprd-acp.exe"#.to_owned(),
    }
}

fn diagrams() -> Server {
    Server::parse(
        r#"{"name": "moonframe-diagrams", "command": "/bin/moonframe",
            "args": ["mcp", "diagrams"], "env": [{"name": "TOKEN", "value": "a \"b\""}]}"#,
    )
    .unwrap()
}

#[test]
fn a_server_is_given_as_acp_names_it() {
    let server = diagrams();
    assert_eq!(server.name, "moonframe-diagrams");
    assert_eq!(server.program, "/bin/moonframe");
    assert_eq!(server.args, ["mcp", "diagrams"]);
    assert_eq!(server.env, [("TOKEN".to_owned(), "a \"b\"".to_owned())]);
    // ACP's shape: `args` and `env` may be null, not left out.
    let bare = Server::parse(r#"{"name": "x", "command": "/bin/x", "args": null, "env": []}"#);
    assert!(bare.unwrap().args.is_empty());
    assert!(Server::parse(r#"{"name": "x", "command": "/bin/x"}"#).is_err());
    assert_eq!(
        serde_json::to_value(server.acp()).unwrap(),
        json!({
            "name": "moonframe-diagrams",
            "command": "/bin/moonframe",
            "args": ["mcp", "diagrams"],
            "env": [{"name": "TOKEN", "value": "a \"b\""}],
        })
    );
}

#[test]
fn a_server_codex_or_claude_could_not_name_is_refused() {
    for text in [
        "not json",
        r#"{"command": "/bin/x"}"#,
        r#"{"name": "", "command": "/bin/x", "args": [], "env": []}"#,
        r#"{"name": "a.b", "command": "/bin/x", "args": [], "env": []}"#,
        r#"{"name": "a b", "command": "/bin/x", "args": [], "env": []}"#,
        r#"{"name": "x", "command": "", "args": [], "env": []}"#,
        r#"{"name": "sheprd-thread", "command": "/bin/x", "args": [], "env": []}"#,
    ] {
        assert!(
            matches!(
                Server::parse(text),
                Err(crate::cli::Error::InvalidMcpServer(_))
            ),
            "{text}"
        );
    }
}

#[test]
fn native_agents_get_the_servers_on_their_command_lines() {
    let servers = [thread(), diagrams()];
    let claude: Value = serde_json::from_str(&claude_config(&servers)).unwrap();
    assert_eq!(
        claude["mcpServers"][crate::thread_mcp::NAME],
        json!({"type": "stdio", "command": servers[0].program, "args": servers[0].args})
    );
    assert_eq!(
        claude["mcpServers"]["moonframe-diagrams"],
        json!({
            "type": "stdio",
            "command": "/bin/moonframe",
            "args": ["mcp", "diagrams"],
            "env": {"TOKEN": "a \"b\""},
        })
    );
    let codex = codex_overrides(&servers);
    assert_eq!(
        codex,
        [
            "-c",
            r#"mcp_servers.sheprd-thread.command="C:\\Program \"Files\"\\sheprd-acp.exe""#,
            "-c",
            r#"mcp_servers.sheprd-thread.args=["thread-mcp","--thread","x"]"#,
            "-c",
            r#"mcp_servers.moonframe-diagrams.command="/bin/moonframe""#,
            "-c",
            r#"mcp_servers.moonframe-diagrams.args=["mcp","diagrams"]"#,
            "-c",
            r#"mcp_servers.moonframe-diagrams.env={"TOKEN" = "a \"b\""}"#,
        ]
    );
    assert!(codex_overrides(&[]).is_empty());
}

#[test]
fn only_the_thread_server_lets_an_agent_read_its_thread() {
    assert!(!Given::Not.reads());
    assert!(Given::Launched { reads: true }.reads());
    assert!(!Given::Launched { reads: false }.reads());
    assert!(Given::InSession(vec![thread(), diagrams()]).reads());
    assert!(!Given::InSession(vec![diagrams()]).reads());
    assert!(Given::Launched { reads: true }.in_session().is_empty());
    assert_eq!(
        Given::InSession(vec![thread(), diagrams()])
            .in_session()
            .len(),
        2
    );
}

#[test]
fn a_repeated_variable_keeps_its_last_value_for_every_harness() {
    let server = Server::parse(
        r#"{"name": "x", "command": "/bin/x", "args": [],
            "env": [{"name": "TOKEN", "value": "a"}, {"name": "B", "value": "1"},
                    {"name": "TOKEN", "value": "b"}]}"#,
    )
    .unwrap();
    assert_eq!(
        server.env,
        [
            ("TOKEN".to_owned(), "b".to_owned()),
            ("B".to_owned(), "1".to_owned())
        ]
    );
    let servers = [server];
    assert_eq!(
        codex_overrides(&servers).last().unwrap(),
        r#"mcp_servers.x.env={"TOKEN" = "b", "B" = "1"}"#
    );
    let claude: Value = serde_json::from_str(&claude_config(&servers)).unwrap();
    assert_eq!(
        claude["mcpServers"]["x"]["env"],
        json!({"TOKEN": "b", "B": "1"})
    );
    assert_eq!(
        serde_json::to_value(servers[0].acp()).unwrap()["env"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
}
