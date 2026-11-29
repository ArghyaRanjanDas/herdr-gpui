//! Resolving workspace/tab creation origins from Orchestrator snapshots and
//! revealing issues, pull requests, and Beads tasks on click.

use super::*;
use crate::orchestrator::{
    Repository,
    repo::RepoInfo,
    view::{PaneQuery, WorkspaceQuery, rows::Tab},
};
use sheprd_client::ConnectTarget;
use std::sync::Arc;

fn make_session(run_id: &str, pane: Pane) -> HerdrSession {
    HerdrSession {
        checkout_token: None,
        adopted: None,
        run_id: run_id.into(),
        host: None,
        target: Some(ConnectTarget::Local),
        session: None,
        pane,
        agent_name: "claude".into(),
        updated_at: at("2026-10-05T00:00:00Z"),
    }
}

fn make_run(id: &str, item_key: &str, started: &str, workspace: Option<Workspace>) -> Run {
    Run {
        id: id.into(),
        item_key: item_key.into(),
        workspace,
        agent: "claude".into(),
        model: None,
        state: RunState::Running,
        message: None,
        session_id: None,
        started_at: at(started),
        updated_at: at(started),
        owner: Owner::Sheprd,
    }
}

#[gpui::test]
fn resolves_herdr1_session_and_opens_hidden_issue(cx: &mut gpui::TestAppContext) {
    let (_dir, view, cx) = empty::open(cx);
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            let issue = item(
                Provider::Github,
                "42",
                "Fix origin indicator",
                "2026-10-05T00:00:00Z",
            );
            let other = item(
                Provider::Github,
                "43",
                "Unrelated issue",
                "2026-10-04T00:00:00Z",
            );
            let key = issue.key.canonical();
            view.repo_mut().snapshot.items = Arc::new(vec![other, issue]);
            view.repo_mut().recorded_runs = Arc::new(vec![make_run(
                "run-1",
                &key,
                "2026-10-05T01:00:00Z",
                Some(Workspace {
                    backend: Backend::Herdr,
                    id: "w4".into(),
                    host: None,
                    path: Some("/repo/wt".into()),
                    branch: "agent/42-fix-origin".into(),
                }),
            )]);
            view.repo_mut().snapshot.sessions = Arc::new(vec![make_session(
                "run-1",
                Pane::Herdr1 {
                    workspace_id: "w4".into(),
                    pane_id: "p4".into(),
                },
            )]);
            // Filter out everything on the Pull requests tab first.
            view.show_list(Tab::PullRequests, cx);
            view.query = "nothing matches".into();
            view.refresh_rows();

            let ws_match = view.item_for_workspace(&WorkspaceQuery {
                target: &ConnectTarget::Local,
                host: None,
                session: None,
                workspace_id: "w4",
                cwd: "/repo/wt",
                branch: Some("agent/42-fix-origin"),
                repo_key: None,
                terminals: &[],
            });
            assert_eq!(ws_match.map(|i| i.identifier.as_str()), Some("42"));

            let pane_match = view.item_for_pane(&PaneQuery {
                target: &ConnectTarget::Local,
                host: None,
                session: None,
                workspace_id: "w4",
                panes: &["p4"],
                terminals: &[],
            });
            assert_eq!(pane_match.map(|i| i.identifier.as_str()), Some("42"));

            assert_eq!(view.open_item(&key, cx), Some(Tab::Issues));
            assert_eq!(view.tab, Tab::Issues);
            assert_eq!(view.keys(), std::slice::from_ref(&key));
            assert_eq!(view.selected.as_deref(), Some(key.as_str()));
            assert_eq!(
                view.detail.as_ref().map(|d| d.key.as_str()),
                Some(key.as_str())
            );
        });
    });
}

#[gpui::test]
fn resolves_herdr2_terminal_for_beads_task_and_opens_tasks_tab(cx: &mut gpui::TestAppContext) {
    let (_dir, view, cx) = empty::open(cx);
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            let task = item(
                Provider::Beads,
                "bd-77",
                "Wire origin pill",
                "2026-10-05T00:00:00Z",
            );
            let key = task.key.canonical();
            view.repo_mut().snapshot.repo = Some(RepoInfo {
                repository: Repository::Local("/repo/.git".into()),
                main_root: "/repo".into(),
                beads: true,
                beads_root: None,
                remote: None,
            });
            view.repo_mut().snapshot.items = Arc::new(vec![task]);
            view.repo_mut().recorded_runs = Arc::new(vec![make_run(
                "run-beads",
                &key,
                "2026-10-05T02:00:00Z",
                Some(Workspace {
                    backend: Backend::Herdr,
                    id: String::new(),
                    host: None,
                    path: Some("/repo-wt-beads".into()),
                    branch: "agent/bd-77".into(),
                }),
            )]);
            view.repo_mut().snapshot.sessions = Arc::new(vec![make_session(
                "run-beads",
                Pane::Herdr2 {
                    terminal: "term-beads-1".into(),
                },
            )]);
            view.query = "no-match".into();
            view.refresh_rows();

            let found = view.item_for_pane(&PaneQuery {
                target: &ConnectTarget::Local,
                host: None,
                session: None,
                workspace_id: "space-abc",
                panes: &[],
                terminals: &["term-beads-1"],
            });
            assert_eq!(found.map(|i| i.identifier.as_str()), Some("bd-77"));

            assert_eq!(view.open_item(&key, cx), Some(Tab::Tasks));
            assert_eq!(view.tab, Tab::Tasks);
            assert_eq!(view.keys(), std::slice::from_ref(&key));
            assert_eq!(
                view.detail.as_ref().map(|d| d.key.as_str()),
                Some(key.as_str())
            );
        });
    });
}

#[gpui::test]
fn resolves_workspace_from_agent_branch_hash_without_recorded_run(cx: &mut gpui::TestAppContext) {
    let (_dir, view, cx) = empty::open(cx);
    cx.update(|_, cx| {
        view.update(cx, |view, _| {
            let issue = item(
                Provider::Github,
                "108",
                "Branch hash lookup",
                "2026-10-05T00:00:00Z",
            );
            let branch = crate::orchestrator::naming::branch(&issue);
            view.repo_mut().snapshot.repo = Some(RepoInfo {
                repository: Repository::Local("/repo/.git".into()),
                main_root: "/repo".into(),
                beads: false,
                beads_root: None,
                remote: None,
            });
            view.repo_mut().snapshot.items = Arc::new(vec![issue]);

            let found = view.item_for_workspace(&WorkspaceQuery {
                target: &ConnectTarget::Local,
                host: None,
                session: None,
                workspace_id: "space-herdr2",
                cwd: "/repo/wt-108",
                branch: Some(&branch),
                repo_key: Some("/repo/.git"),
                terminals: &[],
            });
            assert_eq!(found.map(|i| i.identifier.as_str()), Some("108"));
        });
    });
}
