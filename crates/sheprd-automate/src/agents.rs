//! Open-agent discovery, native chat / terminal agent launching, multi-turn
//! prompting, and the `prompt_agent`, `pr_agents`, and `issue_agents` steps.

use crate::{
    chat,
    drive::Drive,
    github::{self, Issue, PullRequest},
    herdr_core::AgentStart,
    process,
    steps::{Error, Outcome, StepContext, StepResult, note},
    store::AgentRow,
};
use sheprd_automation::{AgentMode, Dedupe, IssueSort, PrCondition};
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

/// One currently opened agent tab/pane/terminal discovered on this host.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenAgent {
    pub pane: String,
    pub cwd: Option<PathBuf>,
    pub branch: Option<String>,
    pub agent: Option<String>,
    pub idle: bool,
    pub chat_endpoint: Option<EndpointId>,
    pub pull_requests: Vec<u64>,
}

/// Parameters for starting a new agent (terminal or native chat) in a new worktree.
pub struct LaunchAgent<'a> {
    pub position: u32,
    pub harness: &'a str,
    pub mode: AgentMode,
    pub prompt: &'a str,
    pub follow_ups: &'a [String],
    pub worktree: Option<&'a str>,
    pub base: Option<&'a str>,
    pub wait: Option<Duration>,
}

/// Parameters for `pr_agents`.
pub struct PrAgentsStep<'a> {
    pub when: PrCondition,
    pub prompt: &'a str,
    pub limit: u32,
    pub idle_only: bool,
    pub once_per: Dedupe,
    pub wait: Option<Duration>,
}

/// Parameters for `issue_agents`.
pub struct IssueAgentsStep<'a> {
    pub position: u32,
    pub harness: &'a str,
    pub mode: AgentMode,
    pub prompt: &'a str,
    pub follow_ups: &'a [String],
    pub base: Option<&'a str>,
    pub sort: IssueSort,
    pub labels: &'a [String],
    pub exclude_labels: &'a [String],
    pub limit: u32,
    pub once_per: Dedupe,
    pub wait: Option<Duration>,
}

/// Starts a single agent (terminal or native chat) in a new worktree, records
/// it in the store, sends the initial prompt, and runs any chained follow-up
/// prompts turn-by-turn.
pub fn execute_agent(
    context: &StepContext<'_>,
    log: &Path,
    step: &LaunchAgent<'_>,
    until: Until<'_>,
) -> Outcome {
    let repo = context.repo.ok_or(Error::NoRepository)?;
    let branch = step.worktree.map(str::to_owned).unwrap_or_else(|| {
        format!(
            "automate/{}-{}-{}",
            context.script_name, context.run, step.position
        )
    });
    let launched = launch_one(
        context,
        repo,
        &branch,
        step.base,
        step.harness,
        step.mode,
        step.position,
        until,
    )?;
    if let Err(error) = deliver_turns(
        context.drive,
        &launched.pane,
        launched.chat_endpoint.as_ref(),
        step.prompt,
        step.follow_ups,
        step.wait,
        until,
    ) {
        let reason = error.to_string();
        note(log, &reason);
        return Ok(StepResult {
            log_tail: process::tail(log, process::TAIL_BYTES)
                .map(|(text, _)| text)
                .unwrap_or(reason),
            worktree: Some(launched.cwd),
            pane: Some(launched.pane.clone()),
            run_id: Some(launched.pane),
            ..StepResult::default()
        });
    }
    let kind_word = match step.mode {
        AgentMode::Chat => "chat",
        AgentMode::Terminal => "agent",
    };
    let turns = 1 + step.follow_ups.len();
    let waited = if step.wait.is_some() {
        ", and it finished"
    } else {
        ""
    };
    let summary = format!(
        "started {} {kind_word} in pane {} at {} and sent {} prompt(s){waited}",
        step.harness, launched.pane, launched.cwd, turns
    );
    note(log, &summary);
    Ok(StepResult {
        ok: true,
        log_tail: summary,
        worktree: Some(launched.cwd),
        pane: Some(launched.pane.clone()),
        run_id: Some(launched.pane),
        ..StepResult::default()
    })
}

