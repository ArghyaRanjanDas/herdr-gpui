//! A phone's close of a workspace Sheprd keeps, or deletion of its worktree.

use crate::control::{
    changes::AskId,
    layout::{Ask, Failure, HerdrCloseTarget, MAX_NAME, MAX_TERMINAL, Op},
};

fn ask(op: Op) -> Ask {
    Ask {
        id: AskId(1),
        tab: 0,
        terminal: String::new(),
        op,
    }
}

#[test]
fn a_workspace_change_names_its_workspace_within_bounds() {
    for op in [
        |workspace: String| Op::CloseWorkspace { workspace },
        |workspace: String| Op::RemoveWorktree {
            workspace,
            discard: false,
        },
    ] {
        assert!(ask(op("space-2".into())).valid());
        assert!(!ask(op(String::new())).valid());
        assert!(!ask(op("x".repeat(MAX_TERMINAL + 1))).valid());
    }
}

#[test]
fn workspace_changes_read_on_the_wire_as_named() {
    let wire = serde_json::to_value(Op::CloseWorkspace {
        workspace: "space-2".into(),
    })
    .unwrap();
    assert_eq!(
        wire,
        serde_json::json!({"close_workspace": {"workspace": "space-2"}})
    );
    let wire = serde_json::to_value(Op::RemoveWorktree {
        workspace: "space-2".into(),
        discard: false,
    })
    .unwrap();
    assert_eq!(
        wire,
        serde_json::json!({"remove_worktree": {"workspace": "space-2"}})
    );
}

#[test]
fn a_deletion_discards_changes_only_when_asked_and_an_older_ask_keeps_them() {
    let wire = serde_json::to_value(Op::RemoveWorktree {
        workspace: "space-2".into(),
        discard: true,
    })
    .unwrap();
    assert_eq!(
        wire,
        serde_json::json!({"remove_worktree": {"workspace": "space-2", "discard": true}})
    );
    let older: Op =
        serde_json::from_value(serde_json::json!({"remove_worktree": {"workspace": "space-2"}}))
            .unwrap();
    assert_eq!(
        older,
        Op::RemoveWorktree {
            workspace: "space-2".into(),
            discard: false,
        }
    );
}

#[test]
fn a_deletion_refusal_reads_as_itself_and_an_unknown_one_as_refused() {
    let dirty: Failure = serde_json::from_value(serde_json::json!("dirty")).unwrap();
    assert_eq!(dirty, Failure::Dirty);
    let gone: Failure = serde_json::from_value(serde_json::json!("not_worktree")).unwrap();
    assert_eq!(gone, Failure::NotWorktree);
    let newer: Failure = serde_json::from_value(serde_json::json!("from_the_future")).unwrap();
    assert_eq!(newer, Failure::Refused);
}

#[test]
fn herdr_workspace_closing_validates_bounds_and_serializes_cleanly() {
    let op = Op::HerdrWorkspaceClosing {
        workspace: "w2".into(),
        target: HerdrCloseTarget::Local {
            scope: "local:/tmp/herdr-client.sock".into(),
        },
        cancel: false,
    };
    assert!(ask(op.clone()).valid());
    assert_eq!(
        serde_json::to_value(&op).unwrap(),
        serde_json::json!({
            "herdr_workspace_closing": {
                "workspace": "w2",
                "target": {
                    "kind": "local",
                    "scope": "local:/tmp/herdr-client.sock"
                }
            }
        })
    );
    assert!(
        ask(Op::HerdrWorkspaceClosing {
            workspace: "w2".into(),
            target: HerdrCloseTarget::Wsl {
                distro: "Ubuntu".into(),
                session: "default".into(),
            },
            cancel: true,
        })
        .valid()
    );
    assert!(
        !ask(Op::HerdrWorkspaceClosing {
            workspace: String::new(),
            target: HerdrCloseTarget::Local {
                scope: "local:/tmp/herdr-client.sock".into(),
            },
            cancel: false,
        })
        .valid()
    );
    assert!(
        !ask(Op::HerdrWorkspaceClosing {
            workspace: "w2".into(),
            target: HerdrCloseTarget::Local {
                scope: "not-local".into(),
            },
            cancel: false,
        })
        .valid()
    );
    assert!(
        !ask(Op::HerdrWorkspaceClosing {
            workspace: "w2".into(),
            target: HerdrCloseTarget::Local {
                scope: format!("local:{}", "s".repeat(MAX_NAME)),
            },
            cancel: false,
        })
        .valid()
    );
    assert!(
        !ask(Op::HerdrWorkspaceClosing {
            workspace: "w2".into(),
            target: HerdrCloseTarget::Wsl {
                distro: String::new(),
                session: "default".into(),
            },
            cancel: false,
        })
        .valid()
    );
}
