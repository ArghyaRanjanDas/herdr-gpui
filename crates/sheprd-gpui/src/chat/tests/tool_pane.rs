//! The compact projection draws the same calls while the turn is running
//! and behind its disclosure once it ends.
use super::{
    overlay::{attach_with, open, poll},
    *,
};
use gpui::{Modifiers, TestAppContext};
use sheprd_chat_protocol::{Tool, ToolKind, ToolStatus};
use sheprd_client::ConnectTarget;

fn read(id: u64) -> Entry {
    Entry {
        id: EntryId(id),
        kind: EntryKind::Tool(Tool {
            call_id: format!("read-{id}"),
            title: format!("file-{id}.rs"),
            content: vec![],
            locations: vec![],
            parent: None,
            started_ms: None,
            kind: ToolKind::Read,
            status: ToolStatus::Completed,
        }),
    }
}

#[gpui::test]
fn repeated_calls_share_one_live_row_and_fold_after_the_reply(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let mut transcript = Transcript::new("Claude");
    transcript.entries = (1..=8).map(read).collect();
    transcript.status = Status::Working;
    let mut stream = attach_with(
        &view,
        &program,
        ServerMessage::Snapshot {
            cursor: cursor(1, 0),
            transcript: Box::new(transcript),
        },
        cx,
    );
    let group = cx.debug_bounds("chat-tools-group-8").unwrap();
    assert!(cx.debug_bounds("chat-tool-1").is_none());
    cx.simulate_click(group.center(), Modifiers::default());
    poll(&view, &program, cx);
    let expanded = cx.debug_bounds("chat-tool-pane").unwrap();
    assert!(cx.debug_bounds("chat-tools-call-1").is_some());
    let timeline = cx.debug_bounds("chat-tools-mode-true").unwrap();
    cx.simulate_click(timeline.center(), Modifiers::default());
    poll(&view, &program, cx);
    assert_eq!(
        expanded.size.height,
        cx.debug_bounds("chat-tool-pane").unwrap().size.height
    );
    let last = cx.debug_bounds("chat-tools-call-8").unwrap();
    cx.simulate_click(last.center(), Modifiers::default());
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-tool-details-8").is_some());
    send(
        &mut stream,
        &change(
            Change::Push {
                entry: agent(9, "Done."),
            },
            cursor(1, 1),
        ),
    );
    send(
        &mut stream,
        &change(
            Change::Status {
                status: Status::Idle,
            },
            cursor(1, 2),
        ),
    );
    wait_until(|| {
        poll(&view, &program, cx);
        cx.debug_bounds("chat-tools-fold").is_some()
    });
    assert!(cx.debug_bounds("chat-tool-pane").is_none());
    assert!(cx.debug_bounds("chat-tool-details-8").is_none());
    let fold = cx.debug_bounds("chat-tools-fold").unwrap();
    cx.simulate_click(fold.center(), Modifiers::default());
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-tool-pane").is_some());
}

#[gpui::test]
fn reading_earlier_calls_pauses_the_live_timeline(cx: &mut TestAppContext) {
    use gpui::{ScrollDelta, ScrollEvent, point, px};
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let mut transcript = Transcript::new("Claude");
    transcript.entries = (1..=12).map(read).collect();
    transcript.status = Status::Working;
    let mut stream = attach_with(
        &view,
        &program,
        ServerMessage::Snapshot {
            cursor: cursor(1, 0),
            transcript: Box::new(transcript),
        },
        cx,
    );
    let timeline = cx.debug_bounds("chat-tools-mode-true").unwrap();
    cx.simulate_click(timeline.center(), Modifiers::default());
    poll(&view, &program, cx);
    let position = cx.debug_bounds("chat-tools-call-11").unwrap().center();
    cx.simulate_event(ScrollEvent {
        position,
        delta: ScrollDelta::Pixels(point(px(0.), px(130.))),
        ..Default::default()
    });
    poll(&view, &program, cx);
    let top = cx.debug_bounds("chat-tools-call-5").unwrap().top();
    send(
        &mut stream,
        &change(Change::Push { entry: read(13) }, cursor(1, 1)),
    );
    wait_until(|| {
        poll(&view, &program, cx);
        view.read_with(cx, |w, _| {
            w.chats
                .pane("w1:p1")
                .unwrap()
                .session
                .transcript()
                .entries
                .len()
                == 13
        })
    });
    assert_eq!(cx.debug_bounds("chat-tools-call-5").unwrap().top(), top);
    let latest = cx.debug_bounds("chat-tools-latest").unwrap();
    cx.simulate_click(latest.center(), Modifiers::default());
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-tools-call-13").is_some());
    send(
        &mut stream,
        &change(Change::Push { entry: read(14) }, cursor(1, 2)),
    );
    wait_until(|| {
        poll(&view, &program, cx);
        cx.debug_bounds("chat-tools-call-14").is_some()
    });
}

#[test]
fn grouped_status_keeps_live_work_and_failures_when_a_newer_call_finishes() {
    use crate::chat::{
        tool_pane::{Row, Tally, ToolPane, View},
        tool_state::ToolState,
    };
    use sheprd_chat_protocol::{Activity, ActivityKind, ActivityState};

    let mut transcript = Transcript::new("Claude");
    transcript.entries = (1..=3).map(read).collect();
    if let EntryKind::Tool(tool) = &mut transcript.entries[1].kind {
        tool.status = ToolStatus::Failed;
    }
    transcript.activities.push(Activity {
        call_id: "read-1".into(),
        detail: None,
        finished_ms: None,
        kind: ActivityKind::Other,
        label: "Background reader".into(),
        started_ms: 0,
        state: ActivityState::Running,
        stoppable: false,
    });
    let mut pane = ToolPane::default();
    let view = View::default();
    let key = EntryId(1);
    let tally = |pane: &ToolPane| match pane.turns[&key].row(0, &view) {
        Some(Row::Group(group, 3, 2, tally)) if group.kind == ToolKind::Read => tally,
        row => panic!("unexpected first row {row:?}"),
    };
    pane.sync(&transcript);
    let both = Tally {
        done: 1,
        failed: 1,
        running: 1,
        ..Tally::default()
    };
    assert_eq!(tally(&pane), both);
    assert_eq!(both.standing(), ToolState::Running);
    transcript.activities[0].state = ActivityState::Finished;
    pane.sync(&transcript);
    let failed = tally(&pane);
    assert_eq!((failed.running, failed.failed, failed.done), (0, 1, 2));
    assert_eq!(failed.standing(), ToolState::Failed);
    if let EntryKind::Tool(tool) = &mut transcript.entries[1].kind {
        tool.status = ToolStatus::Completed;
    }
    pane.sync(&transcript);
    assert_eq!(
        tally(&pane),
        Tally {
            done: 3,
            ..Tally::default()
        }
    );
    assert_eq!(pane.turns[&key].tally, tally(&pane));
}
