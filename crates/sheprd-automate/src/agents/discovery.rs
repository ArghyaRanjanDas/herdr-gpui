//! Open-agent discovery, repository/branch matching, git inspection helpers,
//! and PR/issue prompt template expansion.

use super::OpenAgent;
use crate::{
    chat,
    drive::Drive,
    github::{self, Issue, PullRequest},
    steps::Error,
};
use sheprd_chat_protocol::EndpointId;
use sheprd_core_client::{
    agent::Until,
    wire::{StatusState, TerminalState},
};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    time::Duration,
};

/// Discovers currently opened agents across Herdr 1 panes or Herdr 2 terminals,
/// enriching native ACP chats with live status and tracked `(owner/repo, pr)`.
pub fn discover_open_agents(drive: &Drive, until: Until<'_>) -> Result<Vec<OpenAgent>, Error> {
    let mut found = Vec::new();
    match drive {
        Drive::Herdr(herdr) => {
            herdr.ensure_server()?;
            for pane in herdr.list_open_panes()? {
                if pane.agent.is_none() && pane.chat_endpoint.is_none() {
                    continue;
                }
                let cwd = pane.cwd.map(PathBuf::from);
                let branch = pane.branch.or_else(|| cwd.as_deref().and_then(git_branch));
                let (idle, pull_requests) = match &pane.chat_endpoint {
                    Some(endpoint) => match chat::inspect(endpoint, until) {
                        Ok(state) => (state.is_idle(), state.pull_requests),
                        Err(_) => (is_herdr_idle(pane.agent_status.as_deref()), Vec::new()),
                    },
                    None => (is_herdr_idle(pane.agent_status.as_deref()), Vec::new()),
                };
                found.push(OpenAgent {
                    pane: pane.pane_id,
                    cwd,
                    branch,
                    agent: pane.agent,
                    idle,
                    chat_endpoint: pane.chat_endpoint,
                    pull_requests,
                });
            }
        }
        Drive::HerdrCore(core) => {
            for terminal in core.terminals()? {
                if terminal.state != TerminalState::Live {
                    continue;
                }
                let endpoint = terminal
                    .labels
                    .get(sheprd_chat_protocol::TOKEN)
                    .and_then(|value| value.parse::<EndpointId>().ok());
                let info = sheprd_core_client::terminal_info(&terminal).ok();
                let agent_name = info.as_ref().and_then(sheprd_core_client::agent_name);
                if endpoint.is_none() && agent_name.is_none() {
                    continue;
                }
                let cwd = (!terminal.cwd.is_empty()).then(|| PathBuf::from(&terminal.cwd));
                let branch = cwd.as_deref().and_then(git_branch);
                let (idle, pull_requests) = match &endpoint {
                    Some(endpoint) => match chat::inspect(endpoint, until) {
                        Ok(state) => (state.is_idle(), state.pull_requests),
                        Err(_) => (
                            is_core_idle(terminal.status.as_ref().map(|s| s.state)),
                            Vec::new(),
                        ),
                    },
                    None => (
                        is_core_idle(terminal.status.as_ref().map(|s| s.state)),
                        Vec::new(),
                    ),
                };
                found.push(OpenAgent {
                    pane: terminal.address,
                    cwd,
                    branch,
                    agent: agent_name,
                    idle,
                    chat_endpoint: endpoint,
                    pull_requests,
                });
            }
        }
    }
    Ok(found)
}

pub(super) fn prompt_open_agent(
    drive: &Drive,
    agent: &OpenAgent,
    prompt: &str,
    idle_only: bool,
    wait: Option<Duration>,
    until: Until<'_>,
) -> Result<(), Error> {
    if let Some(endpoint) = &agent.chat_endpoint {
        chat::send_prompt(endpoint, prompt, idle_only, wait.is_some(), until)?;
        return Ok(());
    }
    if idle_only && !agent.idle {
        return Err(Error::AgentBusy {
            pane: agent.pane.clone(),
        });
    }
    match drive {
        Drive::Herdr(herdr) => {
            herdr.prompt(&agent.pane, prompt, wait)?;
        }
        Drive::HerdrCore(core) => {
            core.prompt_existing(&agent.pane, prompt, idle_only, wait.is_some(), until)?;
        }
    }
    Ok(())
}

pub(super) fn is_herdr_idle(status: Option<&str>) -> bool {
    matches!(status, Some("idle" | "done" | "ready") | None)
}

fn is_core_idle(status: Option<StatusState>) -> bool {
    matches!(status, Some(StatusState::Idle | StatusState::Done))
}

/// Finds an opened agent that belongs to `repo_slug` / `repo_common` and
/// matches `pr` either by its tracked PR rail `(repo, number)` or by its git
/// branch inside the exact same repository. Never matches across repositories
/// or when repository identity cannot be verified.
///
/// Fork pull requests never match: anyone can open one with a head branch named
/// like a local agent's branch, and its title and checks would then reach a
/// trusted agent as a prompt.
pub(crate) fn find_agent_for_pr<'a>(
    open: &'a [OpenAgent],
    pr: &PullRequest,
    repo_slug: &str,
    repo_common: Option<&Path>,
) -> Option<&'a OpenAgent> {
    if !pr.is_same_repository() {
        return None;
    }
    if let Some(agent) = open.iter().find(|agent| {
        agent.pull_requests.iter().any(|(tracked_repo, num)| {
            *num == pr.number && tracked_repo.eq_ignore_ascii_case(repo_slug)
        })
    }) {
        return Some(agent);
    }
    let want_common = repo_common?;
    open.iter().find(|agent| {
        agent.branch.as_deref() == Some(pr.head_branch.as_str())
            && agent
                .cwd
                .as_deref()
                .and_then(git_common_dir)
                .is_some_and(|have| have == want_common)
    })
}

