//! GitHub pull request, Greptile review, CI check, and issue queries for
//! `pr_agents` and `issue_agents` steps. Uses `gh api graphql` with bounded
//! output, deadlines, and cancellation so the daemon stays lightweight and
//! works on remote hosts too.

use serde_json::Value;
use sheprd_automation::{IssueSort, PrCondition};
use sheprd_core_client::agent::Until;
use std::{
    collections::HashSet,
    io::Read,
    path::{Path, PathBuf},
    process::{Output, Stdio},
    thread,
    time::Duration,
};

const MAX_OUTPUT: u64 = 4 * 1024 * 1024;
const POLL: Duration = Duration::from_millis(100);

const OPEN_PRS_QUERY: &str = r#"query($owner: String!, $repo: String!) {
  repository(owner: $owner, name: $repo) {
    pullRequests(first: 50, states: OPEN, orderBy: {field: UPDATED_AT, direction: DESC}) {
      nodes {
        number
        title
        url
        headRefName
        headRefOid
        reviewDecision
        mergeStateStatus
        commits(last: 1) {
          nodes {
            commit {
              statusCheckRollup {
                contexts(first: 50) {
                  nodes {
                    __typename
                    ... on CheckRun { name status conclusion }
                    ... on StatusContext { context state }
                  }
                }
              }
            }
          }
        }
        comments(last: 30) {
          nodes {
            id
            updatedAt
            body
            author { login }
          }
        }
        reviews(last: 20) {
          nodes {
            id
            updatedAt
            state
            body
            author { login }
          }
        }
      }
    }
  }
}"#;

const OPEN_ISSUES_QUERY: &str = r#"query($owner: String!, $repo: String!) {
  repository(owner: $owner, name: $repo) {
    issues(first: 100, states: OPEN, orderBy: {field: UPDATED_AT, direction: DESC}) {
      nodes {
        number
        title
        body
        url
        createdAt
        updatedAt
        labels(first: 20) { nodes { name } }
        comments { totalCount }
        reactions { totalCount }
      }
    }
    pullRequests(first: 50, states: OPEN, orderBy: {field: UPDATED_AT, direction: DESC}) {
      nodes {
        number
        headRefName
        body
        closingIssuesReferences(first: 10) { nodes { number } }
      }
    }
  }
}"#;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("gh {command} failed: {message}")]
    Command { command: String, message: String },
    #[error("could not run {program}: {source}", program = program.display())]
    Launch {
        program: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("repository origin remote is not a GitHub repository: {0}")]
    NotGitHub(String),
    #[error("gh answered unexpected JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error("gh query was stopped on request")]
    Stopped,
    #[error("gh query ran past the step's timeout")]
    TimedOut,
}