/// Sends a prompt to an already-opened agent or native chat pane/terminal.
pub fn execute_prompt_agent(
    context: &StepContext<'_>,
    log: &Path,
    target: &str,
    prompt: &str,
    idle_only: bool,
    wait: Option<Duration>,
    until: Until<'_>,
) -> Outcome {
    let agents = discover_open_agents(context.drive, until)?;
    let found = agents.into_iter().find(|agent| agent.pane == target);
    match found {
        Some(agent) => {
            prompt_open_agent(context.drive, &agent, prompt, idle_only, wait, until)?;
            let line = format!("prompted opened agent {}", agent.pane);
            note(log, &line);
            Ok(StepResult {
                ok: true,
                log_tail: line,
                pane: Some(agent.pane.clone()),
                run_id: Some(agent.pane),
                ..StepResult::default()
            })
        }
        None => {
            // Fall back to direct pane/terminal addressing when not in the open-agent list.
            match context.drive {
                Drive::Herdr(herdr) => {
                    herdr.ensure_server()?;
                    if idle_only {
                        let info = herdr.pane_agent(target)?;
                        if !is_herdr_idle(info.agent_status.as_deref()) {
                            return Err(Error::AgentBusy {
                                pane: target.to_owned(),
                            });
                        }
                    }
                    herdr.prompt(target, prompt, wait)?;
                }
                Drive::HerdrCore(core) => {
                    core.prompt_existing(target, prompt, idle_only, wait.is_some(), until)?;
                }
            }
            let line = format!("prompted agent {target}");
            note(log, &line);
            Ok(StepResult {
                ok: true,
                log_tail: line,
                pane: Some(target.to_owned()),
                run_id: Some(target.to_owned()),
                ..StepResult::default()
            })
        }
    }
}

/// Checks open GitHub PRs that have an opened agent and prompts every matching
/// agent (respecting `limit`, `idle_only`, and `once_per` deduplication).
pub fn execute_pr_agents(
    context: &StepContext<'_>,
    log: &Path,
    step: &PrAgentsStep<'_>,
    until: Until<'_>,
) -> Outcome {
    let repo = context.repo.ok_or(Error::NoRepository)?;
    let repo_common = git_common_dir(repo);
    let prs = github::list_open_prs(repo, until)?;
    let open = discover_open_agents(context.drive, until)?;
    let mut prompted = 0u32;
    let mut skipped_busy = 0u32;
    let mut skipped_dedupe = 0u32;
    let mut last_pane: Option<String> = None;
    let mut notes = Vec::new();

    for pr in &prs {
        if prompted >= step.limit {
            break;
        }
        let Some(review_fp) = github::matches_pr_condition(pr, step.when) else {
            continue;
        };
        let Some(agent) = find_agent_for_pr(&open, pr, repo_common.as_deref()) else {
            continue;
        };
        let item_key = format!("pr:{}", pr.number);
        let dedupe_fp = match step.once_per {
            Dedupe::Commit => Some(pr.head_sha.clone()),
            Dedupe::Review => Some(review_fp),
            Dedupe::None | Dedupe::Issue => None,
        };
        if let Some(fp) = dedupe_fp.as_deref()
            && context
                .store
                .has_dispatch(context.script_path, "pr_agents", &item_key, fp)?
        {
            skipped_dedupe += 1;
            continue;
        }
        if step.idle_only && !agent.idle {
            skipped_busy += 1;
            notes.push(format!(
                "skipped PR #{} ({}): agent {} is busy",
                pr.number, pr.head_branch, agent.pane
            ));
            continue;
        }
        let rendered = expand_pr_prompt(step.prompt, pr);
        match prompt_open_agent(
            context.drive,
            agent,
            &rendered,
            step.idle_only,
            step.wait,
            until,
        ) {
            Ok(()) => {
                prompted += 1;
                last_pane = Some(agent.pane.clone());
                if let Some(fp) = dedupe_fp.as_deref() {
                    context.store.record_dispatch(
                        context.script_path,
                        "pr_agents",
                        &item_key,
                        fp,
                        Some(&agent.pane),
                        (context.now)(),
                    )?;
                }
                notes.push(format!(
                    "prompted agent {} for PR #{} ({})",
                    agent.pane, pr.number, pr.head_branch
                ));
            }
            Err(Error::Chat(chat::Error::Busy)) | Err(Error::AgentBusy { .. }) => {
                skipped_busy += 1;
                notes.push(format!(
                    "skipped PR #{}: agent {} became busy",
                    pr.number, agent.pane
                ));
            }
            Err(error) => return Err(error),
        }
    }

    let summary = format!(
        "checked {} open PR(s) against {} opened agent(s): prompted {prompted}, skipped {skipped_busy} busy, {skipped_dedupe} already handled",
        prs.len(),
        open.len()
    );
    note(log, &summary);
    for line in &notes {
        note(log, line);
    }
    let tail = if notes.is_empty() {
        summary
    } else {
        format!("{summary}\n{}", notes.join("\n"))
    };
    Ok(StepResult {
        ok: true,
        log_tail: tail,
        pane: last_pane.clone(),
        run_id: last_pane,
        ..StepResult::default()
    })
}

