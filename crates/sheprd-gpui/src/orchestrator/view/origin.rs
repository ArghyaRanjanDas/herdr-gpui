//! Resolving which Orchestrator item (issue, pull request, or Beads task) a
//! workspace or tab was created from, using the snapshots already held in
//! memory. Read-only: safe to call while rendering the sidebar and title bar.

use super::{OrchestratorView, repo::Repo};
use crate::orchestrator::{
    Backend, HerdrSession, Item, Owner, Pane, Run, host::same_run_host, naming,
};
use sheprd_client::ConnectTarget;
use std::path::Path;

/// What identifies a workspace when looking up the item it was created from.
pub(crate) struct WorkspaceQuery<'a> {
    pub(crate) target: &'a ConnectTarget,
    pub(crate) host: Option<&'a str>,
    pub(crate) session: Option<&'a str>,
    pub(crate) workspace_id: &'a str,
    pub(crate) cwd: &'a str,
    pub(crate) branch: Option<&'a str>,
    pub(crate) repo_key: Option<&'a str>,
    pub(crate) terminals: &'a [&'a str],
}

/// What identifies the panes/terminals inside a specific tab when looking up
/// a tab-level run origin.
pub(crate) struct PaneQuery<'a> {
    pub(crate) target: &'a ConnectTarget,
    pub(crate) host: Option<&'a str>,
    pub(crate) session: Option<&'a str>,
    pub(crate) workspace_id: &'a str,
    pub(crate) panes: &'a [&'a str],
    pub(crate) terminals: &'a [&'a str],
}

impl OrchestratorView {
    /// The item whose run owns one of the panes/terminals in `query`, newest
    /// run first.
    pub(crate) fn item_for_pane(&self, query: &PaneQuery<'_>) -> Option<&Item> {
        if query.panes.is_empty() && query.terminals.is_empty() {
            return None;
        }
        let mut best: Option<(chrono::DateTime<chrono::Utc>, &Repo, &str)> = None;
        for repo in &self.repos {
            for session in repo.snapshot.sessions.iter() {
                if !session_host_matches(session, query.target, query.host, query.session) {
                    continue;
                }
                let matched = match &session.pane {
                    Pane::Pending => false,
                    Pane::Herdr1 {
                        workspace_id,
                        pane_id,
                    } => {
                        workspace_id == query.workspace_id
                            && query.panes.contains(&pane_id.as_str())
                    }
                    Pane::Herdr2 { terminal } => query.terminals.contains(&terminal.as_str()),
                };
                if !matched {
                    continue;
                }
                let Some(run) = repo
                    .snapshot
                    .runs
                    .iter()
                    .find(|run| run.id == session.run_id)
                else {
                    continue;
                };
                if repo.item(&run.item_key).is_none() {
                    continue;
                }
                if best
                    .as_ref()
                    .is_none_or(|(started, _, _)| run.started_at > *started)
                {
                    best = Some((run.started_at, repo, run.item_key.as_str()));
                }
            }
        }
        best.and_then(|(_, repo, key)| repo.item(key))
    }

    /// The item that spawned the workspace named by `query`: first by recorded
    /// run session, then by recorded or branch-discovered run workspace, and
    /// finally by the `agent/<slug>-<hash>` branch naming convention.
    pub(crate) fn item_for_workspace(&self, query: &WorkspaceQuery<'_>) -> Option<&Item> {
        // 1. Exact session match (Herdr 1 workspace or Herdr 2 terminal).
        let mut best_session: Option<(chrono::DateTime<chrono::Utc>, &Repo, &str)> = None;
        for repo in &self.repos {
            for session in repo.snapshot.sessions.iter() {
                if !session_host_matches(session, query.target, query.host, query.session) {
                    continue;
                }
                let matched = match &session.pane {
                    Pane::Pending => false,
                    Pane::Herdr1 { workspace_id, .. } => workspace_id == query.workspace_id,
                    Pane::Herdr2 { terminal } => query.terminals.contains(&terminal.as_str()),
                };
                if !matched {
                    continue;
                }
                let Some(run) = repo
                    .snapshot
                    .runs
                    .iter()
                    .find(|run| run.id == session.run_id)
                else {
                    continue;
                };
                if repo.item(&run.item_key).is_none() {
                    continue;
                }
                if best_session
                    .as_ref()
                    .is_none_or(|(started, _, _)| run.started_at > *started)
                {
                    best_session = Some((run.started_at, repo, run.item_key.as_str()));
                }
            }
        }
        if let Some((_, repo, key)) = best_session {
            return repo.item(key);
        }

        // 2. Run workspace match (workspace id, checkout path, or repo+branch).
        // Prefer recorded runs over branch-discovered runs, newest first.
        let mut best_run: Option<(bool, chrono::DateTime<chrono::Utc>, &Repo, &str)> = None;
        for repo in &self.repos {
            let repo_matches = repo_matches_workspace(repo, query);
            for run in repo.snapshot.runs.iter() {
                if !run_matches_workspace(run, repo, query, repo_matches) {
                    continue;
                }
                if repo.item(&run.item_key).is_none() {
                    continue;
                }
                let recorded = run.owner != Owner::Branch;
                let better = best_run.as_ref().is_none_or(|(best_rec, started, _, _)| {
                    (recorded, run.started_at) > (*best_rec, *started)
                });
                if better {
                    best_run = Some((recorded, run.started_at, repo, run.item_key.as_str()));
                }
            }
        }
        if let Some((_, _, repo, key)) = best_run {
            return repo.item(key);
        }

        // 3. Branch-hash fallback (covers Herdr 2 workspaces on `agent/<slug>-<hash>`
        // branches even when no database run was recorded).
        let branch = query.branch?;
        for repo in &self.repos {
            if repo.remote.is_some() || !same_run_host(&repo.request.target, query.target) {
                continue;
            }
            if query.repo_key.is_some() && !repo_matches_workspace(repo, query) {
                continue;
            }
            if let Some(item) = naming::item_for_branch(&repo.snapshot.items, branch) {
                return Some(item);
            }
        }
        None
    }
}

