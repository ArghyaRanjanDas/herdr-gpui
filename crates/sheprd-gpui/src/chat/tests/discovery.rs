use super::*;

#[cfg(unix)]
mod installed;
mod lanes;
#[cfg(unix)]
mod private_helpers;
use crate::{chat::discovery, state::LiveState};
use sheprd_client::{ConnectTarget, protocol::ClientShellSnapshot};

const ID: &str = "0123456789abcdef0123456789abcdef";

#[test]
fn existing_sessions_keep_acp_priority_and_require_the_same_agent() {
    use crate::chat::existing::Binding;
    let mut snapshot = snapshot(&[("cli", "not-acp"), ("acp", ID)]);
    for agent in &mut snapshot.agents {
        agent.agent = Some("codex".into());
    }
    let make = |pane: &str| Binding {
        pane_id: pane.into(),
        agent: sheprd_chat_protocol::Agent::Codex,
        session_id: "12345678-1234-4123-8123-123456789abc".into(),
        herdr_session: Some("test-session".into()),
        pid: 21,
        shell_pid: 20,
        started_ticks: 123,
    };
    let bindings = [make("cli"), make("acp"), make("absent")];
    let targets = discovery::with_existing(
        discovery::targets(&snapshot, Some(&Route::Local)),
        &snapshot,
        Some(&Route::Local),
        &bindings,
    );
    assert_eq!(targets.len(), 2);
    assert!(targets[0].existing.is_none());
    assert_eq!(targets[1].existing.as_ref(), Some(&bindings[0]));
    let mut replaced = targets[1].clone();
    replaced.existing.as_mut().unwrap().started_ticks += 1;
    assert_ne!(targets[1], replaced, "a reused pid needs a new observer");
    snapshot.agents[0].agent = Some("claude".into());
    assert!(
        discovery::with_existing(Vec::new(), &snapshot, Some(&Route::Local), &bindings[..1])
            .is_empty()
    );
}

fn tokens(value: &str) -> Vec<(String, String)> {
    vec![
        ("model".into(), "opus".into()),
        (sheprd_chat_protocol::TOKEN.into(), value.into()),
    ]
}

#[test]
fn explicit_mirrors_are_bound_to_the_named_host_and_existing_pane() {
    use crate::config::chat::TranscriptMirror;
    let snapshot = snapshot(&[("cli", "not-acp"), ("acp", ID)]);
    let mirrors = vec![
        TranscriptMirror {
            pane: "cli".into(),
            endpoint: ID.into(),
            host: None,
        },
        TranscriptMirror {
            pane: "absent".into(),
            endpoint: ID.into(),
            host: None,
        },
        TranscriptMirror {
            pane: "acp".into(),
            endpoint: "fedcba9876543210fedcba9876543210".into(),
            host: None,
        },
    ];
    let route = Route::Local;
    let targets = discovery::with_mirrors(
        discovery::targets(&snapshot, Some(&route)),
        &snapshot,
        Some(&route),
        &mirrors,
        false,
    );
    assert_eq!(targets.len(), 2);
    assert_eq!(targets[0].pane_id, "acp");
    assert_eq!(targets[0].endpoint.as_str(), ID);
    assert_eq!(targets[1].pane_id, "cli");
    assert!(
        discovery::with_mirrors(
            Vec::new(),
            &snapshot,
            Some(&Route::Ssh("synthetic-host".into())),
            &mirrors,
            false,
        )
        .is_empty()
    );
    assert!(discovery::with_mirrors(Vec::new(), &snapshot, None, &mirrors, false).is_empty());
    assert!(
        discovery::with_mirrors(Vec::new(), &snapshot, Some(&route), &mirrors, true).is_empty(),
        "a pending/failed live lookup must not show an old static transcript"
    );
}

fn snapshot(agents: &[(&str, &str)]) -> ClientShellSnapshot {
    let mut snapshot = crate::sidebar::layout_tests::snapshot(1);
    let template = snapshot.agents[0].clone();
    snapshot.agents = agents
        .iter()
        .map(|(pane, value)| {
            let mut agent = template.clone();
            agent.pane_id = (*pane).into();
            agent.tokens = tokens(value);
            agent
        })
        .collect();
    snapshot
}

fn connected(peer: bool) -> LiveState {
    let mut live = LiveState::default();
    live.status = crate::state::ConnectionStatus::Connected;
    live.local_daemon_peer = peer;
    live
}

