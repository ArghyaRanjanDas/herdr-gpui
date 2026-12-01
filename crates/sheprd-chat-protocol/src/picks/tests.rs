use super::*;

const OFFERED: &str = r#"{"options":[
    {"category":"thought_level","id":"thinking","name":"Thinking",
     "kind":{"type":"select","current":"medium","choices":[{"id":"high","name":"High"}]}},
    {"category":"model","id":"model","name":"Model",
     "kind":{"type":"select","current":"github-copilot/gpt-5.4",
             "choices":[{"id":"github-copilot/claude-opus-5.5","name":"Claude Opus 5.5"}]}}
]}"#;

fn picks(model: &str) -> String {
    format!(
        r#"{{"agent":"pi","options":[
            {{"id":"model","value":{{"type":"choice","id":"{model}"}}}},
            {{"id":"thinking","value":{{"type":"choice","id":"high"}}}}]}}"#
    )
}

fn write(dir: &Path, offered: Option<&str>, picked: Option<&str>) {
    if let Some(offered) = offered {
        fs::write(offered_path(dir, Agent::Pi), offered).unwrap();
    }
    if let Some(picked) = picked {
        fs::write(picked_path(dir, Agent::Pi), picked).unwrap();
    }
}

#[test]
fn the_model_picked_in_a_chat_is_the_one_the_agent_offered_as_its_model() {
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        Some(OFFERED),
        Some(&picks("github-copilot/claude-opus-5.5")),
    );
    assert_eq!(
        picked_model(dir.path(), Agent::Pi).as_deref(),
        Some("github-copilot/claude-opus-5.5")
    );
    // Another agent's picks are its own.
    assert_eq!(picked_model(dir.path(), Agent::Codex), None);
}

#[test]
fn no_model_is_known_without_a_pick_an_offer_or_with_the_agent_default() {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), Some(OFFERED), None);
    assert_eq!(picked_model(dir.path(), Agent::Pi), None);

    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        None,
        Some(&picks("github-copilot/claude-opus-5.5")),
    );
    assert_eq!(picked_model(dir.path(), Agent::Pi), None);

    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), Some(OFFERED), Some(&picks("default")));
    assert_eq!(picked_model(dir.path(), Agent::Pi), None);
}

#[test]
fn picks_written_for_another_agent_or_damaged_are_not_known() {
    let dir = tempfile::tempdir().unwrap();
    let codex = picks("gpt-5.5").replace(r#""agent":"pi""#, r#""agent":"codex""#);
    write(dir.path(), Some(OFFERED), Some(&codex));
    assert_eq!(picked_model(dir.path(), Agent::Pi), None);

    write(dir.path(), Some(OFFERED), Some("{not json"));
    assert_eq!(picked_model(dir.path(), Agent::Pi), None);
}
