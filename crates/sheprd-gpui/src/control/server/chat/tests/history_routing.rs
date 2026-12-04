use super::*;
use crate::{chat, control::protocol::chat::HistoryAction, sidebar::layout_tests};
use sheprd_backend::TerminalId;
use std::sync::Arc;

#[gpui::test]
fn history_uses_the_callers_core_terminal_and_honors_an_explicit_pane(
    cx: &mut gpui::TestAppContext,
) {
    let (view, cx) = cx.add_window_view(fixture_window);
    let window = cx.update(|window, _| window.window_handle().window_id().as_u64());
    view.update(cx, |view, _| {
        // The other conversation is focused; this caller remains in t7.
        let mut snapshot = layout_tests::snapshot(1);
        snapshot.focused_pane_id = Some("p0".into());
        view.live.snapshot = Some(Arc::new(snapshot));
        view.chats.reconcile(
            vec![
                chat::Target {
                    endpoint: uuid::Uuid::from_u128(1).into(),
                    existing: None,
                    pane_id: "core:t7".into(),
                    route: chat::Route::Local,
                    surface: chat::Surface::Core(TerminalId::new("t7").unwrap()),
                },
                chat::Target {
                    endpoint: uuid::Uuid::from_u128(2).into(),
                    existing: None,
                    pane_id: "p0".into(),
                    route: chat::Route::Local,
                    surface: chat::Surface::Herdr,
                },
            ],
            std::time::Instant::now(),
            &mut |_, _, _| Err(chat::Error::Closed),
        );
    });
    for (pane, expected) in [(None, "core:t7"), (Some("p0"), "p0")] {
        let response = cx.cx.update(|cx| {
            serve(
                Call {
                    caller: Caller {
                        window: Some(window),
                        terminal_id: Some("t7".into()),
                        ..Caller::default()
                    },
                    op: ChatOp::History {
                        action: HistoryAction::Status,
                        pane: pane.map(str::to_owned),
                    },
                },
                cx,
            )
        });
        let Response::Chat {
            reply: Reply::History { info, requested },
        } = response
        else {
            panic!("expected history status")
        };
        assert_eq!(info.pane_id, expected);
        assert!(!requested);
    }
}
