use super::*;
use crate::actions::{first_answer, perform_dispatch};

const REFUSAL: &str =
    "Error: github-copilot API error (400): {\"code\":\"model_not_available_for_integrator\"}";

fn prompts(dir: &Path) -> usize {
    calls(dir)
        .iter()
        .filter(|call| call.starts_with("agent prompt p9 "))
        .count()
}

#[test]
fn an_agent_refusing_its_model_is_told_and_kept_on_its_run() {
    let dir = tempfile::tempdir().unwrap();
    let site = site(dir.path(), "");
    let mut asked = request();
    asked.model = Some("github-copilot/gpt-5.4".into());
    let run = perform_dispatch(&site, &asked, &AtomicBool::new(false)).unwrap();
    std::fs::write(
        dir.path().join("home/screen"),
        format!("{}\n{REFUSAL}\n", asked.prompt),
    )
    .unwrap();

    let error = first_answer::watch(&site, &run, &asked.prompt, &AtomicBool::new(false)).unwrap();
    let Error::ModelRefused {
        agent,
        model,
        detail,
    } = error
    else {
        panic!("{error:?}");
    };
    assert_eq!(
        (agent.as_str(), model.as_deref()),
        ("claude", Some("github-copilot/gpt-5.4"))
    );
    assert!(
        detail.starts_with("Error: github-copilot API error (400)"),
        "{detail}"
    );
    assert!(
        calls(dir.path())
            .iter()
            .any(|call| call == "pane read p9 --source recent-unwrapped --lines 120")
    );
    let store = Store::open(&site.database).unwrap();
    let kept = store.runs().unwrap().remove(0);
    assert_eq!(kept.message.as_deref(), Some(detail.as_str()));
    // Still running: the agent waits in its pane for another model.
    assert_eq!(kept.state, RunState::Running);
    // A prompt it answered is never sent again.
    assert_eq!(prompts(dir.path()), 1);
}

#[test]
fn a_prompt_shown_in_the_pane_was_taken_and_is_not_sent_again() {
    let dir = tempfile::tempdir().unwrap();
    let site = site(dir.path(), "");
    let run = perform_dispatch(&site, &request(), &AtomicBool::new(false)).unwrap();
    std::fs::write(
        dir.path().join("home/screen"),
        format!("> {}\nReading files\n", request().prompt),
    )
    .unwrap();
    assert!(first_answer::watch(&site, &run, &request().prompt, &AtomicBool::new(false)).is_none());
    assert_eq!(prompts(dir.path()), 1);
}

#[test]
fn a_working_agent_took_its_prompt() {
    let dir = tempfile::tempdir().unwrap();
    let site = site(dir.path(), "");
    let run = perform_dispatch(&site, &request(), &AtomicBool::new(false)).unwrap();
    std::fs::write(
        dir.path().join("home/pane"),
        r#"{"result":{"pane":{"pane_id":"p9","terminal_id":"term9","agent_status":"working"}}}"#,
    )
    .unwrap();
    assert!(first_answer::watch(&site, &run, &request().prompt, &AtomicBool::new(false)).is_none());
    assert_eq!(prompts(dir.path()), 1);
}

#[test]
fn an_untaken_prompt_is_sent_once_more_then_told() {
    let dir = tempfile::tempdir().unwrap();
    let site = site(dir.path(), "");
    let run = perform_dispatch(&site, &request(), &AtomicBool::new(false)).unwrap();
    let error = first_answer::watch(&site, &run, &request().prompt, &AtomicBool::new(false));
    assert!(
        matches!(&error, Some(Error::PromptNotTaken { agent }) if agent == "claude"),
        "{error:?}"
    );
    assert_eq!(prompts(dir.path()), 2);
}

#[test]
fn a_pane_that_cannot_be_read_ends_the_watch_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let site = site(dir.path(), "pane read");
    let run = perform_dispatch(&site, &request(), &AtomicBool::new(false)).unwrap();
    let started = std::time::Instant::now();
    assert!(first_answer::watch(&site, &run, "", &AtomicBool::new(false)).is_none());
    assert!(started.elapsed() < std::time::Duration::from_secs(5));
    // Nothing is known, so nothing is sent again.
    assert_eq!(prompts(dir.path()), 1);
}

#[test]
fn a_run_stopped_during_the_watch_is_not_sent_its_prompt_again() {
    let dir = tempfile::tempdir().unwrap();
    let site = site(dir.path(), "");
    let run = perform_dispatch(&site, &request(), &AtomicBool::new(false)).unwrap();
    let cancelled = AtomicBool::new(false);
    perform(&site, &Action::Stop { run: run.clone() }, &cancelled).unwrap();
    assert!(first_answer::watch(&site, &run, &request().prompt, &cancelled).is_none());
    assert_eq!(prompts(dir.path()), 1);
}
