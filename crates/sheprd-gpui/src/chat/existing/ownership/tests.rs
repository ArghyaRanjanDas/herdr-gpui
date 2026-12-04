#![allow(clippy::unwrap_used)]

use super::*;
use crate::chat::existing::codex;
use serde_json::{Value, json};

const PID: u32 = 4321;
const ROOT: &str = "12345678-1234-4123-8123-123456789abc";
const CHILD: &str = "87654321-4321-4321-8321-cba987654321";
const OTHER: &str = "11223344-1234-4123-8123-123456789abc";

fn invocation(values: &[&str]) -> Vec<String> {
    values.iter().map(|value| (*value).to_owned()).collect()
}

fn metadata(id: &str, parent: Option<&str>, source: Value) -> Value {
    json!({"type":"session_meta","payload":{
        "id":id,"parent_thread_id":parent,"source":source
    }})
}

fn child(id: &str, parent: &str) -> Value {
    metadata(
        id,
        Some(parent),
        json!({"subagent":{"thread_spawn":{"parent_thread_id":parent}}}),
    )
}

fn proof(records: &[Value]) -> String {
    let info = STANDARD.encode(format!(
        "ino:\t12\nlock:\t1: FLOCK ADVISORY WRITE {PID} 00:1d:12 0 EOF\n"
    ));
    let mut frame = String::from("12 34 5678\nownership-v1\n");
    let mut verified = String::new();
    for (index, record) in records.iter().enumerate() {
        let id = record["payload"]["id"].as_str().unwrap();
        let lock = STANDARD.encode(format!("/test/.codex/thread-writer-locks/{id}.lock"));
        let path = STANDARD.encode(format!(
            "/test/.codex/sessions/2026/10/28/rollout-date-{id}.jsonl"
        ));
        let data = STANDARD.encode(format!("{record}\n"));
        let fd = index * 2 + 10;
        frame.push_str(&format!(
            "L {fd} {lock} {info}\nT {} {path} {data}\n",
            fd + 1
        ));
        verified.push_str(&format!("V {fd} {lock} {info}\nV {} {path}\n", fd + 1));
    }
    frame + &verified + "stat 12 34 5678\n"
}

#[test]
fn only_known_picker_or_last_invocations_can_request_ownership() {
    for args in [
        vec!["resume"],
        vec!["resume", "--last"],
        vec![
            "resume",
            "--dangerously-bypass-approvals-and-sandbox",
            "--search",
        ],
        vec!["--profile", "resume", "resume", "--all", "--last"],
    ] {
        assert!(codex::needs_ownership(&invocation(&args)), "{args:?}");
    }
    for args in [
        vec![],
        vec!["resume", ROOT],
        vec!["resume", ROOT, "--last"],
        vec!["resume", "--last", ROOT],
        vec!["resume", "a named session"],
        vec!["resume", "--unknown"],
        vec!["resume", "--profile"],
        vec!["--profile", "resume"],
        vec!["--", "resume"],
        vec!["fork", "--last"],
    ] {
        assert!(!codex::needs_ownership(&invocation(&args)), "{args:?}");
    }
    // A proven different thread cannot override an explicit launch mismatch.
    assert!(!codex::session_matches(
        &invocation(&["resume", OTHER]),
        ROOT
    ));
    assert!(!codex::needs_ownership(&invocation(&["resume", OTHER])));
}

#[test]
fn owned_fork_and_nested_subagents_have_one_primary_thread() {
    let mut fork = metadata(ROOT, None, json!("vscode"));
    fork["payload"]["forked_from_id"] = json!(OTHER);
    let frame = proof(&[fork, child(CHILD, ROOT), child(OTHER, CHILD)]);
    assert_eq!(root(&frame, PID), Some(ROOT.parse().unwrap()));
    // A former subagent can itself be resumed without owning its historic parent.
    assert_eq!(
        root(&proof(&[child(ROOT, OTHER)]), PID),
        Some(ROOT.parse().unwrap())
    );
}

#[test]
fn shared_servers_and_cyclic_or_conflicting_parentage_fail_closed() {
    for records in [
        vec![
            metadata(ROOT, None, json!("cli")),
            metadata(OTHER, None, json!("cli")),
        ],
        vec![child(ROOT, CHILD), child(CHILD, ROOT)],
        vec![metadata(ROOT, None, json!("cli")), child(CHILD, OTHER)],
        vec![metadata(ROOT, None, json!({"unknown_source":true}))],
    ] {
        assert_eq!(root(&proof(&records), PID), None);
    }
    let mut conflicting = child(CHILD, ROOT);
    conflicting["payload"]["parent_thread_id"] = json!(OTHER);
    assert_eq!(
        root(
            &proof(&[metadata(ROOT, None, json!("cli")), conflicting]),
            PID
        ),
        None
    );
}

