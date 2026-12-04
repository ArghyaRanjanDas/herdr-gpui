use super::{
    overlay::{attach_with, open, poll},
    *,
};
use crate::{chat::session::Session, sidebar::layout_tests::full_draw};
use gpui::{Modifiers, TestAppContext};
use sheprd_chat_protocol::{Command, HistoryCursor, HistoryPage, HistoryRequest};
use sheprd_client::ConnectTarget;

#[gpui::test]
fn intervening_live_snapshots_do_not_consume_a_pending_history_placement(cx: &mut TestAppContext) {
    for older in [true, false] {
        let (view, _peer, cx) = open(cx, ConnectTarget::Local);
        let program = Program::new();
        let mut stream = attach_with(&view, &program, page(cursor(1, 0), 41, 80, false), cx);
        let requested = view.update(cx, |view, _| {
            let pane = view.chats.pane_mut("w1:p1").unwrap();
            let history = pane.session.transcript().history.as_ref().unwrap();
            let request = if older {
                HistoryRequest::Older {
                    cursor: history.older.unwrap(),
                }
            } else {
                HistoryRequest::Newer {
                    cursor: history.newer.unwrap(),
                }
            };
            pane.list.scroll_to(gpui::ListOffset::default());
            pane.glide.pause();
            assert!(pane.read_history(request));
            request
        });
        let Some(ClientMessage::Command { id, .. }) = read(&mut stream) else {
            panic!("history request")
        };
        // This snapshot was queued before the peer processed our page read.
        send(&mut stream, &page(cursor(1, 1), 41, 81, true));
        wait_until(|| {
            poll(&view, &program, cx);
            view.read_with(cx, |view, _| {
                view.chats.pane("w1:p1").unwrap().session.snapshots() == 2
            })
        });
        view.read_with(cx, |view, _| {
            assert_eq!(
                view.chats.pane("w1:p1").unwrap().history_move,
                Some(requested)
            );
        });
        send(
            &mut stream,
            &if older {
                page(cursor(2, 0), 1, 40, false)
            } else {
                page(cursor(2, 0), 81, 120, false)
            },
        );
        send(&mut stream, &ServerMessage::Ack { id, rejected: None });
        wait_until(|| {
            poll(&view, &program, cx);
            view.read_with(cx, |view, _| {
                view.chats.pane("w1:p1").unwrap().session.snapshots() == 3
            })
        });
        view.read_with(cx, |view, _| {
            let pane = view.chats.pane("w1:p1").unwrap();
            assert!(pane.history_move.is_none());
            assert!(pane.glide.stopped());
            let top = pane.list.logical_scroll_top();
            if older {
                assert!(top.item_ix > 0, "older page remains at its newer seam");
            } else {
                assert_eq!((top.item_ix, top.offset_in_item), (0, gpui::px(0.)));
            }
        });
    }
}

fn page(at: Cursor, first: u64, last: u64, live: bool) -> ServerMessage {
    let mut message = snapshot(
        at,
        (first..=last)
            .map(|id| agent(id, "Earlier conversation line."))
            .collect(),
    );
    if let ServerMessage::Snapshot { transcript, .. } = &mut message {
        transcript.read_only = true;
        transcript.history = Some(HistoryPage {
            older: Some(HistoryCursor {
                epoch: epoch(9),
                offset: first,
            }),
            newer: (!live).then_some(HistoryCursor {
                epoch: epoch(9),
                offset: last,
            }),
            is_live: live,
        });
    }
    message
}

#[test]
fn history_is_the_only_command_a_capable_read_only_session_accepts() {
    let mut session = Session::default();
    session.receive(welcome()).unwrap();
    session.receive(page(cursor(1, 0), 10, 40, true)).unwrap();
    assert!(matches!(
        session.submit(Command::Cancel),
        Err(Error::ReadOnly)
    ));
    let message = session
        .submit(Command::ReadHistory {
            page: HistoryRequest::Latest,
        })
        .unwrap();
    assert!(session.history_pending());
    let ClientMessage::Command { id, .. } = message else {
        panic!("command")
    };
    session
        .receive(ServerMessage::Ack { id, rejected: None })
        .unwrap();
    assert!(!session.history_pending());
}