#[test]
fn a_valid_token_names_the_program() {
    assert_eq!(
        discovery::endpoint(&tokens(ID)).map(|id| id.to_string()),
        Some(ID.into())
    );
}

#[test]
fn an_invalid_token_names_nothing() {
    for value in [
        "",
        "0123",
        "0123456789ABCDEF0123456789ABCDEF",
        "../../../../tmp/evil.sock",
        "0123456789abcdef0123456789abcdeg",
        "/tmp/0123456789abcdef0123456789abcdef",
    ] {
        assert_eq!(discovery::endpoint(&tokens(value)), None, "{value}");
    }
    assert_eq!(discovery::endpoint(&[]), None);
}

#[test]
fn a_local_daemon_lists_each_chat_pane_once() {
    let other = "fedcba9876543210fedcba9876543210";
    let snapshot = snapshot(&[("p1", ID), ("p2", "bad"), ("p1", other), ("p3", other)]);
    let targets = discovery::targets(&snapshot, Some(&Route::Local));
    let panes: Vec<_> = targets.iter().map(|t| t.pane_id.as_str()).collect();
    assert_eq!(panes, ["p1", "p3"]);
    assert_eq!(targets[0].endpoint.as_str(), ID);
}

#[test]
fn chat_panes_are_bounded() {
    let panes: Vec<String> = (0..MAX_CHATS + 4).map(|n| format!("p{n}")).collect();
    let agents: Vec<_> = panes.iter().map(|pane| (pane.as_str(), ID)).collect();
    let targets = discovery::targets(&snapshot(&agents), Some(&Route::Local));
    assert_eq!(targets.len(), MAX_CHATS + 4);
    let bounded = discovery::bounded(targets, |_| 0);
    let kept: Vec<_> = bounded.iter().map(|t| t.pane_id.as_str()).collect();
    assert_eq!(kept, panes[..MAX_CHATS]);
}

#[test]
fn a_chat_on_screen_attaches_past_the_bound() {
    let panes: Vec<String> = (0..MAX_CHATS + 4).map(|n| format!("p{n}")).collect();
    let agents: Vec<_> = panes.iter().map(|pane| (pane.as_str(), ID)).collect();
    let targets = discovery::targets(&snapshot(&agents), Some(&Route::Local));
    let last = panes[MAX_CHATS + 3].clone();
    let bounded = discovery::bounded(targets, |pane| u8::from(pane != last));
    let kept: Vec<_> = bounded.iter().map(|t| t.pane_id.as_str()).collect();
    assert_eq!(kept.len(), MAX_CHATS);
    assert_eq!(kept[..MAX_CHATS - 1], panes[..MAX_CHATS - 1]);
    assert_eq!(
        kept[MAX_CHATS - 1],
        last,
        "order is kept, the shown chat last"
    );
}

#[test]
fn chats_on_screen_alone_still_respect_the_bound() {
    let panes: Vec<String> = (0..MAX_CHATS + 4).map(|n| format!("p{n}")).collect();
    let agents: Vec<_> = panes.iter().map(|pane| (pane.as_str(), ID)).collect();
    let targets = discovery::targets(&snapshot(&agents), Some(&Route::Local));
    assert_eq!(discovery::bounded(targets, |_| 0).len(), MAX_CHATS);
}

#[test]
fn the_focused_chat_attaches_among_more_on_screen_than_fit() {
    // Studio's 30 chats, every one on screen, the focused one last.
    let panes: Vec<String> = (0..30).map(|n| format!("p{n}")).collect();
    let agents: Vec<_> = panes.iter().map(|pane| (pane.as_str(), ID)).collect();
    let route = Route::Ssh("penso@r-c83c5296e5b87858.sheprd.invalid".into());
    let targets = discovery::targets(&snapshot(&agents), Some(&route));
    let focused = panes[29].clone();
    let kept = discovery::bounded(targets, |pane| u8::from(pane != focused));
    assert_eq!(kept.len(), route.max_chats().min(MAX_CHATS));
    assert!(kept.iter().any(|target| target.pane_id == focused));
}

