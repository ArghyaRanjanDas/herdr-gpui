use super::*;
use sheprd_chat_protocol::Agent;

fn call(name: &str, kind: &str, input: Value) -> Value {
    json!({"sessionUpdate":"tool_call", "toolCallId":"run", "title":"Run", "kind":kind,
           "name":name, "rawInput":input, "status":"in_progress"})
}

fn status(state: &str) -> Value {
    json!({"sessionUpdate":"tool_call_update", "toolCallId":"run", "status":state})
}

#[test]
fn every_supported_harness_projects_standard_shell_calls_and_status_only_results() {
    for agent in Agent::ALL {
        let mut p = Projector::default();
        let mut t = Transcript::new(agent.display_name());
        let start = match agent {
            Agent::Antigravity => call("run_command", "execute", json!({"CommandLine":"pwd"})),
            Agent::Muse | Agent::Opencode | Agent::Copilot => {
                call("bash", "execute", json!({"command":"pwd"}))
            }
            Agent::Gemini => call("run_shell_command", "execute", json!({"command":"pwd"})),
            Agent::Kimi => {
                let mut event = json!({"sessionUpdate":"tool_call","toolCallId":"run","title":"Shell: pwd",
                    "status":"in_progress","content":[{"type":"content","content":{"type":"text","text":"{\"command\":\"pwd\"}"}}]});
                kimi::normalize(&mut event);
                event
            }
            Agent::Claude | Agent::Codex | Agent::Pi => json!({"sessionUpdate":"tool_call",
                "toolCallId":"run", "title":"`pwd`", "kind":"execute", "status":"in_progress",
                "rawInput":{"command":"pwd"}}),
        };
        apply(&mut p, &mut t, start);
        let shell = t.activity("run").unwrap();
        assert_eq!(shell.kind, ActivityKind::Shell);
        assert_eq!(shell.label, "pwd");
        assert!(shell.is_running());
        assert!(!shell.stoppable);
        apply(&mut p, &mut t, status("failed"));
        apply(&mut p, &mut t, status("in_progress"));
        assert_eq!(t.activities.len(), 1);
        assert_eq!(t.activity("run").unwrap().state, ActivityState::Failed);
    }
}

#[test]
fn muse_shell_survives_prompt_return_then_ends_on_its_final_status() {
    let (mut p, mut t) = (Projector::default(), Transcript::new("Muse Code"));
    apply(
        &mut p,
        &mut t,
        call("bash", "execute", json!({"command":"sleep 10"})),
    );
    let receipt = json!({"execution_state":"background_running","work_id":"work.1","session_id":1})
        .to_string();
    let mut progress = status("in_progress");
    progress["rawOutput"] = json!(receipt);
    apply(&mut p, &mut t, progress.clone());
    assert!(p.direct_turn_ended(&t, 1200, true).is_empty());
    assert!(t.activity("run").unwrap().is_running());
    progress["status"] = json!("completed");
    apply(&mut p, &mut t, progress);
    assert_eq!(t.activity("run").unwrap().state, ActivityState::Finished);
}

#[test]
fn agy_background_receipt_waits_for_the_prompt_to_settle() {
    for (done, expected) in [
        (true, ActivityState::Finished),
        (false, ActivityState::Killed),
    ] {
        let (mut p, mut t) = (Projector::default(), Transcript::new("Antigravity"));
        apply(
            &mut p,
            &mut t,
            call("run_command", "execute", json!({"CommandLine":"sleep 5"})),
        );
        let mut receipt = status("completed");
        receipt["content"] = json!([{"type":"content","content":{"type":"text","text":"Tool is running as a background task with task id: conv/task-1"}}]);
        apply(&mut p, &mut t, receipt);
        assert!(t.activity("run").unwrap().is_running());
        for change in p.direct_turn_ended(&t, 2000, done) {
            t.apply(&change).unwrap();
        }
        assert_eq!(t.activity("run").unwrap().state, expected);
    }
}

#[test]
fn named_invocations_keep_their_kind_when_updates_omit_the_name() {
    for (name, kind) in [
        ("invoke_subagent", ActivityKind::Subagent),
        ("monitor", ActivityKind::Monitor),
        ("workflow", ActivityKind::Other),
    ] {
        let (mut p, mut t) = (Projector::default(), Transcript::default());
        apply(
            &mut p,
            &mut t,
            call(name, "other", json!({"description":"check"})),
        );
        apply(&mut p, &mut t, status("completed"));
        let a = t.activity("run").unwrap();
        assert_eq!((a.kind, a.state), (kind, ActivityState::Finished));
        assert_eq!(a.label, "check");
    }
}

#[test]
fn bridge_report_takes_ownership_when_a_shell_moves_to_the_background() {
    let (mut p, mut t) = (Projector::default(), Transcript::new("Claude"));
    apply(
        &mut p,
        &mut t,
        call("Bash", "execute", json!({"command":"make"})),
    );
    let mut detached = status("completed");
    detached["_meta"] =
        json!({"herdr":{"activity":{"kind":"shell", "state":"running", "stoppable":true}}});
    apply(&mut p, &mut t, detached);
    apply(&mut p, &mut t, status("completed"));
    assert!(p.direct_turn_ended(&t, 2000, true).is_empty());
    let a = t.activity("run").unwrap();
    assert!(a.is_running() && a.stoppable);
    assert_eq!(a.label, "make");
}

#[test]
fn an_antigravity_nonzero_exit_overrides_a_completed_tool_status() {
    let (mut p, mut t) = (Projector::default(), Transcript::new("Antigravity"));
    apply(
        &mut p,
        &mut t,
        call("run_command", "execute", json!({"CommandLine":"false"})),
    );
    let mut ended = status("completed");
    ended["rawOutput"] = json!({"exit_code":1});
    apply(&mut p, &mut t, ended);
    assert_eq!(t.activity("run").unwrap().state, ActivityState::Failed);
}
