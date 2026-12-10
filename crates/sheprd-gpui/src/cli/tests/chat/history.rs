use super::*;
use sheprd_control_protocol::protocol::chat::HistoryAction;

#[test]
fn history_status_and_one_navigation_action_keep_common_target_options() {
    assert_eq!(
        command(&["chat", "history"]),
        ControlCommand::Chat(ChatCommand::History {
            action: HistoryAction::Status,
            pane: None,
        })
    );
    for (flag, action) in [
        ("--older", HistoryAction::Older),
        ("--newer", HistoryAction::Newer),
        ("--latest", HistoryAction::Latest),
    ] {
        let invocation = parse(&[
            "chat", "history", flag, "--pane", "w1:p2", "--json", "--window", "7",
        ])
        .unwrap();
        assert!(invocation.json);
        assert_eq!(invocation.window, Some(7));
        assert_eq!(
            invocation.command,
            ControlCommand::Chat(ChatCommand::History {
                action,
                pane: Some("w1:p2".into()),
            })
        );
    }
}

#[test]
fn history_refuses_conflicting_actions_and_unbounded_or_input_flags() {
    for invalid in [
        vec!["chat", "history", "--older", "--latest"],
        vec!["chat", "history", "--older", "--newer"],
        vec!["chat", "history", "--all"],
        vec!["chat", "history", "--cursor", "20"],
        vec!["chat", "history", "--pane"],
        vec!["chat", "history", "prompt"],
    ] {
        assert!(parse(&invalid).is_err(), "{invalid:?}");
    }
}
