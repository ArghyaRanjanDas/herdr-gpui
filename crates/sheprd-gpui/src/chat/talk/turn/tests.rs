//! Following the answer to a prompt said aloud, as the phone's tests do.
#![allow(clippy::unwrap_used)]
use super::*;

fn transcript(entries: &[&str], status: &str) -> Transcript {
    let json = format!(
        r#"{{"agent":"Claude","status":{{"state":"{status}"}},"entries":[{}]}}"#,
        entries.join(",")
    );
    serde_json::from_str(&json).unwrap()
}

const EARLIER: &str = r#"{"id":1,"kind":{"type":"agent","text":"Earlier."}}"#;
const PROMPT: &str = r#"{"id":2,"kind":{"type":"user","text":"Did CI pass?"}}"#;
const TOOL: &str = r#"{"id":3,"kind":{"type":"tool","call_id":"a","title":"gh pr checks 1660"}}"#;
const ANSWER: &str = r#"{"id":4,"kind":{"type":"agent","text":"Almost."}}"#;
const MORE: &str = r#"{"id":5,"kind":{"type":"agent","text":"Lint passed."}}"#;
const TURN: &str = r#"{"id":6,"kind":{"type":"turn","duration_ms":10,"end":"done"}}"#;

#[test]
fn waits_for_the_prompt_then_follows_the_answer() {
    let mut spoken = SpokenTurn::new(Some(EntryId(1)));
    spoken.update(&transcript(&[EARLIER], "working"));
    assert!(!spoken.arrived() && !spoken.over());

    spoken.update(&transcript(&[EARLIER, PROMPT, TOOL], "working"));
    assert!(spoken.arrived());
    assert_eq!(spoken.doing(), Some("gh pr checks 1660"));
    assert!(spoken.answer().is_empty());

    spoken.update(&transcript(
        &[EARLIER, PROMPT, TOOL, ANSWER, MORE],
        "working",
    ));
    assert_eq!(spoken.answer(), "Almost.\n\nLint passed.");
    assert_eq!(spoken.doing(), None);
    assert!(!spoken.over());

    spoken.update(&transcript(
        &[EARLIER, PROMPT, TOOL, ANSWER, MORE, TURN],
        "idle",
    ));
    assert!(spoken.over());
}

#[test]
fn a_turn_longer_than_the_kept_entries_keeps_its_answer_and_ends() {
    let mut spoken = SpokenTurn::new(Some(EntryId(1)));
    spoken.update(&transcript(&[EARLIER, PROMPT, TOOL, ANSWER], "working"));
    // The prompt and the first answer fall out of the kept entries.
    spoken.update(&transcript(&[MORE], "working"));
    assert_eq!(spoken.answer(), "Almost.\n\nLint passed.");
    assert!(!spoken.over());
    spoken.update(&transcript(&[MORE, TURN], "idle"));
    assert!(spoken.over());
}

#[test]
fn an_idle_chat_after_working_ends_a_turn_whose_end_was_dropped() {
    let mut spoken = SpokenTurn::new(Some(EntryId(1)));
    // Idle before the agent starts is not the end.
    spoken.update(&transcript(&[EARLIER, PROMPT], "idle"));
    assert!(spoken.arrived() && !spoken.over());
    spoken.update(&transcript(&[EARLIER, PROMPT], "working"));
    spoken.update(&transcript(&[EARLIER, PROMPT, ANSWER], "idle"));
    assert!(spoken.over());
}

#[test]
fn an_empty_chat_and_a_stopped_chat() {
    let mut first = SpokenTurn::new(None);
    first.update(&transcript(&[PROMPT, ANSWER], "working"));
    assert_eq!(first.answer(), "Almost.");
    let mut failed = SpokenTurn::new(Some(EntryId(1)));
    failed.update(&transcript(&[EARLIER], r#"exited","message":"gone"#));
    assert!(failed.over());
}

#[test]
fn a_later_prompt_ends_the_turn_and_nothing_after_it_is_taken() {
    let next = r#"{"id":5,"kind":{"type":"user","text":"And main?"}}"#;
    let late = r#"{"id":6,"kind":{"type":"agent","text":"Main is green."}}"#;
    let mut spoken = SpokenTurn::new(Some(EntryId(1)));
    spoken.update(&transcript(
        &[EARLIER, PROMPT, ANSWER, next, late],
        "working",
    ));
    assert!(spoken.over());
    assert_eq!(spoken.answer(), "Almost.");
}
