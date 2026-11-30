#![allow(clippy::unwrap_used)]
use super::*;
use crate::control::protocol::tabs::TabKind;

mod items;
mod machine_capacity;

#[test]
fn tabs_are_listed_one_per_line() {
    let tabs = [
        TabInfo {
            id: 3,
            kind: TabKind::Web,
            title: "Docs".into(),
            location: Some("https://a.test/".into()),
            workspace: "w_1".into(),
            host: "local:/tmp/herdr.sock".into(),
            opened_by: Some("w_1:p2".into()),
            caller: false,
            mirror: false,
            panes: Vec::new(),
            close_finished: None,
        },
        TabInfo {
            id: 4,
            kind: TabKind::Devices,
            title: "Devices".into(),
            location: None,
            workspace: "w_2".into(),
            host: "local:/tmp/herdr.sock".into(),
            opened_by: None,
            caller: false,
            mirror: false,
            panes: Vec::new(),
            close_finished: None,
        },
    ];
    assert_eq!(
        describe(&tabs),
        "3\tweb\tDocs\thttps://a.test/\t(workspace w_1, opened by w_1:p2)\n\
         4\tdevices\tDevices\t(workspace w_2)"
    );
    assert_eq!(describe(&[]), "");
}

#[test]
fn files_and_folders_are_resolved_before_they_are_sent() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("main.rs");
    std::fs::write(&file, "fn main() {}\n").unwrap();
    let resolved = local_file(&file).unwrap();
    assert!(Path::new(&resolved).is_absolute());
    assert_eq!(Path::new(&resolved), file.canonicalize().unwrap());
    assert!(matches!(
        local_file(folder.path()),
        Err(crate::Error::Control(crate::control::Error::Rejected {
            code: ErrorCode::InvalidRequest,
            ..
        }))
    ));
    assert!(matches!(
        local_file(&folder.path().join("missing.rs")),
        Err(crate::Error::Control(crate::control::Error::Rejected {
            code: ErrorCode::NotFound,
            ..
        }))
    ));
    assert_eq!(
        Path::new(&local_folder(folder.path()).unwrap()),
        folder.path().canonicalize().unwrap()
    );
    assert!(local_folder(&file).is_err());
}

#[test]
fn opened_tabs_say_where() {
    let output = opened(
        "/src/main.rs",
        Response::Tab {
            reply: Reply::Opened {
                id: 7,
                workspace: "w_1".into(),
            },
        },
    )
    .unwrap();
    assert_eq!(output.text, "Opened /src/main.rs in tab 7 of workspace w_1");
    assert_eq!(output.json["id"], 7);
    assert!(
        opened(
            "x",
            Response::Tab {
                reply: Reply::Text { text: "x".into() }
            }
        )
        .is_err()
    );
}

#[test]
fn close_finished_summary_and_enriched_tab_list_format_cleanly() {
    use crate::control::protocol::tabs::{
        CloseFinishedSummary, ClosedTab, PaneLifecycle, SkipReason, SkippedTab,
        TabCloseEligibility, TabPaneInfo,
    };
    let tabs = [TabInfo {
        id: 5,
        kind: TabKind::CoreTerminal,
        title: "Agent".into(),
        location: Some("t2".into()),
        workspace: "kept-1".into(),
        host: "ssh:box".into(),
        opened_by: None,
        caller: false,
        mirror: false,
        panes: vec![TabPaneInfo {
            backend: Some("herdr-core".into()),
            id: "t2".into(),
            caller: false,
            agent: Some("claude".into()),
            agent_status: AgentStatus::Done,
            lifecycle: PaneLifecycle::Running,
            exit_code: None,
        }],
        close_finished: Some(TabCloseEligibility {
            eligible: true,
            reason: None,
        }),
    }];
    assert_eq!(
        describe(&tabs),
        "5\tcore_terminal\tAgent\tt2\t(workspace kept-1, panes: t2=done/running [claude], close-finished: eligible)"
    );
    let summary = CloseFinishedSummary {
        workspace: "kept-1".into(),
        host: "ssh:box".into(),
        dry_run: false,
        closed: vec![ClosedTab {
            id: 5,
            title: "Agent".into(),
            panes: vec!["t2".into()],
        }],
        skipped: vec![
            SkippedTab {
                id: 4,
                title: Some("Caller".into()),
                reason: SkipReason::CallerTab,
                detail: SkipReason::CallerTab.message().into(),
            },
            SkippedTab {
                id: 99,
                title: None,
                reason: SkipReason::NotInWorkspace,
                detail: SkipReason::NotInWorkspace.message().into(),
            },
        ],
        omitted: 0,
    };
    let text = describe_close_finished(&summary);
    assert!(text.contains("Closed 1 finished tab(s), skipped 2 tab(s) in workspace kept-1"));
    assert!(text.contains("closed\t5\tAgent\t[t2]"));
    assert!(text.contains("skipped\t4\tCaller\tcaller_tab"));
    assert!(text.contains("skipped\t99\tnot_in_workspace"));

    let unscoped = format_list_reply(false, false, tabs.to_vec(), 0).unwrap();
    assert!(unscoped.json.is_array());
    assert_eq!(unscoped.json.as_array().unwrap().len(), 1);

    let scoped = format_list_reply(false, true, tabs.to_vec(), 3).unwrap();
    assert!(scoped.text.contains("(3 more tabs omitted)"));
    assert_eq!(scoped.json["omitted"], 3);
    assert_eq!(scoped.json["tabs"].as_array().unwrap().len(), 1);
}