/// Pulls open GitHub issues, sorts them, skips already-worked issues, and
/// launches up to `limit` new workspaces/worktrees with native chats or
/// terminal agents, running multi-turn prompts when configured.
pub fn execute_issue_agents(
    context: &StepContext<'_>,
    log: &Path,
    step: &IssueAgentsStep<'_>,
    until: Until<'_>,
) -> Outcome {
    let repo = context.repo.ok_or(Error::NoRepository)?;
    let fetched = github::list_open_issues(repo, until)?;
    let mut issues = fetched.issues;
    github::filter_and_sort_issues(&mut issues, step.labels, step.exclude_labels, step.sort);
    let existing_branches = local_issue_branches(repo);

    let mut launched_runs: Vec<(Issue, Launched)> = Vec::new();
    let mut skipped = 0u32;
    let mut notes = Vec::new();

    for issue in issues {
        if launched_runs.len() >= step.limit as usize {
            break;
        }
        if fetched.linked_to_pr.contains(&issue.number) || existing_branches.contains(&issue.number)
        {
            skipped += 1;
            continue;
        }
        let item_key = format!("issue:{}", issue.number);
        if step.once_per == Dedupe::Issue
            && context.store.has_dispatch(
                context.script_path,
                "issue_agents",
                &item_key,
                "dispatched",
            )?
        {
            skipped += 1;
            continue;
        }
        // Check script/host agent and daily token caps before launching each agent.
        let reservation = match (context.reserve_agent)() {
            Ok(slot) => slot,
            Err(reason) => {
                notes.push(format!(
                    "stopped launching further issue agents before #{}: {reason}",
                    issue.number
                ));
                break;
            }
        };
        context.reserved.set(Some(reservation));
        let branch = github::issue_branch_name(&issue);
        let agent_pos = if launched_runs.is_empty() {
            step.position
        } else {
            10_000 + step.position * 100 + u32::try_from(launched_runs.len()).unwrap_or(99)
        };
        let launched = launch_one(
            context,
            repo,
            &branch,
            step.base,
            step.harness,
            step.mode,
            agent_pos,
            until,
        )?;
        if step.once_per == Dedupe::Issue {
            context.store.record_dispatch(
                context.script_path,
                "issue_agents",
                &item_key,
                "dispatched",
                Some(&launched.pane),
                (context.now)(),
            )?;
        }
        notes.push(format!(
            "started {} {} for issue #{} ({}) in {} (pane {})",
            step.harness, step.mode, issue.number, issue.title, launched.cwd, launched.pane
        ));
        launched_runs.push((issue, launched));
    }

    // Deliver the initial prompt and any chained follow-up prompts for each started issue agent.
    let mut last_pane = None;
    let mut last_worktree = None;
    for (issue, launched) in &launched_runs {
        last_pane = Some(launched.pane.clone());
        last_worktree = Some(launched.cwd.clone());
        let first = expand_issue_prompt(step.prompt, issue);
        let follow_ups: Vec<String> = step
            .follow_ups
            .iter()
            .map(|text| expand_issue_prompt(text, issue))
            .collect();
        deliver_turns(
            context.drive,
            &launched.pane,
            launched.chat_endpoint.as_ref(),
            &first,
            &follow_ups,
            step.wait,
            until,
        )?;
    }

    let summary = format!(
        "launched {} issue agent(s) (skipped {skipped} already handled or linked to PRs)",
        launched_runs.len()
    );
    note(log, &summary);
    for line in &notes {
        note(log, line);
    }
    let tail = if notes.is_empty() {
        summary
    } else {
        format!("{summary}\n{}", notes.join("\n"))
    };
    Ok(StepResult {
        ok: true,
        log_tail: tail,
        worktree: last_worktree,
        pane: last_pane.clone(),
        run_id: last_pane,
        ..StepResult::default()
    })
}

struct Launched {
    pane: String,
    cwd: String,
    chat_endpoint: Option<EndpointId>,
}

