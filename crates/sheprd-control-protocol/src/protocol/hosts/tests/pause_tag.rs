use super::*;

#[test]
fn pause_tag_round_trips_and_extends_the_answer_timeout() {
    for paused in [true, false] {
        let op = HostOp::PauseTag {
            tag: "work".into(),
            paused,
        };
        assert_eq!(op.wait_seconds(), PAUSE_TAG_WAIT_SECONDS);
        let request = Request::Host(Call {
            caller: Caller::default(),
            op,
        });
        assert_eq!(request.wait_seconds(), PAUSE_TAG_WAIT_SECONDS);
        let text = serde_json::to_string(&request).unwrap();
        assert_eq!(serde_json::from_str::<Request>(&text).unwrap(), request);
    }
    const { assert!(PAUSE_TAG_WAIT_SECONDS <= MAX_WAIT_SECONDS) };
}

#[test]
fn pause_tag_rejects_unknown_or_missing_fields() {
    for invalid in [
        r#"{"method":"host","caller":{},"op":{"op":"pause_tag","paused":true}}"#,
        r#"{"method":"host","caller":{},"op":{"op":"pause_tag","tag":"work"}}"#,
        r#"{"method":"host","caller":{},"op":{"op":"pause_tag","tag":"work","paused":true,"extra":1}}"#,
    ] {
        assert!(
            serde_json::from_str::<Request>(invalid).is_err(),
            "{invalid}"
        );
    }
}
