//! Dispatching on Herdr 2: Git makes the worktree from the main checkout and
//! the agent is typed into a herdr-core shell there, against a fake
//! `herdr-core` that logs its calls. Herdr 1's `herdr` is never called.
use super::*;
use crate::test_executable;

mod cleanup;
mod completed;
mod first_answer;
mod interrupted_restart;
mod journal;
mod kept_shell;
mod legacy;
mod ownership;
mod remote;
mod restart;
mod uncertain;
mod verified_end;

/// A `herdr-core` whose agent in `t9` reports `status` once started.
pub(super) fn fake_core(dir: &Path, status: &str) {
    let script = format!(
        r#"#!/usr/bin/env python3
import json, os, pathlib, sqlite3, sys
home = pathlib.Path(os.environ['HOME'])
args = sys.argv[1:]
rpc = args == ['connect']
if rpc:
    request = json.load(sys.stdin)
    params = request['params']
    if request['method'] == 'terminal.run':
        args = ['run', *params['argv']]
    else:
        assert request['method'] == 'terminal.list'
        args = ['ls', '--all']
def reply(result):
    print(json.dumps({{'id': request['id'], 'jsonrpc':'2.0','result':result}} if rpc else result))
with (home / 'core-calls').open('a') as log:
    log.write(' '.join(args) + '\n')
inventory = home / 'core-inventory'
if args[0] == 'run':
    if (home / 'reject-run').exists():
        sys.exit(1)
    terminal = {{'address':'t9', 'cwd': params['cwd'], 'argv': params['argv'], 'labels': params['labels'], 'state': 'live', 'pid': 8}}
    assert params['keep'] and params['no_parent']
    terminal['foreground'] = {{'argv': terminal['argv'], 'name': 'claude', 'cwd': terminal['cwd'], 'pid': 9}}
    inventory.write_text(json.dumps({{'terminals': [terminal]}}))
    failure = home / 'fail-receipt-write'
    if failure.exists():
        with sqlite3.connect(failure.read_text()) as database:
            database.executescript("CREATE TRIGGER reject_receipt BEFORE UPDATE OF terminal ON herdr_sessions WHEN NEW.terminal IS NOT NULL BEGIN SELECT RAISE(FAIL, 'injected receipt write failure'); END;")
    if (home / 'lose-run-reply').exists():
        sys.exit(1)
    reply({{'address':'t9'}})
elif args[0] == 'wait':
    print('{{"ended":true,"exit_code":null,"reason":"status","status":"{status}","turn":0}}')
elif args[0] in ('ls', 'list'):
    source = home / 'listing' if (home / 'listing').exists() else inventory
    reply(json.loads(source.read_text()) if source.exists() else {{'terminals':[]}})
elif args[0] == 'read':
    screen = home / 'screen'
    print(json.dumps({{'text': screen.read_text() if screen.exists() else ''}}))
elif args[0] == 'get':
    print(json.dumps(json.loads(inventory.read_text())['terminals'][0]))
elif args[0] == 'kill':
    inventory.write_text('{{"terminals":[]}}')
    print('{{}}')
elif args[0] == 'label':
    value = json.loads(inventory.read_text())
    key, token = args[-1].split('=', 1)
    value['terminals'][0]['labels'][key] = token
    inventory.write_text(json.dumps(value))
    print('{{}}')
else:
    print('{{}}')
"#
    );
    test_executable::write(dir.join("home/.local/bin/herdr-core"), &script, 0o755).unwrap();
}

fn core_calls(dir: &Path) -> Vec<String> {
    std::fs::read_to_string(dir.join("home/core-calls"))
        .unwrap_or_default()
        .lines()
        .map(str::to_owned)
        .collect()
}

fn herdr2_request() -> DispatchRequest {
    DispatchRequest {
        model: Some("opus".into()),
        terminals: Terminals::Herdr2,
        ..request()
    }
}

/// Where Herdr 1 would have filed the dispatch's worktree.
fn checkout(dir: &Path) -> PathBuf {
    dir.join("home/.herdr/worktrees/app/377-icons")
}

