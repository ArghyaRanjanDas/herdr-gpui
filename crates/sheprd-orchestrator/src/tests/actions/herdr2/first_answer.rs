//! The first answer of an agent in a herdr-core terminal is read from it.
use super::*;
use crate::actions::{first_answer, perform_dispatch};

fn dispatched(dir: &Path) -> (Site, String) {
    let site = site(dir, "");
    let claude = dir.join("home/.local/bin/claude");
    test_executable::write(&claude, "#!/bin/sh\nexit 0", 0o755).unwrap();
    fake_core(dir, "idle");
    let run = perform_dispatch(&site, &herdr2_request(), &AtomicBool::new(false)).unwrap();
    (site, run)
}

#[test]
fn a_refusal_in_a_core_terminal_is_told() {
    let dir = tempfile::tempdir().unwrap();
    let (site, run) = dispatched(dir.path());
    std::fs::write(
        dir.path().join("home/screen"),
        "API Error: 404 {\"type\":\"not_found_error\",\"message\":\"model: opus\"}\n",
    )
    .unwrap();
    let error = first_answer::watch(&site, &run, &request().prompt, &AtomicBool::new(false));
    assert!(
        matches!(&error, Some(Error::ModelRefused { model, .. }) if model.as_deref() == Some("opus")),
        "{error:?}"
    );
    let core = core_calls(dir.path());
    assert!(
        core.iter()
            .any(|call| call == "read --json --lines 120 -- t9"),
        "{core:?}"
    );
    assert!(calls(dir.path()).is_empty(), "Herdr 1 is never called");
}

#[test]
fn an_untaken_prompt_in_a_core_terminal_is_sent_once_more() {
    let dir = tempfile::tempdir().unwrap();
    let (site, run) = dispatched(dir.path());
    let error = first_answer::watch(&site, &run, &request().prompt, &AtomicBool::new(false));
    assert!(
        matches!(error, Some(Error::PromptNotTaken { .. })),
        "{error:?}"
    );
    let sends = core_calls(dir.path())
        .iter()
        .filter(|call| call.starts_with("send --json -- t9 Fix the icons"))
        .count();
    assert_eq!(sends, 2);
}

#[test]
fn a_prompt_shown_in_a_core_terminal_was_taken() {
    let dir = tempfile::tempdir().unwrap();
    let (site, run) = dispatched(dir.path());
    std::fs::write(
        dir.path().join("home/screen"),
        format!("> {}\n", request().prompt),
    )
    .unwrap();
    assert!(first_answer::watch(&site, &run, &request().prompt, &AtomicBool::new(false)).is_none());
}