#[gpui::test]
fn explicit_older_scroll_is_debounced_and_latest_returns_to_live(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let mut stream = attach_with(&view, &program, page(cursor(1, 0), 41, 80, true), cx);
    view.update(cx, |view, _| {
        let pane = view.chats.pane_mut("w1:p1").unwrap();
        assert!(
            !pane.session.history_pending(),
            "initial layout never pages"
        );
        pane.list.scroll_to(gpui::ListOffset::default());
        pane.glide.user_scrolled();
    });
    cx.update(|window, cx| full_draw(window, cx).clear(cx));
    let bounds = view.read_with(cx, |view, _| {
        view.chats.pane("w1:p1").unwrap().list.viewport_bounds()
    });
    let wheel = gpui::ScrollEvent {
        position: bounds.center(),
        delta: gpui::ScrollDelta::Pixels(gpui::point(gpui::px(0.), gpui::px(100.))),
        ..Default::default()
    };
    cx.simulate_event(wheel.clone());
    cx.simulate_event(wheel);
    let Some(ClientMessage::Command {
        id,
        command:
            Command::ReadHistory {
                page: HistoryRequest::Older { cursor: requested },
            },
    }) = read(&mut stream)
    else {
        panic!("older request")
    };
    assert_eq!(requested.offset, 41);
    send(&mut stream, &page(cursor(1, 1), 1, 40, false));
    send(&mut stream, &ServerMessage::Ack { id, rejected: None });
    wait_until(|| {
        poll(&view, &program, cx);
        view.read_with(cx, |view, _| {
            view.chats.pane("w1:p1").unwrap().history_browsing()
        })
    });
    cx.update(|window, cx| full_draw(window, cx).clear(cx));
    let button = cx.debug_bounds("chat-history-latest").unwrap();
    cx.simulate_click(button.center(), Modifiers::default());
    let Some(ClientMessage::Command {
        id,
        command: Command::ReadHistory {
            page: HistoryRequest::Latest,
        },
    }) = read(&mut stream)
    else {
        panic!("latest, without a duplicate older request")
    };
    send(&mut stream, &page(cursor(1, 2), 41, 80, true));
    send(&mut stream, &ServerMessage::Ack { id, rejected: None });
    wait_until(|| {
        poll(&view, &program, cx);
        view.read_with(cx, |view, _| {
            !view.chats.pane("w1:p1").unwrap().history_browsing()
        })
    });
    view.read_with(cx, |view, _| {
        let pane = view.chats.pane("w1:p1").unwrap();
        assert!(!pane.glide.stopped());
        assert_eq!(pane.list.item_count(), 40);
    });
}

#[gpui::test]
fn snapshots_and_retention_keep_the_readers_anchor_or_the_oldest_survivor(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let mut stream = attach_with(&view, &program, page(cursor(1, 0), 1, 80, true), cx);
    view.update(cx, |view, _| {
        let pane = view.chats.pane_mut("w1:p1").unwrap();
        pane.list.scroll_to(gpui::ListOffset {
            item_ix: 25,
            offset_in_item: gpui::px(7.),
        });
        pane.glide.pause();
    });
    send(&mut stream, &page(cursor(1, 1), 11, 90, true));
    wait_until(|| {
        poll(&view, &program, cx);
        view.read_with(cx, |view, _| {
            view.chats.pane("w1:p1").unwrap().session.snapshots() == 2
        })
    });
    view.read_with(cx, |view, _| {
        let pane = view.chats.pane("w1:p1").unwrap();
        let top = pane.list.logical_scroll_top();
        assert_eq!((top.item_ix, top.offset_in_item), (15, gpui::px(7.)));
        assert!(pane.glide.stopped());
    });
    // The bounded window can lose the row being read. Never reinterpret that
    // as a request to follow the newest output.
    send(
        &mut stream,
        &change(
            Change::Truncate {
                before: EntryId(40),
            },
            cursor(1, 2),
        ),
    );
    wait_until(|| {
        poll(&view, &program, cx);
        view.read_with(cx, |view, _| {
            view.chats
                .pane("w1:p1")
                .unwrap()
                .session
                .transcript()
                .entries[0]
                .id
                == EntryId(40)
        })
    });
    view.read_with(cx, |view, _| {
        let pane = view.chats.pane("w1:p1").unwrap();
        let top = pane.list.logical_scroll_top();
        assert_eq!((top.item_ix, top.offset_in_item), (0, gpui::px(0.)));
        assert!(pane.glide.stopped());
    });
}