#[test]
fn locks_must_be_held_exclusively_by_the_same_live_process_twice() {
    let frame = proof(&[metadata(ROOT, None, json!("cli"))]);
    let held = STANDARD.encode(format!(
        "ino:\t12\nlock:\t1: FLOCK ADVISORY WRITE {PID} 00:1d:12 0 EOF\n"
    ));
    for info in [
        "ino:\t12\n".to_owned(),
        format!("lock:\t1: FLOCK ADVISORY READ {PID} 00:1d:12 0 EOF\n"),
        "lock:\t1: FLOCK ADVISORY WRITE 9999 00:1d:12 0 EOF\n".to_owned(),
    ] {
        assert_eq!(
            root(&frame.replacen(&held, &STANDARD.encode(&info), 1), PID),
            None
        );
        let last = frame.rfind(&held).unwrap();
        let mut changed = frame.clone();
        changed.replace_range(last..last + held.len(), &STANDARD.encode(&info));
        assert_eq!(root(&changed, PID), None);
    }
    assert_eq!(root(&frame, PID + 1), None);
    assert_eq!(
        root(&frame.replace("stat 12 34 5678", "stat 12 34 5679"), PID),
        None
    );
}

#[test]
fn every_owned_transcript_needs_a_matching_unchanged_lock_and_descriptor() {
    let frame = proof(&[metadata(ROOT, None, json!("cli"))]);
    for prefix in ["L ", "T ", "V 10 ", "V 11 "] {
        let changed = frame
            .lines()
            .filter(|line| !line.starts_with(prefix))
            .collect::<Vec<_>>()
            .join("\n");
        assert_eq!(root(&changed, PID), None);
    }
    let path = STANDARD.encode(format!(
        "/test/.codex/sessions/2026/10/28/rollout-date-{ROOT}.jsonl"
    ));
    let wrong = STANDARD.encode(format!(
        "/other/.codex/sessions/2026/10/28/rollout-date-{ROOT}.jsonl"
    ));
    assert_eq!(root(&frame.replace(&path, &wrong), PID), None);
    let changed = frame.replacen("V 11 ", "V 12 ", 1);
    assert_eq!(root(&changed, PID), None);
    let wrong = STANDARD.encode(format!(
        "/test/.codex/sessions/2026/10/28/rollout-date-{OTHER}.jsonl"
    ));
    assert_eq!(root(&frame.replace(&path, &wrong), PID), None);
}

#[test]
fn incomplete_oversized_or_malformed_records_never_supply_identity() {
    let record = metadata(ROOT, None, json!("cli"));
    let frame = proof(std::slice::from_ref(&record));
    let encoded = STANDARD.encode(format!("{record}\n"));
    for bytes in [
        format!("{record}").into_bytes(),
        vec![b'x'; MAX_META + 1],
        b"{broken}\n".to_vec(),
    ] {
        assert_eq!(
            root(&frame.replace(&encoded, &STANDARD.encode(bytes)), PID),
            None
        );
    }
    assert_eq!(root(&(frame.clone() + "extra\n"), PID), None);
    assert_eq!(root(&frame.replace("stat 12 34 5678\n", ""), PID), None);
    assert_eq!(
        root("12 34 5678\nownership-v1\nstat 12 34 5678\n", PID),
        None
    );
}

#[test]
fn descriptor_limit_is_fail_closed() {
    let primary = Uuid::from_u128(1).to_string();
    let records: Vec<_> = (0..=MAX_FDS / 2)
        .map(|index| {
            let id = Uuid::from_u128(index as u128 + 1).to_string();
            if index == 0 {
                metadata(&id, None, json!("cli"))
            } else {
                child(&id, &primary)
            }
        })
        .collect();
    assert_eq!(
        root(&proof(&records[..MAX_FDS / 2]), PID),
        Some(primary.parse().unwrap())
    );
    assert_eq!(root(&proof(&records), PID), None);
}

#[test]
fn linux_host_paths_are_platform_independent_and_cannot_escape_the_owned_home() {
    let record = metadata(ROOT, None, json!("cli"));
    let frame = proof(&[record]);
    assert_eq!(root(&frame, PID), Some(ROOT.parse().unwrap()));
    for invalid in [
        "relative/path",
        "C:\\Users\\test\\.codex",
        "/test/.codex/../other",
        "/test/.codex/./sessions",
        "/test/.codex//sessions",
        "/test/\0/sessions",
    ] {
        assert!(path(&STANDARD.encode(invalid)).is_none(), "{invalid:?}");
    }
    let original = STANDARD.encode(format!(
        "/test/.codex/sessions/2026/10/28/rollout-date-{ROOT}.jsonl"
    ));
    let collision = STANDARD.encode(format!(
        "/test/.codex/sessions-other/2026/10/28/rollout-date-{ROOT}.jsonl"
    ));
    assert_eq!(root(&frame.replace(&original, &collision), PID), None);
}