fn session_host_matches(
    session: &HerdrSession,
    target: &ConnectTarget,
    host: Option<&str>,
    session_name: Option<&str>,
) -> bool {
    if let Some(recorded) = &session.target {
        same_run_host(recorded, target)
    } else {
        session.host.as_deref() == host && session.session.as_deref() == session_name
    }
}

fn repo_matches_workspace(repo: &Repo, query: &WorkspaceQuery<'_>) -> bool {
    if repo.remote.is_some() || !same_run_host(&repo.request.target, query.target) {
        return false;
    }
    let Some(repo_key) = query.repo_key else {
        return !query.cwd.is_empty() && repo.request.checkout == query.cwd;
    };
    if let Some(info) = repo.snapshot.repo.as_ref()
        && repository_git_dir(&info.repository) == repo_key
    {
        return true;
    }
    repo.key
        .split_once('\u{1f}')
        .is_some_and(|(_, common)| common == repo_key)
}

fn repository_git_dir(repo: &crate::orchestrator::Repository) -> std::borrow::Cow<'_, str> {
    match repo {
        crate::orchestrator::Repository::Local(path) => path.to_string_lossy(),
        crate::orchestrator::Repository::Ssh { git_dir, .. }
        | crate::orchestrator::Repository::Wsl { git_dir, .. }
        | crate::orchestrator::Repository::Remote { git_dir, .. } => {
            std::borrow::Cow::Borrowed(git_dir.as_str())
        }
    }
}

fn run_matches_workspace(
    run: &Run,
    repo: &Repo,
    query: &WorkspaceQuery<'_>,
    repo_matches: bool,
) -> bool {
    let Some(ws) = run
        .workspace
        .as_ref()
        .filter(|ws| ws.backend == Backend::Herdr)
    else {
        return false;
    };
    // Match host: recorded runs may carry an exact target on their session.
    let session = repo
        .snapshot
        .sessions
        .iter()
        .find(|session| session.run_id == run.id);
    let host_ok = if let Some(session) = session {
        session_host_matches(session, query.target, query.host, query.session)
    } else {
        ws.host.as_deref() == query.host
            && if run.owner == Owner::Branch {
                run.id
                    == naming::workspace_run_id(
                        &query.host.map(str::to_owned),
                        &query.session.map(str::to_owned),
                        query.workspace_id,
                    )
            } else {
                query.session.is_none()
            }
    };
    if !host_ok {
        return false;
    }
    if !ws.id.is_empty() && ws.id == query.workspace_id {
        return true;
    }
    if !query.cwd.is_empty()
        && ws
            .path
            .as_deref()
            .is_some_and(|path| path == Path::new(query.cwd))
    {
        return true;
    }
    repo_matches && !ws.branch.is_empty() && query.branch == Some(ws.branch.as_str())
}

#[cfg(test)]
impl OrchestratorView {
    pub(crate) fn seed_test_snapshot(
        &mut self,
        items: Vec<Item>,
        runs: Vec<Run>,
        sessions: Vec<HerdrSession>,
        cx: &mut gpui::Context<Self>,
    ) {
        if let Some(repo) = self.repos.first_mut() {
            repo.snapshot.items = std::sync::Arc::new(items);
            repo.recorded_runs = std::sync::Arc::new(runs);
            repo.snapshot.sessions = std::sync::Arc::new(sessions);
        }
        self.refresh_rows();
        cx.notify();
    }

    pub(crate) fn open_detail_key(&self) -> Option<&str> {
        self.detail.as_ref().map(|detail| detail.key.as_str())
    }
}
