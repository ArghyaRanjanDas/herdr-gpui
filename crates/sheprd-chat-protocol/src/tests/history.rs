use super::*;

#[test]
fn old_snapshots_have_no_paging_capability_and_history_commands_roundtrip() {
    let transcript: Transcript =
        serde_json::from_value(serde_json::json!({"agent":"Codex"})).unwrap();
    assert!(transcript.history.is_none());
    assert!(
        serde_json::to_value(transcript)
            .unwrap()
            .get("history")
            .is_none()
    );
    let cursor = HistoryCursor {
        epoch: uuid::Uuid::new_v4(),
        offset: 8192,
    };
    for page in [
        HistoryRequest::Older { cursor },
        HistoryRequest::Newer { cursor },
        HistoryRequest::Latest,
    ] {
        let message = ClientMessage::Command {
            command: Command::ReadHistory { page },
            id: CommandId::random(),
        };
        let frame = encode_frame(&message).unwrap();
        assert_eq!(
            read_frame::<_, ClientMessage>(&mut &frame[..]).unwrap(),
            Some(message)
        );
    }
}

#[test]
fn older_readers_can_ignore_optional_page_metadata() {
    #[derive(serde::Deserialize)]
    struct OldTranscript {
        agent: String,
    }
    let transcript = Transcript {
        history: Some(HistoryPage {
            older: None,
            newer: None,
            is_live: true,
        }),
        ..Transcript::new("Claude")
    };
    let old: OldTranscript =
        serde_json::from_value(serde_json::to_value(transcript).unwrap()).unwrap();
    assert_eq!(old.agent, "Claude");
}
