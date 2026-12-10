use super::*;
use crate::control::protocol::chat::HistoryAction;
use sheprd_chat_protocol::{
    Cursor, HistoryCursor, HistoryPage, ServerMessage, Transcript, VERSION,
};

#[gpui::test]
fn history_reports_capability_without_claiming_a_disconnected_read_was_queued(
    cx: &mut gpui::TestAppContext,
) {
    let (view, cx) = cx.add_window_view(fixture_window);
    view.update(cx, |view, _| {
        view.chats.reconcile(
            vec![crate::chat::Target {
                endpoint: "0123456789abcdef0123456789abcdef".parse().unwrap(),
                existing: None,
                pane_id: "w1:p1".into(),
                route: crate::chat::Route::Local,
                surface: crate::chat::Surface::Herdr,
            }],
            std::time::Instant::now(),
            &mut |_, _, _| Err(crate::chat::Error::Closed),
        );
        let pane = view.chats.pane_mut("w1:p1").unwrap();
        pane.session
            .receive(ServerMessage::Welcome {
                agent: "Codex".into(),
                pane: Some("w1:p1".into()),
                version: VERSION,
            })
            .unwrap();
        let mut transcript = Transcript::new("Codex");
        transcript.read_only = true;
        transcript.history = Some(HistoryPage {
            older: Some(HistoryCursor {
                epoch: uuid::Uuid::from_u128(2),
                offset: 10,
            }),
            newer: None,
            is_live: true,
        });
        pane.session
            .receive(ServerMessage::Snapshot {
                cursor: Cursor {
                    epoch: uuid::Uuid::from_u128(1),
                    seq: 0,
                },
                transcript: Box::new(transcript),
            })
            .unwrap();
        let status = super::super::history::serve(view, "w1:p1", HistoryAction::Status);
        let Response::Chat {
            reply: Reply::History { info, requested },
        } = status
        else {
            panic!("history status")
        };
        assert!(info.supported && info.can_load_older);
        assert_eq!(info.is_live, Some(true));
        assert!(!info.attached && !info.pending && !requested);
        let unavailable = super::super::history::serve(view, "w1:p1", HistoryAction::Older);
        assert_eq!(code(&unavailable), Some(ErrorCode::Busy));
        assert!(!view.chats.pane("w1:p1").unwrap().session.history_pending());
        assert_eq!(
            code(&super::super::history::serve(
                view,
                "w1:missing",
                HistoryAction::Latest
            )),
            Some(ErrorCode::NotFound)
        );
    });
}

#[gpui::test]
fn a_native_chat_without_history_capability_refuses_navigation(cx: &mut gpui::TestAppContext) {
    let (view, cx) = cx.add_window_view(fixture_window);
    view.update(cx, |view, _| {
        view.chats.reconcile(
            vec![crate::chat::Target {
                endpoint: "0123456789abcdef0123456789abcdef".parse().unwrap(),
                existing: None,
                pane_id: "w1:p1".into(),
                route: crate::chat::Route::Local,
                surface: crate::chat::Surface::Herdr,
            }],
            std::time::Instant::now(),
            &mut |_, _, _| Err(crate::chat::Error::Closed),
        );
        for action in [
            HistoryAction::Older,
            HistoryAction::Newer,
            HistoryAction::Latest,
        ] {
            assert_eq!(
                code(&super::super::history::serve(view, "w1:p1", action)),
                Some(ErrorCode::Unsupported)
            );
        }
        assert!(!view.chats.pane("w1:p1").unwrap().session.history_pending());
    });
}
