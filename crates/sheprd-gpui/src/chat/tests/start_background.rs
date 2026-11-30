//! Background chat launches (`sheprd chat new`, `focus: false`) and background
//! conversions cannot use `ClientShellPaneInput`, which Herdr drops whenever
//! the client is not viewing the target pane. They deliver the launch line
//! through Herdr's public API (`pane.send_input`) without stealing focus.

use crate::{
    SheprdWindow,
    chat::{
        brief::Brief,
        convert::Job,
        existing::Scope,
        start::{AgentChoice, command_line},
    },
    sidebar::layout_tests::fixture_window,
    window::MockPeer,
};
use serde_json::{Value, json};
use sheprd_chat_protocol::Agent;
use sheprd_client::protocol::{
    ClientMessage as DaemonMessage, ClientShellPane, ClientShellPopupSurface, FrameData,
};
use std::{
    io::{BufRead, BufReader, Write},
    sync::{Arc, Mutex},
};

/// Installs an in-memory mock Herdr public API server on the selected endpoint,
/// capturing each newline-delimited JSON request and answering with `reply`.
pub(super) fn mock_api_server(
    view: &mut SheprdWindow,
    reply: &'static str,
) -> Arc<Mutex<Vec<Value>>> {
    let requests = Arc::new(Mutex::new(Vec::new()));
    let captured = requests.clone();
    view.endpoints[0].connection.api_stream = Some(Arc::new(move || {
        let (client, mut server) = sheprd_client::Stream::pair()?;
        let captured = captured.clone();
        std::thread::spawn(move || {
            let mut line = String::new();
            if BufReader::new(&mut server).read_line(&mut line).is_ok()
                && let Ok(value) = serde_json::from_str::<Value>(&line)
            {
                captured.lock().unwrap().push(value);
            }
            let _ = server.write_all(reply.as_bytes());
            let _ = server.write_all(b"\n");
            let _ = server.flush();
        });
        Ok(client)
    }));
    requests
}

/// Queues a focus sentinel on `peer`'s client handle and drains messages up to
/// it, panicking if any `ClientShellPaneInput` was sent before the sentinel.
pub(super) fn assert_no_shell_pane_input(peer: &mut MockPeer) {
    peer.client.handle.set_focus("boot-v1", true).unwrap();
    loop {
        match peer.receive() {
            DaemonMessage::ClientShellFocus { focused: true } => break,
            DaemonMessage::ClientShellPaneInput { pane_id, events } => {
                panic!("unexpected ClientShellPaneInput for {pane_id}: {events:?}");
            }
            _ => {}
        }
    }
}

#[gpui::test]
fn background_chat_start_delivers_line_through_public_api_without_shell_input(
    cx: &mut gpui::TestAppContext,
) {
    let mut peer = MockPeer::advertising(&["tab.create"]);
    let (view, cx) = cx.add_window_view(fixture_window);
    let requests = cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            super::start::local_window(view, &peer, cx);
            let requests = mock_api_server(view, r#"{"id":"sheprd","result":{"type":"ok"}}"#);
            view.start_chat_with_focus(Agent::Claude, None, None, false)
                .unwrap();
            requests
        })
    });
    let tab = peer.request();
    assert_eq!(tab["method"], "tab.create");
    assert_eq!(tab["params"]["focus"], false);
    let created = json!({"result":{"type":"tab_created",
        "tab":{"tab_id":"w1:t9"},"root_pane":{"pane_id":"w1:p9"}}});
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            let id = tab["id"].as_str().unwrap().to_owned();
            view.live.script_response = Some((id, Some(Ok(created))));
            view.poll_chat_start(cx);
            assert!(!view.chat_starting());
            assert!(view.pending_navigation.is_none());
            assert!(view.flash.is_none(), "{:?}", view.flash);
        })
    });
    cx.run_until_parked();
    cx.update(|_, cx| {
        view.read_with(cx, |view, _| {
            assert!(view.pending_navigation.is_none());
            assert!(view.flash.is_none(), "{:?}", view.flash);
        })
    });
    let expected_line = command_line(Agent::Claude, AgentChoice::Fixed, None);
    let requests = requests.lock().unwrap();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0]["method"], "pane.send_input");
    assert_eq!(requests[0]["params"]["pane_id"], "w1:p9");
    assert_eq!(requests[0]["params"]["text"], expected_line);
    assert_eq!(requests[0]["params"]["keys"], json!(["Enter"]));
    assert_no_shell_pane_input(&mut peer);
}