#[test]
fn an_ssh_host_limit_counts_only_that_hosts_chats() {
    let route = Route::Ssh("devbox".into());
    let remote: Vec<String> = (0..30).map(|n| format!("r{n}")).collect();
    let agents: Vec<_> = remote.iter().map(|pane| (pane.as_str(), ID)).collect();
    let mut targets = discovery::targets(&snapshot(&agents), Some(&route));
    let local: Vec<String> = (0..4).map(|n| format!("l{n}")).collect();
    let agents: Vec<_> = local.iter().map(|pane| (pane.as_str(), ID)).collect();
    targets.extend(discovery::targets(&snapshot(&agents), Some(&Route::Local)));
    // The local chats are on screen; the host's fill the rest.
    let kept = discovery::bounded(targets, |pane| u8::from(!pane.starts_with('l')));
    let on_host = kept.iter().filter(|target| target.route == route).count();
    // Without a multiplexer up, the host keeps to its shared logins' room.
    assert_eq!(on_host, route.max_chats());
    assert_eq!(on_host, 16);
    assert_eq!(kept.len(), on_host + local.len());
    for pane in &local {
        assert!(kept.iter().any(|target| &target.pane_id == pane));
    }
}

#[test]
fn saved_remote_daemons_have_host_side_routes_but_arbitrary_sockets_do_not() {
    assert!(discovery::targets(&snapshot(&[("p1", ID)]), None).is_empty());
    let live = connected(true);
    let ssh = ConnectTarget::Ssh {
        target: "host".into(),
        session: "default".into(),
    };
    assert_eq!(
        discovery::route(&ssh, &live),
        Some(Route::Ssh("host".into()))
    );
    let remote = discovery::targets(&snapshot(&[("p1", ID)]), Some(&Route::Ssh("host".into())));
    assert_eq!(remote[0].route, Route::Ssh("host".into()));
    assert_eq!(
        discovery::route(&ConnectTarget::Local, &live),
        Some(Route::Local)
    );
    let wsl = ConnectTarget::Wsl {
        distro: "Ubuntu".into(),
        session: "default".into(),
    };
    assert_eq!(discovery::route(&wsl, &live), Some(Route::Remote(wsl)));
    assert_eq!(
        discovery::route(&ConnectTarget::Socket("/tmp/herdr.sock".into()), &live),
        None
    );
}

#[test]
fn a_remote_daemon_is_not_local() {
    let live = connected(true);
    for target in [
        ConnectTarget::Ssh {
            target: "host".into(),
            session: "default".into(),
        },
        ConnectTarget::Wsl {
            distro: "Ubuntu".into(),
            session: "default".into(),
        },
        // A socket by path may be forwarded from another host.
        ConnectTarget::Socket("/tmp/herdr.sock".into()),
    ] {
        assert!(!discovery::local(&target, &live), "{target:?}");
    }
}

#[test]
fn only_an_owned_connected_local_daemon_is_local() {
    assert!(discovery::local(&ConnectTarget::Local, &connected(true)));
    assert!(discovery::local(
        &ConnectTarget::Session {
            name: "work".into(),
            development: false
        },
        &connected(true)
    ));
    // Windows has no peer check; its chat pipe's owner is checked instead.
    assert_eq!(
        discovery::local(&ConnectTarget::Local, &connected(false)),
        cfg!(windows)
    );
    assert!(!discovery::local(
        &ConnectTarget::Local,
        &LiveState::default()
    ));
}

#[test]
fn the_remote_script_prefers_herdr_bin_and_falls_back_to_path() {
    let script = remote_program_script("connect 0123456789abcdef0123456789abcdef");
    let herdr = script.find("$HOME/.herdr/bin/herdr-acp").unwrap();
    let path = script.find("$(command -v herdr-acp)").unwrap();
    assert!(herdr < path);
    assert!(script.contains("exec \"$p\" connect 0123456789abcdef0123456789abcdef"));
    assert!(script.ends_with("exit 127"));
}