#[allow(clippy::too_many_arguments)]
fn launch_one(
    context: &StepContext<'_>,
    repo: &Path,
    branch: &str,
    base: Option<&str>,
    harness: &str,
    mode: AgentMode,
    agent_position: u32,
    until: Until<'_>,
) -> Result<Launched, Error> {
    let label = format!("{}-{}", context.script_name, context.run);
    let (pane, cwd, chat_endpoint) = match mode {
        AgentMode::Terminal => match context.drive {
            Drive::Herdr(herdr) => {
                herdr.ensure_server()?;
                let created = herdr.create_worktree(repo, branch, base)?;
                herdr.start_agent(&label, harness, &created.pane)?;
                (created.pane, created.path, None)
            }
            Drive::HerdrCore(core) => {
                let started = core.start_agent(
                    &AgentStart {
                        repo,
                        branch,
                        base,
                        harness,
                        label: &label,
                    },
                    until,
                )?;
                (
                    started.terminal,
                    started.checkout.to_string_lossy().into_owned(),
                    None,
                )
            }
        },
        AgentMode::Chat => {
            let acp = chat::find_program().ok_or(Error::Chat(chat::Error::ProgramMissing))?;
            let endpoint = EndpointId::random();
            match context.drive {
                Drive::Herdr(herdr) => {
                    herdr.ensure_server()?;
                    let created = herdr.create_worktree(repo, branch, base)?;
                    herdr.start_chat_in_pane(&created.pane, &acp, harness, &endpoint)?;
                    (created.pane, created.path, Some(endpoint))
                }
                Drive::HerdrCore(core) => {
                    let started = core.start_chat(
                        &AgentStart {
                            repo,
                            branch,
                            base,
                            harness,
                            label: &label,
                        },
                        &acp,
                        &endpoint,
                        until,
                    )?;
                    (
                        started.terminal,
                        started.checkout.to_string_lossy().into_owned(),
                        Some(endpoint),
                    )
                }
            }
        }
    };
    let row = AgentRow {
        run: context.run,
        position: agent_position,
        path: context.script_path.to_owned(),
        harness: harness.to_owned(),
        pane: pane.clone(),
        cwd: cwd.clone(),
        started_at: (context.now)(),
        terminals: context.drive.terminals(),
        ..AgentRow::default()
    };
    context.store.add_agent(&row)?;
    drop(context.reserved.take());
    Ok(Launched {
        pane,
        cwd,
        chat_endpoint,
    })
}

fn deliver_turns(
    drive: &Drive,
    pane: &str,
    chat_endpoint: Option<&EndpointId>,
    first: &str,
    follow_ups: &[String],
    wait_last: Option<Duration>,
    until: Until<'_>,
) -> Result<(), Error> {
    if let Some(endpoint) = chat_endpoint {
        chat::wait_ready(endpoint, until)?;
        let total = 1 + follow_ups.len();
        for (index, prompt) in std::iter::once(first)
            .chain(follow_ups.iter().map(String::as_str))
            .enumerate()
        {
            let is_last = index + 1 == total;
            let wait = !is_last || wait_last.is_some();
            chat::send_prompt(endpoint, prompt, false, wait, until)?;
        }
        return Ok(());
    }
    let total = 1 + follow_ups.len();
    for (index, prompt) in std::iter::once(first)
        .chain(follow_ups.iter().map(String::as_str))
        .enumerate()
    {
        let is_last = index + 1 == total;
        let wait_duration = if !is_last {
            Some(
                until
                    .deadline
                    .saturating_duration_since(std::time::Instant::now()),
            )
        } else {
            wait_last
        };
        match drive {
            Drive::Herdr(herdr) => herdr.prompt(pane, prompt, wait_duration)?,
            Drive::HerdrCore(core) => core.prompt(pane, prompt, wait_duration.is_some(), until)?,
        }
    }
    Ok(())
}

/// Discovers currently opened agents across Herdr 1 panes or Herdr 2 terminals,
/// enriching native ACP chats with live status and tracked pull requests.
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

fn prompt_open_agent(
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

fn is_herdr_idle(status: Option<&str>) -> bool {
    matches!(status, Some("idle" | "done" | "ready") | None)
}

fn is_core_idle(status: Option<StatusState>) -> bool {
    matches!(status, Some(StatusState::Idle | StatusState::Done))
}

fn find_agent_for_pr<'a>(
    open: &'a [OpenAgent],
    pr: &PullRequest,
    repo_common: Option<&Path>,
) -> Option<&'a OpenAgent> {
    // 1. Direct match via the chat's tracked PR rail.
    if let Some(agent) = open
        .iter()
        .find(|agent| agent.pull_requests.contains(&pr.number))
    {
        return Some(agent);
    }
    // 2. Match via branch name in the same repository (including worktrees).
    open.iter().find(|agent| {
        if agent.branch.as_deref() != Some(pr.head_branch.as_str()) {
            return false;
        }
        match (repo_common, agent.cwd.as_deref().and_then(git_common_dir)) {
            (Some(want), Some(have)) => want == have,
            // When tests or mocks omit cwd, branch match alone suffices.
            (_, None) | (None, _) => true,
        }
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

fn git_common_dir(dir: &Path) -> Option<PathBuf> {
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

fn local_issue_branches(repo: &Path) -> HashSet<u64> {
    let Ok(output) = sheprd_client::new_command("git")
        .arg("-C")
        .arg(repo)
        .args(["for-each-ref", "--format=%(refname:short)", "refs/heads"])
        .output()
    else {
        return HashSet::new();
    };
    if !output.status.success() {
        return HashSet::new();
    }
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(github::issue_number_from_branch)
        .collect()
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