#[gpui::test]
fn background_chat_start_failure_flashes_and_discards_brief(cx: &mut gpui::TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let brief_path = dir.path().join("sheprd-brief-fail.md");
    std::fs::write(&brief_path, "do the task").unwrap();
    let mut peer = MockPeer::advertising(&["tab.create"]);
    let (view, cx) = cx.add_window_view(fixture_window);
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            super::start::local_window(view, &peer, cx);
            mock_api_server(
                view,
                r#"{"id":"sheprd","error":{"code":"pane_not_found","message":"pane w1:p9 not found"}}"#,
            );
            view.chats.brief = Some(Brief {
                endpoint: "00112233445566778899aabbccddeeff".parse().unwrap(),
                parent: None,
                file: brief_path.clone(),
                from: Some(Agent::Claude),
            });
            view.start_chat_with_focus(Agent::Codex, None, None, false)
                .unwrap();
            view.chats.brief = None;
        })
    });
    let tab = peer.request();
    let created = json!({"result":{"type":"tab_created",
        "tab":{"tab_id":"w1:t9"},"root_pane":{"pane_id":"w1:p9"}}});
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            let id = tab["id"].as_str().unwrap().to_owned();
            view.live.script_response = Some((id, Some(Ok(created))));
            view.poll_chat_start(cx);
        })
    });
    cx.run_until_parked();
    cx.update(|_, cx| {
        view.read_with(cx, |view, _| {
            assert!(
                view.flash.is_some(),
                "failed background delivery must flash"
            );
        })
    });
    assert!(
        !brief_path.exists(),
        "brief file must be discarded when background delivery fails"
    );
    assert_no_shell_pane_input(&mut peer);
}

#[gpui::test]
fn background_convert_delivers_resume_line_through_public_api(cx: &mut gpui::TestAppContext) {
    let mut peer = MockPeer::advertising(&[]);
    let (view, cx) = cx.add_window_view(fixture_window);
    let requests = cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            super::start::local_window(view, &peer, cx);
            let requests = mock_api_server(view, r#"{"id":"sheprd","result":{"type":"ok"}}"#);
            let endpoint = &view.endpoints[view.selected_endpoint];
            let scope = Scope {
                target: endpoint.connection.target.clone(),
                boot: view.live.snapshot.as_ref().unwrap().boot_id.clone(),
                selection: view.selection_epoch,
                connection: endpoint.generation,
            };
            // `w1:p9` is not in the focused tab (`w1:t1`), so it is a background pane.
            let (job, worker, _cancelled) = Job::waiting("w1:p9", scope);
            worker.send(Ok("resume line".to_owned())).unwrap();
            view.chats.converting = Some(job);
            view.poll_chat_convert(cx);
            assert!(view.chats.converting.is_none());
            requests
        })
    });
    cx.run_until_parked();
    cx.update(|_, cx| {
        view.read_with(cx, |view, _| {
            assert!(view.flash.is_none(), "{:?}", view.flash);
        })
    });
    let requests = requests.lock().unwrap();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0]["method"], "pane.send_input");
    assert_eq!(requests[0]["params"]["pane_id"], "w1:p9");
    assert_eq!(requests[0]["params"]["text"], "resume line");
    assert_eq!(requests[0]["params"]["keys"], json!(["Enter"]));
    assert_no_shell_pane_input(&mut peer);
}

