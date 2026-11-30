//! The `steps` and `steps-open` cases: an edit and a long command running at
//! once, for the working row, with every step in full in the second case.
//! Run them with `HERDR_TEST_RICH_CHAT_WORKING` set.

use sheprd_chat_protocol::{Entry, EntryId, EntryKind, Tool, ToolKind, ToolStatus};

fn step(id: u64, kind: ToolKind, location: &str, started_ms: u64, title: &str) -> Entry {
    Entry {
        id: EntryId(id),
        kind: EntryKind::Tool(Tool {
            call_id: format!("call-{id}"),
            content: Vec::new(),
            kind,
            locations: vec![location.into()],
            parent: None,
            started_ms: Some(started_ms),
            status: ToolStatus::InProgress,
            title: title.into(),
        }),
    }
}

pub(super) fn entries(now_ms: u64) -> Vec<Entry> {
    vec![
        Entry {
            id: EntryId(1),
            kind: EntryKind::User {
                guest: None,
                text: "Keep the purpose type private.".into(), // i18n: data
                files: 0,
                note: None,
            },
        },
        step(
            2,
            ToolKind::Execute,
            "/Users/me/worktrees/server", // i18n: data
            now_ms.saturating_sub(9_000),
            "`sed -i '' 's/^export type ElementAgentPurpose = /type ElementAgentPurpose = /' apps/server/src/element-agent/purpose.ts`", // i18n: data
        ),
        step(
            3,
            ToolKind::Edit,
            "/Users/me/worktrees/server/apps/server/src/element-agent/purpose.ts", // i18n: data
            now_ms.saturating_sub(4_000),
            "Edit apps/server/src/element-agent/purpose.ts", // i18n: data
        ),
    ]
}

/// A working turn with repeated file reads for the five-line activity pane.
pub(super) fn tool_pane() -> Vec<Entry> {
    let mut entries =
        vec![
        Entry {
            id: EntryId(1),
            kind: EntryKind::User {
                guest: None,
                text: "The subject spills into the date column. Can you fix it?".into(), // i18n: data
                files: 0, note: None,
            },
        },
        Entry {
            id: EntryId(2),
            kind: EntryKind::Agent {
                text: "I’ll check how the message list divides space between the subject and date.".into(), // i18n: data
            },
        },
    ];
    let now = super::super::now_ms();
    // Commands go through one shell tool, as Pi runs them, and group by
    // program; one failed and the newest still runs.
    let calls = [
        (ToolKind::Read, "app/main.luau", ToolStatus::Completed),
        (ToolKind::Read, "src/columns.rs", ToolStatus::Completed),
        (ToolKind::Search, "subject_width", ToolStatus::Completed),
        (
            ToolKind::Execute,
            "git status --short", // i18n: data
            ToolStatus::Completed,
        ),
        (ToolKind::Read, "app/style.luau", ToolStatus::Completed),
        (ToolKind::Execute, "cargo check", ToolStatus::Failed), // i18n: data
        (ToolKind::Edit, "app/main.luau", ToolStatus::Completed),
        (ToolKind::Execute, "git diff --stat", ToolStatus::Completed), // i18n: data
        (
            ToolKind::Execute,
            "cd /Users/me/worktrees/mail-columns && cargo test columns", // i18n: data
            ToolStatus::InProgress,
        ),
    ];
    let last = calls.len() - 1;
    for (i, (kind, target, status)) in calls.into_iter().enumerate() {
        let started = now.saturating_sub(if i == last { 14_000 } else { 0 });
        let mut entry = step(i as u64 + 3, kind, target, started, target);
        if let EntryKind::Tool(tool) = &mut entry.kind {
            tool.status = status;
            if kind == ToolKind::Execute {
                tool.locations.clear();
            }
        }
        entries.push(entry);
    }
    entries
}