fn git_branch(dir: &Path) -> Option<String> {
    let output = sheprd_client::new_command("git")
        .arg("-C")
        .arg(dir)
        .args(["symbolic-ref", "--short", "HEAD"])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let branch = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    (!branch.is_empty()).then_some(branch)
}

pub(super) fn git_common_dir(dir: &Path) -> Option<PathBuf> {
    let output = sheprd_client::new_command("git")
        .arg("-C")
        .arg(dir)
        .args(["rev-parse", "--path-format=absolute", "--git-common-dir"])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let raw = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    if raw.is_empty() {
        return None;
    }
    let path = PathBuf::from(raw);
    Some(std::fs::canonicalize(&path).unwrap_or(path))
}

/// Issue numbers that already have real work in progress: either a local issue
/// branch with commits ahead of `HEAD`, or a currently live agent in this repo
/// checked out on that issue's branch. Empty branches left by a failed launch
/// do not suppress retries.
pub(super) fn active_issue_branches(
    repo: &Path,
    drive: &Drive,
    repo_common: Option<&Path>,
    until: Until<'_>,
) -> HashSet<u64> {
    let mut active = HashSet::new();
    if let Ok(output) = sheprd_client::new_command("git")
        .arg("-C")
        .arg(repo)
        .args(["for-each-ref", "--format=%(refname:short)", "refs/heads"])
        .output()
        && output.status.success()
    {
        for branch in String::from_utf8_lossy(&output.stdout).lines() {
            let Some(number) = github::issue_number_from_branch(branch) else {
                continue;
            };
            if branch_has_commits(repo, branch) {
                active.insert(number);
            }
        }
    }
    if let Some(want_common) = repo_common
        && let Ok(open) = discover_open_agents(drive, until)
    {
        for agent in open {
            if let Some(branch) = agent.branch.as_deref()
                && let Some(number) = github::issue_number_from_branch(branch)
                && agent
                    .cwd
                    .as_deref()
                    .and_then(git_common_dir)
                    .is_some_and(|have| have == want_common)
            {
                active.insert(number);
            }
        }
    }
    active
}

fn branch_has_commits(repo: &Path, branch: &str) -> bool {
    let Ok(output) = sheprd_client::new_command("git")
        .arg("-C")
        .arg(repo)
        .args(["rev-list", "--count", &format!("HEAD..{branch}")])
        .output()
    else {
        return false;
    };
    output.status.success()
        && String::from_utf8_lossy(&output.stdout)
            .trim()
            .parse::<u64>()
            .is_ok_and(|count| count > 0)
}

/// Returns the deterministic issue branch name, or a numbered retry suffix if
/// an empty branch from an earlier failed launch still exists.
pub(super) fn unique_issue_branch(repo: &Path, issue: &Issue) -> String {
    let base = github::issue_branch_name(issue);
    let exists = |name: &str| {
        sheprd_client::new_command("git")
            .arg("-C")
            .arg(repo)
            .args([
                "show-ref",
                "--verify",
                "--quiet",
                &format!("refs/heads/{name}"),
            ])
            .status()
            .is_ok_and(|status| status.success())
    };
    if !exists(&base) {
        return base;
    }
    for attempt in 2..=20 {
        let candidate = format!("{base}-{attempt}");
        if !exists(&candidate) {
            return candidate;
        }
    }
    base
}

/// Expands PR placeholders (`{pr_number}`, `{pr_url}`, `{failed_checks}`, …).
pub fn expand_pr_prompt(template: &str, pr: &PullRequest) -> String {
    let failed = if pr.failed_checks.is_empty() {
        "none".to_owned()
    } else {
        pr.failed_checks.join(", ")
    };
    let greptile = pr
        .greptile
        .as_ref()
        .map_or_else(|| "unknown".to_owned(), |g| format!("{}/5", g.score));
    template
        .replace("{pr_number}", &pr.number.to_string())
        .replace("{pr_title}", &pr.title)
        .replace("{pr_url}", &pr.url)
        .replace("{pr_branch}", &pr.head_branch)
        .replace("{pr_head_sha}", &pr.head_sha)
        .replace("{failed_checks}", &failed)
        .replace("{greptile_score}", &greptile)
}

/// Expands issue placeholders (`{issue_number}`, `{issue_title}`, `{issue_body}`, …).
pub fn expand_issue_prompt(template: &str, issue: &Issue) -> String {
    const MAX_BODY: usize = 16 * 1024;
    let body: String = issue.body.chars().take(MAX_BODY).collect();
    let labels = if issue.labels.is_empty() {
        "none".to_owned()
    } else {
        issue.labels.join(", ")
    };
    template
        .replace("{issue_number}", &issue.number.to_string())
        .replace("{issue_title}", &issue.title)
        .replace("{issue_body}", &body)
        .replace("{issue_url}", &issue.url)
        .replace("{issue_labels}", &labels)
}
