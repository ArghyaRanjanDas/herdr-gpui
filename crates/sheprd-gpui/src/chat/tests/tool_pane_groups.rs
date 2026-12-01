//! By tool groups commands by the program they run, so an agent that runs
//! everything through one shell tool still shows what it did.
use super::*;
use crate::chat::tool_pane::{Row, ToolPane, View};
use sheprd_chat_protocol::{Tool, ToolKind, ToolStatus};

fn call(id: u64, kind: ToolKind, title: &str) -> Entry {
    Entry {
        id: EntryId(id),
        kind: EntryKind::Tool(Tool {
            call_id: format!("call-{id}"),
            title: title.into(),
            content: vec![],
            locations: vec![],
            parent: None,
            started_ms: None,
            kind,
            status: ToolStatus::Completed,
        }),
    }
}

/// Each group's kind, how many calls it has, and its newest call's index.
fn groups(transcript: &Transcript) -> Vec<(ToolKind, usize, usize)> {
    let mut pane = ToolPane::default();
    pane.sync(transcript);
    let calls = &pane.turns[&EntryId(1)];
    let view = View::default();
    (0..calls.len(&view))
        .filter_map(|row| match calls.row(row, &view) {
            Some(Row::Group(group, n, last, _)) => Some((group.kind, n, last)),
            _ => None,
        })
        .collect()
}

#[test]
fn commands_group_by_the_program_they_run() {
    let mut transcript = Transcript::new("Pi");
    transcript.entries = vec![
        call(1, ToolKind::Execute, "git status"),
        call(2, ToolKind::Execute, "`bun run typecheck`"),
        call(3, ToolKind::Read, "src/lib.rs"),
        call(4, ToolKind::Execute, "cd /tmp/feat && git diff"),
        call(5, ToolKind::Execute, "bun test"),
        call(6, ToolKind::Execute, "for i in 1 2; do echo $i; done"),
    ];
    assert_eq!(
        groups(&transcript),
        vec![
            (ToolKind::Execute, 2, 3),
            (ToolKind::Execute, 2, 4),
            (ToolKind::Read, 1, 2),
            (ToolKind::Execute, 1, 5),
        ]
    );
}

#[test]
fn other_kinds_still_group_by_kind() {
    let mut transcript = Transcript::new("Claude");
    transcript.entries = vec![
        call(1, ToolKind::Read, "git status"),
        call(2, ToolKind::Read, "bun test"),
    ];
    assert_eq!(groups(&transcript), vec![(ToolKind::Read, 2, 1)]);
}