#[gpui::test]
fn pane_viewed_matches_herdr_shell_view_gate(cx: &mut gpui::TestAppContext) {
    let peer = MockPeer::advertising(&[]);
    let (view, cx) = cx.add_window_view(fixture_window);
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            super::start::local_window(view, &peer, cx);
            let mut snapshot = (*view.live.snapshot.as_ref().unwrap().as_ref()).clone();
            snapshot.panes.push(ClientShellPane {
                pane_id: "w1:p2".into(),
                workspace_id: "w1".into(),
                tab_id: "w1:t1".into(),
                label: None,
                cwd: None,
                foreground_cwd: None,
                focused: false,
                right_click_passthrough: false,
            });
            snapshot.panes.push(ClientShellPane {
                pane_id: "w1:p9".into(),
                workspace_id: "w1".into(),
                tab_id: "w1:t9".into(),
                label: None,
                cwd: None,
                foreground_cwd: None,
                focused: false,
                right_click_passthrough: false,
            });
            view.live.snapshot = Some(Arc::new(snapshot.clone()));
            assert!(view.pane_viewed("w1:p1"));
            assert!(view.pane_viewed("w1:p2"));
            assert!(!view.pane_viewed("w1:p9"));

            // Zooming the focused tab hides sibling panes from `shell_client_views_pane`.
            let mut zoomed = snapshot;
            zoomed.tabs[0].zoomed = true;
            view.live.snapshot = Some(Arc::new(zoomed));
            assert!(view.pane_viewed("w1:p1"));
            assert!(!view.pane_viewed("w1:p2"));

            // An open popup blocks all `ClientShellPaneInput` for the client's tab.
            let mut surface = (*view.live.surface.as_ref().unwrap().as_ref()).clone();
            surface.popup = Some(Box::new(ClientShellPopupSurface {
                terminal_id: "popup-1".into(),
                title: "Popup".into(),
                width: None,
                height: None,
                frame: FrameData {
                    width: 40,
                    height: 10,
                    cells: vec![],
                    cursor: None,
                    hyperlinks: vec![],
                    graphics: vec![],
                },
                mouse_reporting: false,
                sgr_pixel_mouse: false,
                pixel_width: 0,
                pixel_height: 0,
            }));
            view.live.surface = Some(Arc::new(surface));
            assert!(!view.pane_viewed("w1:p1"));
        })
    });
}

#[gpui::test]
fn background_line_aborts_when_daemon_boot_changes_before_delivery(cx: &mut gpui::TestAppContext) {
    let mut peer = MockPeer::advertising(&["tab.create"]);
    let (view, cx) = cx.add_window_view(fixture_window);
    let requests = cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            super::start::local_window(view, &peer, cx);
            let requests = mock_api_server(view, r#"{"id":"sheprd","result":{"type":"ok"}}"#);
            view.start_chat_with_focus(Agent::Claude, None, None, false)
                .unwrap();
            requests
        })
    });
    let tab = peer.request();
    let created = json!({"result":{"type":"tab_created",
        "tab":{"tab_id":"w1:t9"},"root_pane":{"pane_id":"w1:p9"}}});
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            // Simulate the daemon restarting to a new boot in the inbox after
            // `tab.create` answered, before the background worker delivers.
            let mut restarted = (*view.live.snapshot.as_ref().unwrap().as_ref()).clone();
            restarted.boot_id = "boot-v2".into();
            view.endpoints[0].connection.inbox.lock().unwrap().snapshot = Some(Arc::new(restarted));
            let id = tab["id"].as_str().unwrap().to_owned();
            view.live.script_response = Some((id, Some(Ok(created))));
            view.poll_chat_start(cx);
        })
    });
    cx.run_until_parked();
    cx.update(|_, cx| {
        view.read_with(cx, |view, _| {
            assert!(
                view.flash.is_some(),
                "stale boot must fail and flash instead of typing into the new daemon"
            );
        })
    });
    assert!(
        requests.lock().unwrap().is_empty(),
        "stale boot must not send pane.send_input to the replacement daemon"
    );
    assert_no_shell_pane_input(&mut peer);
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
#[gpui::test]
fn background_line_aborts_when_local_daemon_peer_pid_changes(cx: &mut gpui::TestAppContext) {
    use std::sync::atomic::Ordering;

    let mut peer = MockPeer::advertising(&["tab.create"]);
    let (view, cx) = cx.add_window_view(fixture_window);
    let requests = cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            super::start::local_window(view, &peer, cx);
            let requests = mock_api_server(view, r#"{"id":"sheprd","result":{"type":"ok"}}"#);
            // Expected PID does not match the mock API stream's peer PID.
            view.endpoints[0]
                .connection
                .local_daemon_pid
                .store(u32::MAX, Ordering::Release);
            view.start_chat_with_focus(Agent::Claude, None, None, false)
                .unwrap();
            requests
        })
    });
    let tab = peer.request();
    let created = json!({"result":{"type":"tab_created",
        "tab":{"tab_id":"w1:t9"},"root_pane":{"pane_id":"w1:p9"}}});
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            let id = tab["id"].as_str().unwrap().to_owned();
            view.live.script_response = Some((id, Some(Ok(created))));
            view.poll_chat_start(cx);
        })
    });
    cx.run_until_parked();
    cx.update(|_, cx| {
        view.read_with(cx, |view, _| {
            assert!(
                view.flash.is_some(),
                "mismatched peer PID must fail and flash"
            );
        })
    });
    assert!(
        requests.lock().unwrap().is_empty(),
        "mismatched peer PID must abort before writing pane.send_input"
    );
    assert_no_shell_pane_input(&mut peer);
}