#[test]
fn a_herdr_2_dispatch_types_the_agent_into_a_core_shell_and_records_its_terminal() {
    let dir = tempfile::tempdir().unwrap();
    let site = site(dir.path(), "");
    let claude = dir.path().join("home/.local/bin/claude");
    test_executable::write(&claude, "#!/bin/sh\nexit 0", 0o755).unwrap();
    fake_core(dir.path(), "idle");
    let request = Action::Dispatch(Box::new(herdr2_request()));
    let done = perform(&site, &request, &AtomicBool::new(false)).unwrap();
    assert_eq!(done, Done::Started);

    assert!(calls(dir.path()).is_empty(), "{:?}", calls(dir.path()));
    let checkout = checkout(dir.path());
    assert!(checkout.join(".git").exists());
    let core = core_calls(dir.path());
    assert_eq!(core[0], format!("run {} --model opus", claude.display()));
    let inventory: serde_json::Value =
        serde_json::from_slice(&std::fs::read(dir.path().join("home/core-inventory")).unwrap())
            .unwrap();
    let recorded = &inventory["terminals"][0];
    assert_eq!(recorded["cwd"], checkout.to_str().unwrap());
    assert!(recorded["labels"]["sheprd.orchestrator.run"].is_string());
    assert_eq!(
        recorded["labels"]["sheprd.agent.program"],
        claude.to_str().unwrap()
    );
    assert_eq!(
        &core[1..],
        [
            "wait --json --timeout 5 t9",
            "send --json -- t9 Fix the icons; don't break 'quotes'."
        ]
    );
    let store = Store::open(&site.database).unwrap();
    let run = store.runs().unwrap().remove(0);
    assert_eq!(run.state, RunState::Running);
    assert_eq!(run.model.as_deref(), Some("opus"));
    let workspace = run.workspace.unwrap();
    assert_eq!(workspace.backend, Backend::Herdr);
    assert_eq!(workspace.id, "");
    assert_eq!(workspace.path.as_deref(), Some(checkout.as_path()));
    let session = store.sessions().unwrap().remove(0);
    assert_eq!(
        session.pane,
        Pane::Herdr2 {
            terminal: "t9".into()
        }
    );
}

#[test]
fn a_herdr_2_run_is_stopped_messaged_and_removed_through_its_terminal() {
    let dir = tempfile::tempdir().unwrap();
    let site = site(dir.path(), "");
    let claude = dir.path().join("home/.local/bin/claude");
    test_executable::write(&claude, "#!/bin/sh\nexit 0", 0o755).unwrap();
    fake_core(dir.path(), "idle");
    let cancelled = AtomicBool::new(false);
    perform(
        &site,
        &Action::Dispatch(Box::new(herdr2_request())),
        &cancelled,
    )
    .unwrap();
    std::fs::rename(&claude, claude.with_file_name("previous-claude")).unwrap();
    let id = Store::open(&site.database)
        .unwrap()
        .runs()
        .unwrap()
        .remove(0)
        .id;
    let before = core_calls(dir.path()).len();

    let text = "--and the tests".to_owned();
    perform(
        &site,
        &Action::Send {
            run: id.clone(),
            text,
        },
        &cancelled,
    )
    .unwrap();
    perform(&site, &Action::Stop { run: id.clone() }, &cancelled).unwrap();
    perform(&site, &Action::Remove { run: id }, &cancelled).unwrap();

    assert_eq!(
        core_calls(dir.path())[before..]
            .iter()
            .filter(|call| !call.starts_with("ls "))
            .map(String::as_str)
            .collect::<Vec<_>>(),
        [
            "send --json -- t9 --and the tests",
            "keys --json -- t9 esc ctrl+c",
            "keep --off --json -- t9",
            "kill --json -- t9",
        ]
    );
    assert!(calls(dir.path()).is_empty());
    assert!(!checkout(dir.path()).exists());
    assert!(
        Store::open(&site.database)
            .unwrap()
            .runs()
            .unwrap()
            .is_empty()
    );
}

#[test]
fn a_herdr_2_agent_that_never_gets_ready_retains_its_durable_identity() {
    let dir = tempfile::tempdir().unwrap();
    let site = site(dir.path(), "");
    fake_core(dir.path(), "blocked");
    let request = Action::Dispatch(Box::new(herdr2_request()));
    let error = perform(&site, &request, &AtomicBool::new(false)).unwrap_err();
    assert!(matches!(error, Error::Retained { .. }), "{error:?}");

    let core = core_calls(dir.path());
    assert!(!core.iter().any(|call| call.starts_with("kill ")));
    assert!(!core.iter().any(|call| call.contains("Fix the icons")));
    assert!(checkout(dir.path()).exists());
    let store = Store::open(&site.database).unwrap();
    let run = store.runs().unwrap().remove(0);
    assert_eq!(run.state, RunState::Failed);
    assert!(run.workspace.is_some());
    assert_eq!(store.sessions().unwrap().len(), 1);
}