pub type Result<T, E = Error> = std::result::Result<T, E>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GreptileReview {
    pub score: u8,
    pub fingerprint: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PullRequest {
    pub number: u64,
    pub title: String,
    pub url: String,
    pub head_branch: String,
    pub head_sha: String,
    pub review_decision: Option<String>,
    pub merge_state: Option<String>,
    pub failed_checks: Vec<String>,
    pub greptile: Option<GreptileReview>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Issue {
    pub number: u64,
    pub title: String,
    pub body: String,
    pub url: String,
    pub labels: Vec<String>,
    pub comments: u64,
    pub reactions: u64,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OpenIssues {
    pub issues: Vec<Issue>,
    /// Issue numbers already linked to an open PR (via closing references or branch name).
    pub linked_to_pr: HashSet<u64>,
}

/// Resolves `owner/repo` from `repo`'s `origin` remote URL.
pub fn repo_slug(repo: &Path) -> Result<(String, String)> {
    let output = sheprd_client::new_command("git")
        .arg("-C")
        .arg(repo)
        .args(["remote", "get-url", "origin"])
        .output()
        .map_err(|source| Error::Launch {
            program: PathBuf::from("git"),
            source,
        })?;
    if !output.status.success() {
        return Err(Error::Command {
            command: "git remote get-url origin".to_owned(),
            message: String::from_utf8_lossy(&output.stderr).trim().to_owned(),
        });
    }
    let url = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    parse_github_slug(&url).ok_or(Error::NotGitHub(url))
}

/// Parses `owner/repo` from HTTPS or SSH GitHub remote URLs.
pub fn parse_github_slug(remote: &str) -> Option<(String, String)> {
    let trimmed = remote.trim().trim_end_matches('/');
    let path = trimmed
        .strip_prefix("https://github.com/")
        .or_else(|| trimmed.strip_prefix("http://github.com/"))
        .or_else(|| trimmed.strip_prefix("git@github.com:"))
        .or_else(|| trimmed.strip_prefix("ssh://git@github.com/"))?;
    let path = path.strip_suffix(".git").unwrap_or(path);
    let (owner, name) = path.split_once('/')?;
    if owner.is_empty() || name.is_empty() || name.contains('/') {
        return None;
    }
    Some((owner.to_owned(), name.to_owned()))
}

pub fn list_open_prs(repo: &Path, until: Until<'_>) -> Result<Vec<PullRequest>> {
    let (owner, name) = repo_slug(repo)?;
    let data = graphql(repo, OPEN_PRS_QUERY, &owner, &name, until)?;
    Ok(parse_open_prs(&data))
}

pub fn list_open_issues(repo: &Path, until: Until<'_>) -> Result<OpenIssues> {
    let (owner, name) = repo_slug(repo)?;
    let data = graphql(repo, OPEN_ISSUES_QUERY, &owner, &name, until)?;
    Ok(parse_open_issues(&data))
}

fn find_gh() -> PathBuf {
    if let Some(custom) = std::env::var_os("HERDR_AUTOMATE_GH").filter(|v| !v.is_empty()) {
        return PathBuf::from(custom);
    }
    let name = if cfg!(windows) { "gh.exe" } else { "gh" };
    let mut candidates = std::env::var_os("PATH")
        .map(|path| {
            std::env::split_paths(&path)
                .map(|dir| dir.join(name))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    for dir in [
        "/opt/homebrew/bin",
        "/usr/local/bin",
        "/home/linuxbrew/.linuxbrew/bin",
    ] {
        candidates.push(Path::new(dir).join(name));
    }
    candidates
        .into_iter()
        .find(|path| path.is_file())
        .unwrap_or_else(|| PathBuf::from(name))
}

fn graphql(repo: &Path, query: &str, owner: &str, name: &str, until: Until<'_>) -> Result<Value> {
    check_until(until)?;
    let program = find_gh();
    let mut command = sheprd_client::new_command(&program);
    command
        .current_dir(repo)
        .args([
            "api",
            "graphql",
            "-f",
            &format!("query={query}"),
            "-F",
            &format!("owner={owner}"),
            "-F",
            &format!("repo={name}"),
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command.spawn().map_err(|source| Error::Launch {
        program: program.clone(),
        source,
    })?;
    let stdout = drain(child.stdout.take());
    let stderr = drain(child.stderr.take());
    let status = loop {
        if let Some(status) = child.try_wait().map_err(|source| Error::Launch {
            program: program.clone(),
            source,
        })? {
            break status;
        }
        if let Err(error) = check_until(until) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(error);
        }
        thread::sleep(POLL);
    };
    let output = Output {
        status,
        stdout: stdout.join().unwrap_or_default(),
        stderr: stderr.join().unwrap_or_default(),
    };
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        let message = if !stderr.trim().is_empty() {
            stderr.trim().to_owned()
        } else {
            stdout.trim().to_owned()
        };
        return Err(Error::Command {
            command: "api graphql".to_owned(),
            message,
        });
    }
    let body: Value = serde_json::from_slice(&output.stdout)?;
    if let Some(errors) = body.get("errors").and_then(Value::as_array)
        && !errors.is_empty()
    {
        let message = errors
            .iter()
            .filter_map(|e| e.get("message").and_then(Value::as_str))
            .collect::<Vec<_>>()
            .join("; ");
        return Err(Error::Command {
            command: "api graphql".to_owned(),
            message,
        });
    }
    Ok(body)
}

fn check_until(until: Until<'_>) -> Result<()> {
    match until.check() {
        Ok(()) => Ok(()),
        Err(sheprd_core_client::Error::Stopped) => Err(Error::Stopped),
        Err(_) => Err(Error::TimedOut),
    }
}

fn drain(stream: Option<impl Read + Send + 'static>) -> thread::JoinHandle<Vec<u8>> {
    thread::spawn(move || {
        let mut bytes = Vec::new();
        if let Some(stream) = stream {
            let _ = stream.take(MAX_OUTPUT).read_to_end(&mut bytes);
        }
        bytes
    })
}

pub fn parse_open_prs(body: &Value) -> Vec<PullRequest> {
    let Some(nodes) = body
        .pointer("/data/repository/pullRequests/nodes")
        .and_then(Value::as_array)
    else {
        return Vec::new();
    };
    nodes.iter().filter_map(parse_pr_node).collect()
}

fn parse_pr_node(node: &Value) -> Option<PullRequest> {
    let number = node.get("number")?.as_u64()?;
    let title = node.get("title")?.as_str()?.to_owned();
    let url = node.get("url")?.as_str()?.to_owned();
    let head_branch = node.get("headRefName")?.as_str()?.to_owned();
    let head_sha = node.get("headRefOid")?.as_str()?.to_owned();
    let review_decision = node
        .get("reviewDecision")
        .and_then(Value::as_str)
        .map(str::to_owned);
    let merge_state = node
        .get("mergeStateStatus")
        .and_then(Value::as_str)
        .map(str::to_owned);
    let mut failed_checks = Vec::new();
    let mut greptile_check_failed = false;
    if let Some(contexts) = node
        .pointer("/commits/nodes/0/commit/statusCheckRollup/contexts/nodes")
        .and_then(Value::as_array)
    {
        for context in contexts {
            let typename = context
                .get("__typename")
                .and_then(Value::as_str)
                .unwrap_or_default();
            match typename {
                "CheckRun" => {
                    let name = context
                        .get("name")
                        .and_then(Value::as_str)
                        .unwrap_or_default();
                    let conclusion = context
                        .get("conclusion")
                        .and_then(Value::as_str)
                        .unwrap_or_default();
                    if matches!(
                        conclusion,
                        "FAILURE" | "TIMED_OUT" | "STARTUP_FAILURE" | "ACTION_REQUIRED"
                    ) {
                        if !name.is_empty() {
                            failed_checks.push(name.to_owned());
                        }
                        if name.to_ascii_lowercase().contains("greptile") {
                            greptile_check_failed = true;
                        }
                    }
                }
                "StatusContext" => {
                    let name = context
                        .get("context")
                        .and_then(Value::as_str)
                        .unwrap_or_default();
                    let state = context
                        .get("state")
                        .and_then(Value::as_str)
                        .unwrap_or_default();
                    if matches!(state, "FAILURE" | "ERROR") {
                        if !name.is_empty() {
                            failed_checks.push(name.to_owned());
                        }
                        if name.to_ascii_lowercase().contains("greptile") {
                            greptile_check_failed = true;
                        }
                    }
                }
                _ => {}
            }
        }
    }
    let mut latest_greptile: Option<(String, GreptileReview)> = None;
    for path in ["/comments/nodes", "/reviews/nodes"] {
        if let Some(entries) = node.pointer(path).and_then(Value::as_array) {
            for entry in entries {
                let login = entry
                    .pointer("/author/login")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                if !login.to_ascii_lowercase().contains("greptile") {
                    continue;
                }
                let body = entry
                    .get("body")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                let Some(score) = parse_greptile_score(body) else {
                    continue;
                };
                let updated = entry
                    .get("updatedAt")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned();
                let id = entry.get("id").and_then(Value::as_str).unwrap_or_default();
                let fingerprint = format!("{id}:{updated}:{score}");
                let newer = latest_greptile
                    .as_ref()
                    .is_none_or(|(prev_updated, _)| updated >= *prev_updated);
                if newer {
                    latest_greptile = Some((updated, GreptileReview { score, fingerprint }));
                }
            }
        }
    }
    let greptile = latest_greptile.map(|(_, review)| review).or_else(|| {
        greptile_check_failed.then(|| GreptileReview {
            score: 0,
            fingerprint: format!("check:{head_sha}"),
        })
    });
    Some(PullRequest {
        number,
        title,
        url,
        head_branch,
        head_sha,
        review_decision,
        merge_state,
        failed_checks,
        greptile,
    })
}

/// Extracts Greptile's `N/5` confidence/review score from a comment or review body.
pub fn parse_greptile_score(body: &str) -> Option<u8> {
    let bytes = body.as_bytes();
    let mut best: Option<u8> = None;
    for index in 0..bytes.len() {
        if bytes[index] != b'/' || index == 0 || index + 1 >= bytes.len() {
            continue;
        }
        let digit = bytes[index - 1];
        let denom = bytes[index + 1];
        if !digit.is_ascii_digit() || denom != b'5' {
            continue;
        }
        // Reject multi-digit numbers like 14/5 or 4/50.
        if index >= 2 && bytes[index - 2].is_ascii_digit() {
            continue;
        }
        if index + 2 < bytes.len() && bytes[index + 2].is_ascii_digit() {
            continue;
        }
        let score = digit - b'0';
        if score <= 5 {
            // Prefer the last score mentioned on a confidence/score line, else any N/5.
            let line_start = body[..index].rfind('\n').map_or(0, |pos| pos + 1);
            let line_end = body[index..]
                .find('\n')
                .map_or(body.len(), |pos| index + pos);
            let line = body[line_start..line_end].to_ascii_lowercase();
            if line.contains("confidence") || line.contains("score") || line.contains("greptile") {
                return Some(score);
            }
            best = Some(score);
        }
    }
    best
}

/// Whether `pr` satisfies `condition`, returning a review-level fingerprint when matched.
pub fn matches_pr_condition(pr: &PullRequest, condition: PrCondition) -> Option<String> {
    match condition {
        PrCondition::GreptileBelow5 => pr
            .greptile
            .as_ref()
            .filter(|review| review.score < 5)
            .map(|review| format!("{}:{}", pr.head_sha, review.fingerprint)),
        PrCondition::CiFailed => (!pr.failed_checks.is_empty()).then(|| {
            let mut failed = pr.failed_checks.clone();
            failed.sort();
            format!("{}:{}", pr.head_sha, failed.join(","))
        }),
        PrCondition::ChangesRequested => (pr.review_decision.as_deref()
            == Some("CHANGES_REQUESTED"))
        .then(|| format!("{}:changes_requested", pr.head_sha)),
        PrCondition::Conflicts => {
            matches!(pr.merge_state.as_deref(), Some("CONFLICTING" | "DIRTY"))
                .then(|| format!("{}:conflicts", pr.head_sha))
        }
        PrCondition::Any => Some(pr.head_sha.clone()),
    }
}

pub fn parse_open_issues(body: &Value) -> OpenIssues {
    let mut linked_to_pr = HashSet::new();
    if let Some(prs) = body
        .pointer("/data/repository/pullRequests/nodes")
        .and_then(Value::as_array)
    {
        for pr in prs {
            if let Some(refs) = pr
                .pointer("/closingIssuesReferences/nodes")
                .and_then(Value::as_array)
            {
                for item in refs {
                    if let Some(number) = item.get("number").and_then(Value::as_u64) {
                        linked_to_pr.insert(number);
                    }
                }
            }
            if let Some(branch) = pr.get("headRefName").and_then(Value::as_str)
                && let Some(number) = issue_number_from_branch(branch)
            {
                linked_to_pr.insert(number);
            }
        }
    }
    let issues = body
        .pointer("/data/repository/issues/nodes")
        .and_then(Value::as_array)
        .map(|nodes| nodes.iter().filter_map(parse_issue_node).collect())
        .unwrap_or_default();
    OpenIssues {
        issues,
        linked_to_pr,
    }
}

fn parse_issue_node(node: &Value) -> Option<Issue> {
    let number = node.get("number")?.as_u64()?;
    let title = node.get("title")?.as_str()?.to_owned();
    let body = node
        .get("body")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let url = node.get("url")?.as_str()?.to_owned();
    let created_at = node
        .get("createdAt")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let updated_at = node
        .get("updatedAt")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let labels = node
        .pointer("/labels/nodes")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|label| label.get("name").and_then(Value::as_str).map(str::to_owned))
                .collect()
        })
        .unwrap_or_default();
    let comments = node
        .pointer("/comments/totalCount")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let reactions = node
        .pointer("/reactions/totalCount")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    Some(Issue {
        number,
        title,
        body,
        url,
        labels,
        comments,
        reactions,
        created_at,
        updated_at,
    })
}

/// Deterministic importance score for ranking open issues.
pub fn importance_score(issue: &Issue) -> i64 {
    let mut score = 0i64;
    for label in &issue.labels {
        let lower = label.to_ascii_lowercase();
        if lower.contains("p0")
            || lower.contains("critical")
            || lower.contains("urgent")
            || lower.contains("blocker")
            || lower.contains("sev0")
            || lower.contains("sev-0")
        {
            score += 1_000;
        } else if lower.contains("security") || lower.contains("vulnerability") {
            score += 800;
        } else if lower.contains("p1")
            || lower.contains("high")
            || lower.contains("sev1")
            || lower.contains("sev-1")
            || lower.contains("crash")
        {
            score += 500;
        } else if lower == "bug" || lower.contains("regression") {
            score += 250;
        } else if lower.contains("p2") || lower.contains("medium") || lower.contains("sev2") {
            score += 150;
        } else if lower.contains("p3")
            || lower.contains("low")
            || lower.contains("minor")
            || lower.contains("nit")
        {
            score -= 200;
        } else if lower.contains("backlog") || lower.contains("icebox") {
            score -= 400;
        }
    }
    score += i64::try_from(issue.reactions.min(1_000)).unwrap_or(1_000) * 10;
    score += i64::try_from(issue.comments.min(1_000)).unwrap_or(1_000) * 3;
    score
}

/// Filters `issues` by required `labels` (any match) and `exclude_labels`, then sorts them.
pub fn filter_and_sort_issues(
    issues: &mut Vec<Issue>,
    labels: &[String],
    exclude_labels: &[String],
    sort: IssueSort,
) {
    issues.retain(|issue| {
        let has_required = labels.is_empty()
            || labels.iter().any(|wanted| {
                issue
                    .labels
                    .iter()
                    .any(|has| has.eq_ignore_ascii_case(wanted))
            });
        let has_excluded = exclude_labels.iter().any(|blocked| {
            issue
                .labels
                .iter()
                .any(|has| has.eq_ignore_ascii_case(blocked))
        });
        has_required && !has_excluded
    });
    match sort {
        IssueSort::Importance => issues.sort_by(|a, b| {
            importance_score(b)
                .cmp(&importance_score(a))
                .then_with(|| b.updated_at.cmp(&a.updated_at))
                .then_with(|| a.number.cmp(&b.number))
        }),
        IssueSort::Newest => issues.sort_by(|a, b| {
            b.created_at
                .cmp(&a.created_at)
                .then_with(|| b.number.cmp(&a.number))
        }),
        IssueSort::Oldest => issues.sort_by(|a, b| {
            a.created_at
                .cmp(&b.created_at)
                .then_with(|| a.number.cmp(&b.number))
        }),
        IssueSort::MostCommented => issues.sort_by(|a, b| {
            b.comments
                .cmp(&a.comments)
                .then_with(|| b.reactions.cmp(&a.reactions))
                .then_with(|| a.number.cmp(&b.number))
        }),
    }
}

/// Deterministic git-safe branch name for an automated issue worktree.
pub fn issue_branch_name(issue: &Issue) -> String {
    let mut slug = String::new();
    let mut prev_dash = false;
    for ch in issue.title.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if !prev_dash && !slug.is_empty() {
            slug.push('-');
            prev_dash = true;
        }
        if slug.len() >= 36 {
            break;
        }
    }
    let slug = slug.trim_matches('-');
    if slug.is_empty() {
        format!("agent/gh-{}", issue.number)
    } else {
        format!("agent/gh-{}-{slug}", issue.number)
    }
}

/// Recognizes an issue number in a branch name such as `agent/gh-42-fix-crash`.
pub fn issue_number_from_branch(branch: &str) -> Option<u64> {
    let tail = branch
        .strip_prefix("agent/gh-")
        .or_else(|| branch.strip_prefix("agent/issue-"))
        .or_else(|| branch.strip_prefix("issue-"))
        .or_else(|| branch.strip_prefix("fix/issue-"))?;
    let digits: String = tail.chars().take_while(char::is_ascii_digit).collect();
    digits.parse().ok()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
