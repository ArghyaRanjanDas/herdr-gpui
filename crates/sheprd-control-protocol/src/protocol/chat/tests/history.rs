use super::*;

#[test]
fn history_defaults_to_status_and_only_names_known_actions() {
    let op: ChatOp = serde_json::from_str(r#"{"op":"history"}"#).unwrap();
    assert_eq!(
        op,
        ChatOp::History {
            action: HistoryAction::Status,
            pane: None
        }
    );
    for action in [
        HistoryAction::Status,
        HistoryAction::Older,
        HistoryAction::Newer,
        HistoryAction::Latest,
    ] {
        let request = Request::Chat(Call {
            caller: Caller::default(),
            op: ChatOp::History {
                action,
                pane: Some("w1:p2".into()),
            },
        });
        let text = serde_json::to_string(&request).unwrap();
        assert_eq!(serde_json::from_str::<Request>(&text).unwrap(), request);
    }
    for invalid in [
        r#"{"op":"history","action":"all"}"#,
        r#"{"op":"history","action":"older","cursor":1}"#,
        r#"{"op":"history","action":"older","prompt":"continue"}"#,
    ] {
        assert!(
            serde_json::from_str::<ChatOp>(invalid).is_err(),
            "{invalid}"
        );
    }
}

#[test]
fn history_reply_reports_queue_acceptance_separately_from_the_page() {
    let response = Response::Chat {
        reply: Reply::History {
            info: HistoryInfo {
                attached: true,
                can_load_newer: false,
                can_load_older: true,
                is_live: Some(true),
                pane_id: "w1:p2".into(),
                pending: true,
                supported: true,
            },
            requested: true,
        },
    };
    let text = serde_json::to_string(&response).unwrap();
    assert_eq!(serde_json::from_str::<Response>(&text).unwrap(), response);
    assert!(text.contains(r#""requested":true"#));
    assert!(
        text.contains(r#""is_live":true"#),
        "requesting older has not received its page yet"
    );
}
