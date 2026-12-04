use super::*;

fn completed(id: &str, text: &str) -> Value {
    json!({"type":"event_msg","payload":{"type":"item_completed","item":{
        "type":"AgentMessage","id":id,"phase":"final_answer",
        "content":[{"type":"Text","text":text}]
    }}})
}

fn canonical(id: &str, text: &str) -> Value {
    json!({"type":"response_item","payload":{
        "type":"message","id":id,"role":"assistant","status":"completed",
        "phase":"final_answer","content":[{"type":"output_text","text":text}]
    }})
}

#[test]
fn native_completed_messages_fill_only_the_missing_assistant_records() {
    for phase in ["commentary", "final_answer"] {
        let mut record = completed("native-1", "Visible completed message");
        record["payload"]["item"]["phase"] = json!(phase);
        let transcript = parse(TranscriptAgent::Codex, &lines(&[record]), 0);
        assert_eq!(transcript.entries.len(), 1);
        assert!(matches!(
            &transcript.entries[0].kind,
            EntryKind::Agent { text } if text == "Visible completed message"
        ));
        assert!(transcript.read_only);
        assert!(transcript.permissions.is_empty());
        assert!(transcript.queued.is_empty());
    }
}

#[test]
fn canonical_messages_win_in_both_orders_without_text_based_deduplication() {
    for records in [
        vec![
            completed("native-1", "Fallback"),
            completed("native-1", "Duplicate event"),
            canonical("native-1", "Canonical"),
        ],
        vec![
            canonical("native-1", "Canonical"),
            completed("native-1", "Fallback"),
            completed("native-1", "Duplicate event"),
        ],
    ] {
        let transcript = parse(TranscriptAgent::Codex, &lines(&records), 0);
        assert_eq!(transcript.entries.len(), 1);
        assert_eq!(transcript.entries[0].id, EntryId(BLOCKS as u64));
        assert_eq!(transcript.entries[0].kind.text(), Some("Canonical"));
    }
    let transcript = parse(
        TranscriptAgent::Codex,
        &lines(&[
            completed("native-1", "Same words"),
            completed("native-2", "Same words"),
        ]),
        0,
    );
    assert_eq!(transcript.entries.len(), 2);
}

#[test]
fn appended_event_and_canonical_updates_keep_the_first_entry_id() {
    let mut bytes = lines(&[completed("native-1", "First")]);
    let first = parse(TranscriptAgent::Codex, &bytes, 100);
    bytes.extend(lines(&[completed("native-1", "Updated fallback")]));
    let updated = parse(TranscriptAgent::Codex, &bytes, 100);
    assert_eq!(updated.entries.len(), 1);
    assert_eq!(updated.entries[0].id, first.entries[0].id);
    assert_eq!(updated.entries[0].kind.text(), Some("Updated fallback"));

    let next = lines(&[canonical("native-1", "Canonical update")]);
    bytes.extend_from_slice(&next[..next.len() - 1]);
    assert_eq!(parse(TranscriptAgent::Codex, &bytes, 100), updated);
    bytes.push(b'\n');
    let canonical = parse(TranscriptAgent::Codex, &bytes, 100);
    assert_eq!(canonical.entries.len(), 1);
    assert_eq!(canonical.entries[0].id, first.entries[0].id);
    assert_eq!(canonical.entries[0].kind.text(), Some("Canonical update"));

    bytes.extend(lines(&[completed("native-1", "Late fallback")]));
    assert_eq!(parse(TranscriptAgent::Codex, &bytes, 100), canonical);
}

#[test]
fn reconciliation_preserves_canonical_blocks_and_tool_result_indices() {
    let mut message = canonical("native-1", "First block");
    message["payload"]["content"] = json!([
        {"type":"output_text","text":"First block"},
        {"type":"input_image","image_url":"data:image/png;base64,iVBORw0KGgo="},
        {"type":"output_text","text":"Last block"}
    ]);
    let transcript = parse(
        TranscriptAgent::Codex,
        &lines(&[
            completed("native-1", "Fallback"),
            json!({"type":"response_item","payload":{
                "type":"function_call","call_id":"tool-1","name":"read_file",
                "arguments":"{}"
            }}),
            message,
            json!({"type":"response_item","payload":{
                "type":"function_call_output","call_id":"tool-1","output":"Done"
            }}),
        ]),
        0,
    );
    assert_eq!(transcript.entries.len(), 4);
    assert_eq!(transcript.entries[0].kind.text(), Some("First block"));
    assert!(matches!(
        transcript.entries[1].kind,
        EntryKind::Image { .. }
    ));
    assert_eq!(transcript.entries[2].kind.text(), Some("Last block"));
    let EntryKind::Tool(tool) = &transcript.entries[3].kind else {
        panic!("completed tool")
    };
    assert_eq!(tool.status, ToolStatus::Completed);
    assert!(matches!(tool.content.last(), Some(ToolContent::Text { text }) if text == "Done"));
    assert!(
        transcript
            .entries
            .windows(2)
            .all(|pair| pair[0].id < pair[1].id)
    );
}

