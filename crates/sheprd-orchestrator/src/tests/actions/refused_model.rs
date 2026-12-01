use super::*;
use crate::actions::{perform_dispatch, refusal};

#[test]
fn an_agent_refusing_its_model_is_told_and_kept_on_its_run() {
    let dir = tempfile::tempdir().unwrap();
    let site = site(dir.path(), "");
    let mut asked = request();
    asked.model = Some("github-copilot/gpt-5.4".into());
    let run = perform_dispatch(&site, &asked, &AtomicBool::new(false)).unwrap();
    std::fs::write(
        dir.path().join("home/screen"),
        format!(
            "{}\nError: github-copilot API error (400): {{\"code\":\"model_not_available_for_integrator\"}}\n",
            asked.prompt
        ),
    )
    .unwrap();

    let error = refusal::watch(&site, &run, &asked.prompt, &AtomicBool::new(false)).unwrap();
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
            .any(|call| call == "pane read p9 --source recent-unwrapped --lines 80")
    );
    let store = Store::open(&site.database).unwrap();
    let kept = store.runs().unwrap().remove(0);
    assert_eq!(kept.message.as_deref(), Some(detail.as_str()));
    // Still running: the agent waits in its pane for another model.
    assert_eq!(kept.state, RunState::Running);
}

#[test]
fn a_pane_that_cannot_be_read_ends_the_watch_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let site = site(dir.path(), "pane read");
    let run = perform_dispatch(&site, &request(), &AtomicBool::new(false)).unwrap();
    let started = std::time::Instant::now();
    assert!(refusal::watch(&site, &run, "", &AtomicBool::new(false)).is_none());
    assert!(started.elapsed() < std::time::Duration::from_secs(5));
}
