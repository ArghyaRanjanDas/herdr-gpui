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
    // Nothing is known, so nothing is sent again, and it is read only once.
    assert_eq!(prompts(dir.path()), 1);
    let reads = calls(dir.path())
        .iter()
        .filter(|call| call.starts_with("pane read p9 "))
        .count();
    assert_eq!(reads, 1);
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

/// The actions' lease, taken as another action does. A process another
/// test spawns can inherit the file for a moment, so this retries.
fn take_lease(site: &Site) -> std::fs::File {
    let file = std::fs::File::options()
        .read(true)
        .write(true)
        .open(site.database.with_extension("actions.lock"))
        .unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while file.try_lock().is_err() {
        assert!(
            std::time::Instant::now() < deadline,
            "the lease stayed busy"
        );
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    file
}

/// Holds the actions' lease, as another dispatch starting its agent does,
/// for `held`.
fn hold_lease(site: &Site, held: std::time::Duration) -> std::thread::JoinHandle<()> {
    let file = take_lease(site);
    std::thread::spawn(move || {
        std::thread::sleep(held);
        drop(file);
    })
}

#[test]
fn a_resend_waits_for_another_action_to_let_the_lease_go() {
    let dir = tempfile::tempdir().unwrap();
    let site = site(dir.path(), "");
    let run = perform_dispatch(&site, &request(), &AtomicBool::new(false)).unwrap();
    // Longer than a lease is waited for at once, shorter than a resend waits.
    let holder = hold_lease(&site, std::time::Duration::from_millis(1_500));
    let error = first_answer::watch(&site, &run, &request().prompt, &AtomicBool::new(false));
    holder.join().unwrap();
    assert!(
        matches!(error, Some(Error::PromptNotTaken { .. })),
        "{error:?}"
    );
    assert_eq!(prompts(dir.path()), 2);
}

#[test]
fn a_lease_never_let_go_tells_that_the_prompt_still_waits() {
    let dir = tempfile::tempdir().unwrap();
    let site = site(dir.path(), "");
    let run = perform_dispatch(&site, &request(), &AtomicBool::new(false)).unwrap();
    let holder = hold_lease(&site, std::time::Duration::from_secs(4));
    let error = first_answer::watch(&site, &run, &request().prompt, &AtomicBool::new(false));
    holder.join().unwrap();
    assert!(
        matches!(error, Some(Error::PromptNotTaken { .. })),
        "{error:?}"
    );
    assert_eq!(prompts(dir.path()), 1);
}

#[test]
fn a_task_given_by_hand_while_the_lease_was_busy_is_not_sent_again() {
    let dir = tempfile::tempdir().unwrap();
    let site = site(dir.path(), "");
    let run = perform_dispatch(&site, &request(), &AtomicBool::new(false)).unwrap();
    let holder = hold_lease(&site, std::time::Duration::from_millis(1_500));
    let screen = dir.path().join("home/screen");
    let typed = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(1_000));
        std::fs::write(screen, format!("> {}\n", request().prompt)).unwrap();
    });
    let error = first_answer::watch(&site, &run, &request().prompt, &AtomicBool::new(false));
    holder.join().unwrap();
    typed.join().unwrap();
    assert!(error.is_none(), "{error:?}");
    assert_eq!(prompts(dir.path()), 1);
}

#[test]
fn a_refusal_is_not_kept_or_told_for_a_run_stopped_while_the_lease_was_busy() {
    let dir = tempfile::tempdir().unwrap();
    let site = site(dir.path(), "");
    let run = perform_dispatch(&site, &request(), &AtomicBool::new(false)).unwrap();
    std::fs::write(
        dir.path().join("home/screen"),
        "Error: 400 model_not_available\n",
    )
    .unwrap();
    let file = take_lease(&site);
    let database = site.database.clone();
    let holder = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(1_200));
        // Stopped by another action holding the lease meanwhile.
        let mut store = Store::open(&database).unwrap();
        let mut stopped = store.runs().unwrap().remove(0);
        let session = store.sessions().unwrap().pop();
        stopped.state = RunState::Cancelled;
        store.update_run(&stopped, session.as_ref()).unwrap();
        drop(file);
    });
    let error = first_answer::watch(&site, &run, &request().prompt, &AtomicBool::new(false));
    holder.join().unwrap();
    assert!(error.is_none(), "{error:?}");
    let kept = Store::open(&site.database)
        .unwrap()
        .runs()
        .unwrap()
        .remove(0);
    assert_eq!(kept.message, None);
}