#[gpui::test]
fn late_background_restore_failure_does_not_release_newer_claim(cx: &mut gpui::TestAppContext) {
    use crate::chat::restore::{Outcome, plan::Scope as RestoreScope};
    use sheprd_chat_protocol::restore::{self, Record};
    use std::{
        path::PathBuf,
        sync::mpsc,
        time::{Duration, Instant},
    };

    let dir = tempfile::tempdir().unwrap();
    let endpoint: sheprd_chat_protocol::EndpointId =
        "0123456789abcdef0123456789abcdef".parse().unwrap();
    let record = Record {
        adapter: false,
        agent: Agent::Claude,
        cwd: PathBuf::from(if cfg!(windows) { r"C:\work" } else { "/work" }),
        endpoint: endpoint.clone(),
        pane: "w1:p9".into(),
        session: "0c6f0c39-3c1e-4b7e-9a51-6d1b8e2d7f10".into(),
        socket: PathBuf::from(if cfg!(windows) {
            r"C:\herdr\herdr.sock"
        } else {
            "/tmp/herdr.sock"
        }),
        thread: None,
    };
    record.write(dir.path()).unwrap();
    assert!(restore::claim(dir.path(), &endpoint).unwrap());

    let peer = MockPeer::advertising(&[]);
    let (view, cx) = cx.add_window_view(fixture_window);
    let now = Instant::now();
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            super::start::local_window(view, &peer, cx);
            // Add the background pane `w1:p9` to the snapshot so `free` passes,
            // while `w1:p1` stays focused so `w1:p9` uses background delivery.
            let mut snapshot = (*view.live.snapshot.as_ref().unwrap().as_ref()).clone();
            snapshot.panes.push(ClientShellPane {
                pane_id: "w1:p9".into(),
                workspace_id: "w1".into(),
                tab_id: "w1:t9".into(),
                label: None,
                cwd: Some("/work".into()),
                foreground_cwd: None,
                focused: false,
                right_click_passthrough: false,
            });
            let snapshot = Arc::new(snapshot);
            view.live.snapshot = Some(snapshot.clone());
            view.endpoints[0].connection.inbox.lock().unwrap().snapshot = Some(snapshot);

            view.endpoints[0].connection.api_stream = Some(Arc::new(|| {
                Err(std::io::Error::new(
                    std::io::ErrorKind::ConnectionRefused,
                    "simulated late timeout",
                ))
            }));

            let scope = RestoreScope {
                boot: "boot-v1".into(),
                connection: view.endpoints[0].generation,
                selection: view.selection_epoch,
            };
            let (tx, rx) = mpsc::sync_channel(1);
            tx.send(Outcome::Claimed {
                at: now,
                claimed: vec![(record.clone(), "resume line".into())],
                next: None,
                scope,
            })
            .unwrap();
            view.chats.restore.job = Some(rx);
            // Spawns the pending background API delivery and records `Typed`.
            view.finish_chat_restore(dir.path(), true, now, cx);
            assert_eq!(view.chats.restore.typed.len(), 1);
            // Before the background API call finishes, switching endpoints
            // settles and returns this attempt's claim immediately.
            view.settle_typed_chats(dir.path(), None, now);
            assert!(view.chats.restore.typed.is_empty());
        })
    });

    // Wait for `settle_typed_chats`'s detached unclaim, then simulate another
    // window taking a fresh claim on the same record before the stale failure
    // callback runs.
    let deadline = Instant::now() + Duration::from_secs(5);
    while restore::claimed_path(dir.path(), &endpoint).exists() {
        assert!(Instant::now() < deadline, "settle did not return the claim");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(restore::claim(dir.path(), &endpoint).unwrap());

    // Now drive the pending stale API attempt to failure and run its callback.
    cx.run_until_parked();

    assert!(
        restore::claimed_path(dir.path(), &endpoint).exists(),
        "a late failure from an already-settled attempt must not release another window's claim"
    );

    // By contrast, when the attempt is still owned by this window, a failed
    // background delivery removes its `Typed` entry and returns the claim.
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            let scope = RestoreScope {
                boot: "boot-v1".into(),
                connection: view.endpoints[0].generation,
                selection: view.selection_epoch,
            };
            let (tx, rx) = mpsc::sync_channel(1);
            tx.send(Outcome::Claimed {
                at: now,
                claimed: vec![(record, "resume line".into())],
                next: None,
                scope,
            })
            .unwrap();
            view.chats.restore.job = Some(rx);
            view.finish_chat_restore(dir.path(), true, now, cx);
            assert_eq!(view.chats.restore.typed.len(), 1);
        })
    });
    cx.run_until_parked();
    cx.update(|_, cx| {
        view.read_with(cx, |view, _| {
            assert!(view.chats.restore.typed.is_empty());
        })
    });
    assert!(
        !restore::claimed_path(dir.path(), &endpoint).exists(),
        "an owned failed delivery must return its claim"
    );
}