#[test]
fn repeated_canonical_records_update_in_place_without_removing_other_messages() {
    let first = lines(&[canonical("native-1", "First")]);
    let before = parse(TranscriptAgent::Codex, &first, 0);
    let mut bytes = first;
    bytes.extend(lines(&[
        canonical("native-2", "Other message"),
        canonical("native-1", "Replacement"),
    ]));
    let after = parse(TranscriptAgent::Codex, &bytes, 0);
    assert_eq!(after.entries.len(), 2);
    assert_eq!(after.entries[0].id, before.entries[0].id);
    assert_eq!(after.entries[0].kind.text(), Some("Replacement"));
    assert_eq!(after.entries[1].kind.text(), Some("Other message"));
}

#[test]
fn malformed_or_non_assistant_native_records_are_not_promoted_to_messages() {
    let valid = completed("native-1", "Do not promote malformed records");
    let mut cases = Vec::new();
    for id in [
        json!(""),
        json!("has whitespace"),
        json!("x".repeat(MAX_ID + 1)),
        Value::Null,
    ] {
        let mut record = valid.clone();
        record["payload"]["item"]["id"] = id;
        cases.push(record);
    }
    for phase in [json!("analysis"), json!("unknown"), Value::Null] {
        let mut record = valid.clone();
        record["payload"]["item"]["phase"] = phase;
        cases.push(record);
    }
    for content in [
        Value::Null,
        json!("not blocks"),
        json!([]),
        json!([{"type":"Text","text":23}]),
        json!([{"type":"input_text","text":"Pseudo-user"}]),
        json!([{"type":"Text","text":"Public"},{"type":"encrypted_content","data":"hidden"}]),
    ] {
        let mut record = valid.clone();
        record["payload"]["item"]["content"] = content;
        cases.push(record);
    }
    let mut user_item = valid.clone();
    user_item["payload"]["item"]["type"] = json!("UserMessage");
    cases.push(user_item);
    let mut user_role = valid.clone();
    user_role["payload"]["item"]["role"] = json!("user");
    cases.push(user_role);
    let mut pseudo_user = valid;
    pseudo_user["payload"]["type"] = json!("user_message");
    cases.push(pseudo_user);
    cases.push(json!({"type":"response_item","payload":{
        "type":"agent_message","id":"native-1","author":"another-agent",
        "content":[{"type":"input_text","text":"Inter-agent content"}]
    }}));
    for record in cases {
        let transcript = parse(TranscriptAgent::Codex, &lines(&[record]), 0);
        assert!(transcript.entries.is_empty());
        assert!(transcript.permissions.is_empty());
    }
}

#[test]
fn completed_messages_respect_unicode_text_and_block_limits() {
    let record = completed("native-1", &"α".repeat(TEXT));
    let transcript = parse(TranscriptAgent::Codex, &lines(&[record]), 0);
    assert_eq!(transcript.entries[0].kind.text().unwrap().len(), TEXT);
    assert!(transcript.truncated);

    let mut record = completed("native-1", "Text");
    record["payload"]["item"]["content"] =
        json!(vec![json!({"type":"Text","text":"Text"}); BLOCKS + 1]);
    let transcript = parse(TranscriptAgent::Codex, &lines(&[record]), 0);
    assert!(transcript.entries.is_empty());
    assert!(transcript.truncated);

    let too_large = completed("native-1", &"x".repeat(RECORD));
    let transcript = parse(
        TranscriptAgent::Codex,
        &lines(&[too_large, completed("native-2", "Later message")]),
        0,
    );
    assert_eq!(transcript.entries.len(), 1);
    assert_eq!(transcript.entries[0].kind.text(), Some("Later message"));
    assert!(transcript.truncated);
}

#[test]
fn a_user_record_with_the_same_id_is_never_reclassified_or_deduplicated() {
    let mut user = canonical("native-1", "A person's prompt");
    user["payload"]["role"] = json!("user");
    let transcript = parse(
        TranscriptAgent::Codex,
        &lines(&[completed("native-1", "Assistant message"), user]),
        0,
    );
    assert_eq!(transcript.entries.len(), 2);
    assert!(matches!(
        transcript.entries[0].kind,
        EntryKind::Agent { .. }
    ));
    assert!(matches!(transcript.entries[1].kind, EntryKind::User { .. }));
}
