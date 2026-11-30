use super::*;
use crate::protocol::work::{WorkOp, remote::Request as RemoteRequest};

#[test]
fn finished_tab_operations_and_replies_round_trip() {
    let tab = TabInfo {
        id: 4,
        kind: TabKind::CoreTerminal,
        title: "Claude".into(),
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
    };
    let tabs_reply = Response::Tab {
        reply: Reply::Tabs {
            tabs: vec![tab],
            omitted: 1,
        },
    };
    let encoded = serde_json::to_string(&tabs_reply).unwrap();
    assert_eq!(
        serde_json::from_str::<Response>(&encoded).unwrap(),
        tabs_reply
    );

    let summary = CloseFinishedSummary {
        workspace: "kept-1".into(),
        host: "ssh:box".into(),
        dry_run: false,
        closed: vec![ClosedTab {
            id: 4,
            title: "Claude".into(),
            panes: vec!["t2".into()],
        }],
        skipped: vec![
            SkippedTab {
                id: 3,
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
    let closed_reply = Response::Tab {
        reply: Reply::ClosedFinished(summary),
    };
    let encoded = serde_json::to_string(&closed_reply).unwrap();
    assert_eq!(
        serde_json::from_str::<Response>(&encoded).unwrap(),
        closed_reply
    );
}

#[test]
fn remote_tab_requests_reject_forged_scope_or_arbitrary_tab_ops() {
    for valid in [
        r#"{"version":1,"window":null,"operation":{"op":"tabs"}}"#,
        r#"{"version":1,"window":5,"operation":{"op":"close_finished_tabs"}}"#,
        r#"{"version":1,"window":null,"operation":{"op":"close_finished_tabs","ids":[4,5],"dry_run":true}}"#,
    ] {
        let decoded = RemoteRequest::decode(valid).unwrap();
        assert!(matches!(
            decoded.operation,
            WorkOp::Tabs {} | WorkOp::CloseFinishedTabs { .. }
        ));
    }
    for invalid in [
        r#"{"version":1,"window":null,"operation":{"op":"tabs","workspace":"other"}}"#,
        r#"{"version":1,"window":null,"operation":{"op":"tabs","host":"other"}}"#,
        r#"{"version":1,"window":null,"operation":{"op":"close_finished_tabs","force":true}}"#,
        r#"{"version":1,"window":null,"operation":{"op":"close_finished_tabs","ids":[-1]}}"#,
        r#"{"version":1,"window":null,"operation":{"op":"close","id":4}}"#,
        r#"{"version":1,"window":null,"operation":{"op":"focus","id":4}}"#,
    ] {
        assert!(RemoteRequest::decode(invalid).is_err(), "{invalid}");
    }
}

#[test]
fn legacy_tab_info_without_new_fields_still_deserializes() {
    let legacy = r#"{"id":1,"kind":"web","title":"Docs","location":"https://a.test","workspace":"w_1","host":"local:/tmp/h","opened_by":null}"#;
    let info: TabInfo = serde_json::from_str(legacy).unwrap();
    assert!(!info.caller);
    assert!(!info.mirror);
    assert!(info.panes.is_empty());
    assert!(info.close_finished.is_none());
    // Default new fields are omitted from serialized JSON for compact wire compatibility.
    assert_eq!(serde_json::to_string(&info).unwrap(), legacy);
}
