//! In a narrow pane the tool pane's header wraps its counts rather than
//! push the By tool / Timeline switch out of the card.
use super::{
    overlay::{attach_with, open},
    *,
};
use gpui::{TestAppContext, px, size};
use sheprd_chat_protocol::{Tool, ToolKind, ToolStatus};
use sheprd_client::ConnectTarget;

fn call(id: u64, title: &str, status: ToolStatus) -> Entry {
    Entry {
        id: EntryId(id),
        kind: EntryKind::Tool(Tool {
            call_id: format!("call-{id}"),
            title: title.into(),
            content: vec![],
            locations: vec![],
            parent: None,
            started_ms: None,
            kind: ToolKind::Execute,
            status,
        }),
    }
}

#[gpui::test]
fn a_narrow_pane_keeps_both_views_in_reach(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    view.update(cx, |view, cx| {
        view.sidebar_width = Some(150.);
        view.config.sidebar_style.activity_bar = false;
        // Large text makes the header's counts wider than the pane.
        view.config.terminal.size = 24.;
        cx.notify();
    });
    cx.simulate_resize(size(px(520.), px(860.)));
    cx.run_until_parked();
    let program = Program::new();
    let mut transcript = Transcript::new("Pi");
    transcript.entries = vec![
        call(1, "git status", ToolStatus::Completed),
        call(2, "cargo check", ToolStatus::Failed),
        call(3, "bun test", ToolStatus::Pending),
        call(4, "cargo test", ToolStatus::InProgress),
    ];
    transcript.status = Status::Working;
    let _stream = attach_with(
        &view,
        &program,
        ServerMessage::Snapshot {
            cursor: cursor(1, 0),
            transcript: Box::new(transcript),
        },
        cx,
    );
    let card = cx.debug_bounds("chat-tool-pane").unwrap();
    let header = cx.debug_bounds("chat-tools-header").unwrap();
    for mode in ["chat-tools-mode-false", "chat-tools-mode-true"] {
        let tab = cx.debug_bounds(mode).unwrap();
        assert!(
            tab.right() <= card.right() && tab.left() >= card.left(),
            "{mode} {tab:?} leaves the card {card:?}"
        );
        assert!(tab.size.width > px(0.), "{mode} has no width");
        assert!(tab.bottom() <= header.bottom(), "{mode} leaves the header");
    }
    assert!(
        header.size.height > cx.debug_bounds("chat-tools-mode-true").unwrap().size.height * 2.,
        "the counts did not wrap: {header:?}"
    );
}
