use serde_json::json;

use super::*;

#[test]
fn a_greeting_from_before_revisions_reads_as_revision_zero() {
    let hello: ClientMessage = serde_json::from_value(json!({
        "type": "hello", "client": "gui", "since": null, "version": VERSION,
    }))
    .unwrap();
    assert_eq!(
        hello,
        ClientMessage::Hello {
            client: ClientKind::Gui,
            revision: 0,
            since: None,
            version: VERSION,
        }
    );
}

#[test]
fn conversation_service_is_optional_and_forward_compatible() {
    let old = json!({ "agent": "Codex" });
    let transcript: Transcript = serde_json::from_value(old.clone()).unwrap();
    assert_eq!(transcript.service, None);
    assert!(
        serde_json::to_value(transcript)
            .unwrap()
            .get("service")
            .is_none()
    );
    for (wire, expected) in [
        ("t3_code", ChatService::T3Code),
        ("future", ChatService::Unknown),
    ] {
        let mut snapshot = old.clone();
        snapshot["service"] = json!(wire);
        let transcript: Transcript = serde_json::from_value(snapshot).unwrap();
        assert_eq!(transcript.service, Some(expected));
    }
}
