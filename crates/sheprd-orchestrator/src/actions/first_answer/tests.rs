use super::refusal;

/// What Pi printed when Copilot refused `gpt-5.4`.
const PI: &str = r#"Error: github-copilot API error (400): {"message":"The requested model is not available for integrator \"vscode-chat\". Verify the correct Copilot-Integration-Id header is being sent.","code":"model_not_available_for_integrator","param":"model","type":"invalid_request_error"}"#;

#[test]
fn a_provider_refusing_the_model_is_found_under_the_echoed_prompt() {
    let output = format!(
        " Implement this issue.\n\n {PI}\n If this looks like a pi bug, /bug sends a report.\n"
    );
    let found = refusal(&output, "Implement this issue.").unwrap();
    assert!(
        found.starts_with("Error: github-copilot API error (400)"),
        "{found}"
    );
    assert!(found.chars().count() <= super::MAX_DETAIL);
}

#[test]
fn other_agents_refusals_are_found_by_their_words() {
    for line in [
        r#"⎿ API Error: 404 {"type":"error","error":{"type":"not_found_error","message":"model: claude-nope"}}"#,
        r#"■ unexpected status 400 Bad Request: {"detail":"The 'gpt-x' model is not supported when using Codex with a ChatGPT account."}"#,
    ] {
        assert!(refusal(line, "").is_some(), "{line}");
    }
}

#[test]
fn the_prompt_and_ordinary_output_are_not_refusals() {
    // An issue about models, echoed as the prompt, is not the agent's answer.
    let prompt = "Fix: error when the model is not available offline";
    let output =
        format!("> {prompt}\nReading the model registry\nThe build failed with an error\n");
    assert_eq!(refusal(&output, prompt), None);
    assert_eq!(
        refusal("The model is not available in this region", ""),
        None
    );
}

#[test]
fn control_characters_in_the_refusal_are_not_shown() {
    let found = refusal("Error: model_not_found \u{1b}[31mx\u{7}", "").unwrap();
    assert!(!found.chars().any(char::is_control), "{found:?}");
}

#[test]
fn a_prompt_is_shown_by_its_opening_under_whatever_the_agent_draws_before_it() {
    use super::shows;
    let prompt = "Implement this issue.\n\nProvider: github";
    assert!(shows(" │ › Implement this issue.\n", prompt));
    assert!(shows("Implement this issue.", prompt));
    assert!(!shows("Pi can explain its own features\n", prompt));
    // An empty prompt has nothing to show.
    assert!(shows("", " \n"));
}
