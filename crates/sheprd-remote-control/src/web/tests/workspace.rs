//! Closing a workspace, or deleting its worktree, from the phone.

use super::*;
use crate::{
    hub::{ApiMethod, Workspace},
    web::workspace::{Action, herdr_call, needs_archive, wsl_archive_script},
};
use sheprd_client::protocol::ClientShellWorktree;

fn workspace(id: &str, cwd: &str, linked: Option<bool>) -> Workspace {
    Workspace {
        id: id.into(),
        label: id.into(),
        branch: None,
        cwd: cwd.into(),
        worktree: linked.map(|linked| ClientShellWorktree {
            key: "repo".into(),
            label: "repo".into(),
            is_linked_worktree: linked,
        }),
        session: None,
        chats: Vec::new(),
        terminals: Vec::new(),
    }
}

/// A computer with a main checkout (`main`), a linked worktree (`linked`)
/// in `checkout`, and a workspace outside Git (`plain`).
fn with_checkouts(dir: &std::path::Path, checkout: &std::path::Path) -> Shared {
    let nested = checkout.join("src");
    std::fs::create_dir_all(&nested).unwrap();
    let initialized = sheprd_client::new_command("git")
        .arg("-C")
        .arg(checkout)
        .args(["init", "-q"])
        .status()
        .unwrap();
    assert!(initialized.success());
    let checkout = nested.to_string_lossy();
    let layout = Layout {
        connected: true,
        boot: "b".into(),
        working: 0,
        workspaces: vec![
            workspace("main", "/code/app", Some(false)),
            workspace("linked", &checkout, Some(true)),
            workspace("plain", "", None),
        ],
    };
    let state = Arc::try_unwrap(state(dir)).ok().unwrap();
    Arc::new(State {
        hub: Hub::offline(layout),
        ..state
    })
}

#[test]
fn herdr_closes_the_workspace_alone_and_forces_a_deletion_only_when_asked() {
    let (method, params) = herdr_call(Action::Close, "w1");
    assert_eq!(method.name(), "workspace.close");
    assert_eq!(
        params,
        json!({ "workspace_id": "w1", "close_group": false })
    );
    let (method, params) = herdr_call(Action::RemoveWorktree { discard: false }, "w1");
    assert_eq!(method, ApiMethod::WorktreeRemove);
    assert_eq!(method.name(), "worktree.remove");
    assert_eq!(
        params,
        json!({ "workspace_id": "w1", "force": false, "trust_repository": false })
    );
    let (_, params) = herdr_call(Action::RemoveWorktree { discard: true }, "w1");
    assert_eq!(
        params,
        json!({ "workspace_id": "w1", "force": true, "trust_repository": false })
    );
}

#[test]
fn an_archive_script_or_an_unreadable_script_file_leaves_deletion_to_sheprd() {
    let dir = tempfile::tempdir().unwrap();
    assert!(!needs_archive(dir.path()), "no scripts at all");
    std::fs::create_dir(dir.path().join(".herdr")).unwrap();
    let file = dir.path().join(".herdr/worktree.toml");
    std::fs::write(&file, "[scripts]\nsetup = \"make\"\narchive = \"  \"\n").unwrap();
    assert!(
        !needs_archive(dir.path()),
        "a blank archive script runs nothing"
    );
    std::fs::write(&file, "[scripts]\narchive = \"./save.sh\"\n").unwrap();
    assert!(needs_archive(dir.path()));
    std::fs::write(&file, "not toml [").unwrap();
    assert!(needs_archive(dir.path()));
    std::fs::write(&file, "#".repeat(64 * 1024 + 1)).unwrap();
    assert!(needs_archive(dir.path()), "too large to read");
}

#[test]
fn wsl_archive_script_output_fails_closed_and_reads_the_checkout_root() {
    assert!(!wsl_archive_script(b"missing\n"));
    assert!(!wsl_archive_script(
        b"present\n[scripts]\nsetup = \"make\"\n"
    ));
    assert!(wsl_archive_script(
        b"present\n[scripts]\narchive = \"./save.sh\"\n"
    ));
    assert!(wsl_archive_script(b"unexpected\n"));
    assert!(wsl_archive_script(
        format!("present\n{}", "#".repeat(64 * 1024 + 1)).as_bytes()
    ));
}