/// A Mac keeps the program only inside the app, which no noninteractive SSH
/// shell has on `PATH`, so the script must find it there by itself. Runs from
/// `~/Applications`, which comes first, so an installed app cannot answer.
#[cfg(unix)]
#[test]
fn the_remote_script_finds_the_program_inside_a_macs_app() {
    use std::os::unix::fs::PermissionsExt;

    for app in ["Herdr.app", "Sheprd.app"] {
        let home = tempfile::tempdir().unwrap();
        let dir = home
            .path()
            .join("Applications")
            .join(app)
            .join("Contents/MacOS");
        std::fs::create_dir_all(&dir).unwrap();
        let program = dir.join("sheprd-acp");
        std::fs::write(&program, "#!/bin/sh\necho \"ran $1\"\n").unwrap();
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();

        let output = std::process::Command::new("/bin/sh")
            .args(["-c", &remote_program_script("connect")])
            .env("HOME", home.path())
            .env("PATH", "/usr/bin:/bin")
            .output()
            .unwrap();

        assert_eq!(String::from_utf8_lossy(&output.stdout), "ran connect\n");
        assert!(output.status.success());
    }
}

/// A host not yet updated still has the app under its old program name.
#[test]
fn the_remote_script_finds_an_older_macs_program() {
    let script = remote_program_script("connect");
    assert!(script.contains("\"/Applications/Herdr.app/Contents/MacOS/herdr-acp\""));
    let new = script.find("/Applications/Sheprd.app/Contents/MacOS/sheprd-acp");
    let old = script.find("/Applications/Herdr.app/Contents/MacOS/herdr-acp");
    assert!(new < old);
}

#[test]
fn an_existing_agent_on_screen_is_probed_past_the_bound() {
    let panes: Vec<String> = (0..=MAX_CHATS).map(|n| format!("p{n}")).collect();
    let mut snapshot = snapshot(
        &panes
            .iter()
            .map(|p| (p.as_str(), "none"))
            .collect::<Vec<_>>(),
    );
    for agent in &mut snapshot.agents {
        agent.agent = Some("claude".into());
        agent.tokens.clear();
    }
    let candidates = existing::candidates(&snapshot);
    assert_eq!(candidates.len(), MAX_CHATS + 1);
    let last = &panes[MAX_CHATS];
    let probed = discovery::bound_by(candidates, MAX_CHATS, |agent| {
        u8::from(agent.pane_id != *last)
    });
    assert_eq!(probed.len(), MAX_CHATS);
    assert_eq!(
        probed.last().map(|agent| agent.pane_id.as_str()),
        Some(last.as_str())
    );
}

#[test]
fn hidden_chats_holding_files_never_crowd_out_the_one_on_screen() {
    let panes: Vec<String> = (0..=MAX_CHATS).map(|n| format!("p{n}")).collect();
    let agents: Vec<_> = panes.iter().map(|pane| (pane.as_str(), ID)).collect();
    let targets = discovery::targets(&snapshot(&agents), Some(&Route::Local));
    let shown = &panes[MAX_CHATS];
    // Every earlier chat holds files; the last one is on screen.
    let kept = discovery::bounded(targets, |pane| if pane == shown { 0 } else { 1 });
    assert_eq!(kept.len(), MAX_CHATS);
    assert_eq!(
        kept.last().map(|t| t.pane_id.as_str()),
        Some(shown.as_str())
    );
}

#[cfg(unix)]
#[core::prelude::v1::test]
fn private_runtime_helper_precedes_standard_helpers_and_keeps_fallbacks() {
    use std::os::unix::fs::PermissionsExt;
    let temporary = tempfile::tempdir().unwrap();
    let home = temporary.path().join("home with spaces");
    let private = home.join(".local/share/herdr-rich/herdr-acp");
    let standard = home.join(".herdr/bin/sheprd-acp");
    for (path, label) in [(&private, "private"), (&standard, "standard")] {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, format!("#!/bin/sh\nprintf '%s\\n' {label} \"$@\"\n")).unwrap();
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700)).unwrap();
    }
    let script = remote_program_script("observe codex test-session 41 73 --pane test-pane");
    let invoke = || {
        sheprd_client::new_command("/bin/sh")
            .arg("-c")
            .arg(&script)
            .env("HOME", &home)
            .env("PATH", "/nonexistent")
            .output()
            .unwrap()
    };
    let output = invoke();
    assert!(output.status.success());
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        "private\nobserve\ncodex\ntest-session\n41\n73\n--pane\ntest-pane\n"
    );
    std::fs::remove_file(private).unwrap();
    let output = invoke();
    assert!(output.status.success());
    assert!(output.stdout.starts_with(b"standard\nobserve\n"));
    std::fs::remove_file(standard).unwrap();
    assert_eq!(invoke().status.code(), Some(127));
}