/// Installs an in-memory mock Herdr public API server answering requests in
/// sequence from `replies`, returning every captured JSON request.
fn mock_api_sequence(
    view: &mut SheprdWindow,
    replies: Vec<&'static str>,
) -> Arc<Mutex<Vec<Value>>> {
    let requests = Arc::new(Mutex::new(Vec::new()));
    let captured = requests.clone();
    let queue = Arc::new(Mutex::new(std::collections::VecDeque::from(replies)));
    view.endpoints[0].connection.api_stream = Some(Arc::new(move || {
        let (client, mut server) = sheprd_client::Stream::pair()?;
        let captured = captured.clone();
        let reply = queue
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or(r#"{"id":"sheprd","result":{"type":"ok"}}"#);
        std::thread::spawn(move || {
            let mut line = String::new();
            if BufReader::new(&mut server).read_line(&mut line).is_ok()
                && let Ok(value) = serde_json::from_str::<Value>(&line)
            {
                captured.lock().unwrap().push(value);
            }
            let _ = server.write_all(reply.as_bytes());
            let _ = server.write_all(b"\n");
            let _ = server.flush();
        });
        Ok(client)
    }));
    requests
}

#[gpui::test]
fn remote_background_chat_verifies_terminal_id_and_aborts_on_restart(
    cx: &mut gpui::TestAppContext,
) {
    let ssh_target = || sheprd_client::ConnectTarget::Ssh {
        target: "host".into(),
        session: "default".into(),
    };

    // Matching terminal_id: `pane.get` succeeds, then `pane.send_input` runs.
    let mut peer = MockPeer::advertising(&["tab.create"]);
    let (view, cx) = cx.add_window_view(fixture_window);
    let requests = cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            super::start::local_window(view, &peer, cx);
            view.endpoints[0].connection.target = ssh_target();
            let requests = mock_api_sequence(
                view,
                vec![
                    r#"{"id":"sheprd","result":{"type":"pane_info","pane":{"pane_id":"w1:p9","terminal_id":"term_1"}}}"#,
                    r#"{"id":"sheprd","result":{"type":"ok"}}"#,
                ],
            );
            view.start_chat_with_focus(Agent::Claude, None, None, false)
                .unwrap();
            requests
        })
    });
    let tab = peer.request();
    let created = json!({"result":{"type":"tab_created",
        "tab":{"tab_id":"w1:t9"},"root_pane":{"pane_id":"w1:p9","terminal_id":"term_1"}}});
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            let id = tab["id"].as_str().unwrap().to_owned();
            view.live.script_response = Some((id, Some(Ok(created))));
            view.poll_chat_start(cx);
        })
    });
    cx.run_until_parked();
    cx.update(|_, cx| {
        view.read_with(cx, |view, _| {
            assert!(view.flash.is_none(), "{:?}", view.flash);
        })
    });
    {
        let requests = requests.lock().unwrap();
        assert_eq!(requests.len(), 2);
        assert_eq!(requests[0]["method"], "pane.get");
        assert_eq!(requests[0]["params"]["pane_id"], "w1:p9");
        assert_eq!(requests[1]["method"], "pane.send_input");
        assert_eq!(requests[1]["params"]["pane_id"], "w1:p9");
    }
    assert_no_shell_pane_input(&mut peer);

    // Restarted remote daemon: `pane.get` returns a fresh `terminal_id`, so
    // `pane.send_input` is never sent.
    let mut peer = MockPeer::advertising(&["tab.create"]);
    let (view, cx) = cx.add_window_view(fixture_window);
    let requests = cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            super::start::local_window(view, &peer, cx);
            view.endpoints[0].connection.target = ssh_target();
            let requests = mock_api_sequence(
                view,
                vec![
                    r#"{"id":"sheprd","result":{"type":"pane_info","pane":{"pane_id":"w1:p9","terminal_id":"term_restarted"}}}"#,
                ],
            );
            view.start_chat_with_focus(Agent::Claude, None, None, false)
                .unwrap();
            requests
        })
    });
    let tab = peer.request();
    let created = json!({"result":{"type":"tab_created",
        "tab":{"tab_id":"w1:t9"},"root_pane":{"pane_id":"w1:p9","terminal_id":"term_1"}}});
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            let id = tab["id"].as_str().unwrap().to_owned();
            view.live.script_response = Some((id, Some(Ok(created))));
            view.poll_chat_start(cx);
        })
    });
    cx.run_until_parked();
    cx.update(|_, cx| {
        view.read_with(cx, |view, _| {
            assert!(
                view.flash.is_some(),
                "changed remote terminal_id must fail and flash"
            );
        })
    });
    {
        let requests = requests.lock().unwrap();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0]["method"], "pane.get");
    }
    assert_no_shell_pane_input(&mut peer);

    // Remote target without a `terminal_id` refuses immediately without sending.
    let mut peer = MockPeer::advertising(&["tab.create"]);
    let (view, cx) = cx.add_window_view(fixture_window);
    let requests = cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            super::start::local_window(view, &peer, cx);
            view.endpoints[0].connection.target = ssh_target();
            let requests = mock_api_sequence(view, vec![]);
            view.start_chat_with_focus(Agent::Claude, None, None, false)
                .unwrap();
            requests
        })
    });
    let tab = peer.request();
    let created = json!({"result":{"type":"tab_created",
        "tab":{"tab_id":"w1:t9"},"root_pane":{"pane_id":"w1:p9"}}});
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            let id = tab["id"].as_str().unwrap().to_owned();
            view.live.script_response = Some((id, Some(Ok(created))));
            view.poll_chat_start(cx);
        })
    });
    cx.run_until_parked();
    cx.update(|_, cx| {
        view.read_with(cx, |view, _| {
            assert!(view.flash.is_some());
        })
    });
    assert!(requests.lock().unwrap().is_empty());
    assert_no_shell_pane_input(&mut peer);
}