#[tokio::test]
async fn closing_needs_a_session_and_a_known_workspace() {
    let dir = tempfile::tempdir().unwrap();
    let checkout = tempfile::tempdir().unwrap();
    let state = with_checkouts(dir.path(), checkout.path());
    let close = |workspace: &str| post(&format!("/api/v2/workspaces/{workspace}/close"), json!({}));
    assert_eq!(
        send(&state, close("main")).await.0,
        StatusCode::UNAUTHORIZED
    );
    let (_, token) = signed_in(&state, 7);
    let authorized = |workspace: &str| terminal::authorized(close(workspace), &token);
    assert_eq!(
        send(&state, authorized("w9")).await.0,
        StatusCode::NOT_FOUND
    );
    // It reaches Herdr, which this test has none of.
    let (status, _, body) = send(&state, authorized("main")).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{body}");
}

#[tokio::test]
async fn only_a_linked_worktree_without_an_archive_script_is_deleted_here() {
    let dir = tempfile::tempdir().unwrap();
    let checkout = tempfile::tempdir().unwrap();
    let state = with_checkouts(dir.path(), checkout.path());
    let (_, token) = signed_in(&state, 7);
    let remove = |workspace: &str| {
        terminal::authorized(
            post(
                &format!("/api/v2/workspaces/{workspace}/remove-worktree"),
                json!({}),
            ),
            &token,
        )
    };
    for workspace in ["main", "plain"] {
        let (status, _, body) = send(&state, remove(workspace)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{workspace}: {body}");
    }
    let (status, _, body) = send(&state, remove("linked")).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{body}");
    std::fs::create_dir(checkout.path().join(".herdr")).unwrap();
    std::fs::write(
        checkout.path().join(".herdr/worktree.toml"),
        "[scripts]\narchive = \"./save.sh\"\n",
    )
    .unwrap();
    let (status, _, body) = send(&state, remove("linked")).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert!(body.contains("archive script"), "{body}");
}

#[cfg(unix)]
#[tokio::test]
async fn phone_close_notifies_open_desktop_before_calling_herdr() {
    use crate::control::{Request, Response, layout};
    use std::{
        io::{BufRead, BufReader, Write},
        os::unix::net::UnixListener,
        sync::Mutex,
    };

    let dir = tempfile::tempdir().unwrap();
    let events = Arc::new(Mutex::new(Vec::<String>::new()));
    let herdr_events = events.clone();
    let listener = UnixListener::bind(dir.path().join("h.sock")).unwrap();
    std::thread::spawn(move || {
        if let Ok((mut stream, _)) = listener.accept() {
            let mut line = String::new();
            BufReader::new(&stream).read_line(&mut line).unwrap();
            let req: serde_json::Value = serde_json::from_str(&line).unwrap();
            herdr_events
                .lock()
                .unwrap()
                .push(format!("herdr:{}", req["method"].as_str().unwrap()));
            stream
                .write_all(b"{\"id\":\"remote\",\"result\":{}}\n")
                .unwrap();
        }
    });
    let client_socket = dir.path().join("h-client.sock");
    let expected_scope = format!("local:{}", client_socket.display());
    let layout = Layout {
        connected: true,
        boot: "b".into(),
        working: 0,
        workspaces: vec![workspace("w2", "/code/app", None)],
    };
    let state = state_with(dir.path(), Hub::offline_with_api(layout, client_socket));
    let (stop, _) = tokio::sync::watch::channel(false);
    crate::server::answer_for_tests(&state, &stop, Request::Status);
    let desktop_state = state.clone();
    let desktop_events = events.clone();
    let desktop = std::thread::spawn(move || {
        let (stop, _) = tokio::sync::watch::channel(false);
        let Response::ChangeAsks { layout, .. } =
            crate::server::answer_for_tests(&desktop_state, &stop, Request::ChangeAsks)
        else {
            panic!("expected ChangeAsks");
        };
        let ask = layout.first().expect("expected HerdrWorkspaceClosing");
        assert_eq!(
            ask.op,
            layout::Op::HerdrWorkspaceClosing {
                workspace: "w2".into(),
                target: layout::HerdrCloseTarget::Local {
                    scope: expected_scope,
                },
                cancel: false,
            }
        );
        desktop_events.lock().unwrap().push("desktop:mark".into());
        assert_eq!(
            crate::server::answer_for_tests(
                &desktop_state,
                &stop,
                Request::LayoutAnswer {
                    id: ask.id,
                    answer: layout::Answer::Done,
                }
            ),
            Response::Done
        );
    });

    let (_, token) = signed_in(&state, 7);
    let request = terminal::authorized(post("/api/v2/workspaces/w2/close", json!({})), &token);
    let (status, _, body) = send(&state, request).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    desktop.join().unwrap();
    assert_eq!(
        *events.lock().unwrap(),
        vec![
            "desktop:mark".to_owned(),
            "herdr:workspace.close".to_owned()
        ]
    );
}

#[cfg(unix)]
#[tokio::test]
async fn phone_refused_worktree_remove_cancels_desktop_close_mark() {
    use crate::control::{Request, Response, layout};
    use std::{
        io::{BufRead, BufReader, Write},
        os::unix::net::UnixListener,
    };

    let dir = tempfile::tempdir().unwrap();
    let checkout = tempfile::tempdir().unwrap();
    let initialized = sheprd_client::new_command("git")
        .arg("-C")
        .arg(checkout.path())
        .args(["init", "-q"])
        .status()
        .unwrap();
    assert!(initialized.success());

    let listener = UnixListener::bind(dir.path().join("h.sock")).unwrap();
    std::thread::spawn(move || {
        if let Ok((mut stream, _)) = listener.accept() {
            let mut line = String::new();
            BufReader::new(&stream).read_line(&mut line).unwrap();
            stream
                .write_all(
                    b"{\"id\":\"remote\",\"error\":{\"code\":\"dirty\",\"message\":\"dirty\"}}\n",
                )
                .unwrap();
        }
    });
    let client_socket = dir.path().join("h-client.sock");
    let expected_scope = format!("local:{}", client_socket.display());
    let layout = Layout {
        connected: true,
        boot: "b".into(),
        working: 0,
        workspaces: vec![workspace(
            "linked",
            &checkout.path().to_string_lossy(),
            Some(true),
        )],
    };
    let state = state_with(dir.path(), Hub::offline_with_api(layout, client_socket));
    let (stop, _) = tokio::sync::watch::channel(false);
    crate::server::answer_for_tests(&state, &stop, Request::Status);
    let desktop_state = state.clone();
    let desktop = std::thread::spawn(move || {
        let (stop, _) = tokio::sync::watch::channel(false);
        let mut cancels = Vec::new();
        for _ in 0..2 {
            let Response::ChangeAsks { layout, .. } =
                crate::server::answer_for_tests(&desktop_state, &stop, Request::ChangeAsks)
            else {
                panic!("expected ChangeAsks");
            };
            let ask = layout.first().expect("expected HerdrWorkspaceClosing");
            let layout::Op::HerdrWorkspaceClosing {
                workspace,
                target,
                cancel,
            } = &ask.op
            else {
                panic!("unexpected op: {:?}", ask.op);
            };
            assert_eq!(workspace, "linked");
            assert_eq!(
                target,
                &layout::HerdrCloseTarget::Local {
                    scope: expected_scope.clone(),
                }
            );
            cancels.push(*cancel);
            assert_eq!(
                crate::server::answer_for_tests(
                    &desktop_state,
                    &stop,
                    Request::LayoutAnswer {
                        id: ask.id,
                        answer: layout::Answer::Done,
                    }
                ),
                Response::Done
            );
        }
        cancels
    });

    let (_, token) = signed_in(&state, 7);
    let request = terminal::authorized(
        post("/api/v2/workspaces/linked/remove-worktree", json!({})),
        &token,
    );
    let (status, _, body) = send(&state, request).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{body}");
    assert!(body.contains("dirty"), "{body}");
    assert_eq!(desktop.join().unwrap(), vec![false, true]);
}

#[test]
fn herdr_close_target_carries_wsl_distribution_and_session() {
    use crate::{control::layout::HerdrCloseTarget, web::workspace::herdr_close_target};
    let wsl = sheprd_client::ConnectTarget::Wsl {
        distro: "Ubuntu".into(),
        session: "dev".into(),
    };
    assert_eq!(
        herdr_close_target(&wsl),
        Some(HerdrCloseTarget::Wsl {
            distro: "Ubuntu".into(),
            session: "dev".into(),
        })
    );
}
