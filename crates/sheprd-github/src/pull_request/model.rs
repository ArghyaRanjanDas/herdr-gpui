//! What a pull request looks like to this client, and the repository/branch
//! pair a lookup is keyed by. Remote text is untrusted: it is cleaned and
//! length-bounded before it can reach a label.

#[cfg(any(test, feature = "test-support"))]
use super::parse::parse;
use serde::{Deserialize, Serialize};
use std::path::Path;

/// Where a workspace's checkout lives, which decides how its GitHub
/// repository is identified.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Origin {
    /// This machine: local Git verifies the checkout before trusting it.
    #[default]
    Local,
    /// A saved SSH device, named by its SSH target. Its Git runs there.
    Ssh(String),
}

/// The repository and branch a lookup reads. `repo_key` is the daemon's Git
/// common directory; it is `None` only for a local workspace the daemon has
/// attached no worktree metadata to, where `checkout` is then the workspace
/// directory and the worker asks Git which repository it belongs to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Input {
    pub checkout: Option<String>,
    pub repo_key: Option<String>,
    pub branch: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PullRequest {
    pub number: u64,
    pub url: String,
    pub title: String,
    pub state: State,
    pub is_draft: bool,
    pub head_ref_name: String,
    pub base_ref_name: String,
    pub additions: u64,
    pub deletions: u64,
    pub changed_files: u64,
    pub updated_at: String,
    pub merge_state_status: MergeState,
    #[serde(default)]
    pub review_decision: ReviewDecision,
    /// Waiting in the repository's merge queue, which GitHub merges on its
    /// own once the queue's checks pass.
    #[serde(default)]
    pub is_in_merge_queue: bool,
    #[serde(skip)]
    pub checks_summary: String,
    #[serde(default)]
    pub(super) status_check_rollup: Option<Vec<Check>>,
    pub(super) head_repository_owner: Owner,
    /// GitHub's opaque node ID, the subject of comment and merge mutations.
    /// Empty when absent or malformed, which leaves those actions unavailable.
    #[serde(default)]
    pub id: String,
    /// The head commit the shown checks belong to. A merge names it, so
    /// GitHub refuses one if the branch moved after the user looked.
    #[serde(default)]
    pub head_ref_oid: String,
    /// The merge methods the repository allows, in GitHub's own order.
    #[serde(skip)]
    pub merge_methods: Vec<MergeMethod>,
    /// The GitHub stack this pull request is a layer of; see [`Self::stack`].
    #[serde(default)]
    pub(super) stack: Option<super::Stack>,
    #[serde(default)]
    pub(super) stack_entry: Option<super::stack::Entry>,
    /// Its entry in the base branch's merge queue, while it has one.
    #[serde(default, rename = "mergeQueueEntry")]
    pub queue: Option<super::QueueEntry>,
    /// Whether its base branch merges through a merge queue.
    #[serde(default, rename = "isMergeQueueEnabled")]
    pub merge_queue: bool,
}

/// How a pull request is merged: GitHub's `PullRequestMergeMethod`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MergeMethod {
    Merge,
    Squash,
    Rebase,
}

impl MergeMethod {
    pub const ALL: [Self; 3] = [Self::Merge, Self::Squash, Self::Rebase];

    /// The enum value the `mergePullRequest` mutation takes.
    pub fn graphql(self) -> &'static str {
        match self {
            Self::Merge => "MERGE",
            Self::Squash => "SQUASH",
            Self::Rebase => "REBASE",
        }
    }

    /// The repository setting that allows this method.
    pub(super) fn setting(self) -> &'static str {
        match self {
            Self::Merge => "mergeCommitAllowed",
            Self::Squash => "squashMergeAllowed",
            Self::Rebase => "rebaseMergeAllowed",
        }
    }

    /// The confirming button's label, as GitHub words it.
    pub fn action(self) -> &'static str {
        match self {
            Self::Merge => "Create a merge commit",
            Self::Squash => "Squash and merge",
            Self::Rebase => "Rebase and merge",
        }
    }
}

/// GitHub's `PullRequestState`. A value this client does not know is not a
/// lifecycle it can present, so `parse` rejects it as an identity failure
/// rather than showing the PR as open.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(from = "String", into = "String")]
pub enum State {
    Open,
    Closed,
    Merged,
    #[default]
    Unknown,
}

impl From<String> for State {
    fn from(value: String) -> Self {
        match value.as_str() {
            "OPEN" => Self::Open,
            "CLOSED" => Self::Closed,
            "MERGED" => Self::Merged,
            _ => Self::Unknown,
        }
    }
}

impl From<State> for String {
    fn from(state: State) -> Self {
        match state {
            State::Open => "OPEN",
            State::Closed => "CLOSED",
            State::Merged => "MERGED",
            State::Unknown => "UNKNOWN",
        }
        .to_owned()
    }
}

/// Compact persisted pull request summary, kept with a retained closed folder
/// so its badge and GitHub link survive tab closure, branch deletion, and
/// restart.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedPullRequest {
    pub number: u64,
    pub url: String,
    pub title: String,
    pub state: State,
    #[serde(default)]
    pub is_draft: bool,
    #[serde(default)]
    pub head_ref_name: String,
    #[serde(default)]
    pub base_ref_name: String,
    #[serde(default)]
    pub additions: u64,
    #[serde(default)]
    pub deletions: u64,
    #[serde(default)]
    pub changed_files: u64,
}

impl SavedPullRequest {
    pub fn from_pr(pr: &PullRequest) -> Self {
        Self {
            number: pr.number,
            url: pr.url.clone(),
            title: pr.title.clone(),
            state: pr.state,
            is_draft: pr.is_draft,
            head_ref_name: pr.head_ref_name.clone(),
            base_ref_name: pr.base_ref_name.clone(),
            additions: pr.additions,
            deletions: pr.deletions,
            changed_files: pr.changed_files,
        }
    }

    /// Rejects malformed or oversized persisted entries read from disk.
    pub fn valid(&self) -> bool {
        self.number > 0
            && self.state != State::Unknown
            && self.url.starts_with("https://")
            && self.url.len() <= 2048
            && !self
                .url
                .chars()
                .any(|ch| ch.is_control() || ch.is_whitespace())
            && self.title.chars().count() <= 512
            && !self.title.chars().any(char::is_control)
            && self.head_ref_name.len() <= 1024
            && !self.head_ref_name.chars().any(char::is_control)
            && self.base_ref_name.len() <= 1024
            && !self.base_ref_name.chars().any(char::is_control)
    }

    pub fn to_pull_request(&self) -> PullRequest {
        PullRequest {
            number: self.number,
            url: self.url.clone(),
            title: self.title.clone(),
            state: self.state,
            is_draft: self.is_draft,
            head_ref_name: self.head_ref_name.clone(),
            base_ref_name: self.base_ref_name.clone(),
            additions: self.additions,
            deletions: self.deletions,
            changed_files: self.changed_files,
            updated_at: String::new(),
            merge_state_status: MergeState::Unknown,
            review_decision: ReviewDecision::None,
            is_in_merge_queue: false,
            checks_summary: "No checks reported".into(),
            status_check_rollup: None,
            head_repository_owner: Owner {
                login: String::new(),
            },
            id: String::new(),
            head_ref_oid: String::new(),
            merge_methods: Vec::new(),
            stack: None,
            stack_entry: None,
            queue: None,
            merge_queue: false,
        }
    }
}

/// GitHub's `MergeStateStatus`. Unlike the lifecycle this one is advisory, so
/// a value added upstream degrades to "unavailable" instead of failing the
/// lookup. Parsing here is also why the raw field needs no `clean`: an
/// unrecognized string never reaches a label.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(from = "String", into = "String")]
pub enum MergeState {
    Clean,
    Dirty,
    Behind,
    Blocked,
    Unstable,
    Draft,
    HasHooks,
    #[default]
    Unknown,
}

impl MergeState {
    pub fn label(self) -> &'static str {
        match self {
            Self::Clean => "No merge conflicts",
            Self::Dirty => "Merge conflicts",
            Self::Behind => "Branch behind base",
            Self::Blocked => "Merge blocked",
            Self::Unstable => "Checks need attention",
            Self::Draft => "Not ready for review",
            Self::HasHooks => "Merge hooks required",
            Self::Unknown => "Merge status unavailable",
        }
    }
}

impl From<String> for MergeState {
    fn from(value: String) -> Self {
        match value.as_str() {
            "CLEAN" => Self::Clean,
            "DIRTY" => Self::Dirty,
            "BEHIND" => Self::Behind,
            "BLOCKED" => Self::Blocked,
            "UNSTABLE" => Self::Unstable,
            "DRAFT" => Self::Draft,
            "HAS_HOOKS" => Self::HasHooks,
            _ => Self::Unknown,
        }
    }
}

impl From<MergeState> for String {
    fn from(state: MergeState) -> Self {
        match state {
            MergeState::Clean => "CLEAN",
            MergeState::Dirty => "DIRTY",
            MergeState::Behind => "BEHIND",
            MergeState::Blocked => "BLOCKED",
            MergeState::Unstable => "UNSTABLE",
            MergeState::Draft => "DRAFT",
            MergeState::HasHooks => "HAS_HOOKS",
            MergeState::Unknown => "UNKNOWN",
        }
        .to_owned()
    }
}

/// GitHub's `PullRequestReviewDecision`, which is null on a PR that needs no
/// review. Deserializing from `Option<String>` absorbs that null, so the
/// GraphQL path does not have to rewrite it first.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(from = "Option<String>")]
pub enum ReviewDecision {
    Approved,
    ChangesRequested,
    ReviewRequired,
    #[default]
    None,
}

impl ReviewDecision {
    pub fn label(self) -> &'static str {
        match self {
            Self::Approved => "Approved",
            Self::ChangesRequested => "Changes requested",
            Self::ReviewRequired => "Review required",
            Self::None => "No review decision",
        }
    }
}

impl From<Option<String>> for ReviewDecision {
    fn from(value: Option<String>) -> Self {
        match value.as_deref() {
            Some("APPROVED") => Self::Approved,
            Some("CHANGES_REQUESTED") => Self::ChangesRequested,
            Some("REVIEW_REQUIRED") => Self::ReviewRequired,
            _ => Self::None,
        }
    }
}

#[derive(Clone, Debug, Deserialize)]
pub(super) struct Owner {
    pub(super) login: String,
}

/// One status check. A `StatusContext` reports through `state`; a `CheckRun`
/// reports through `conclusion`, and only once its `status` says it finished.
#[derive(Clone, Debug, Deserialize)]
pub(super) struct Check {
    #[serde(rename = "__typename")]
    kind: CheckKind,
    /// A check run's `name` or a status context's `context`; cleaned on parse.
    #[serde(default, alias = "context")]
    pub(super) name: String,
    #[serde(default)]
    state: Outcome,
    #[serde(default)]
    status: CheckStatus,
    #[serde(default)]
    conclusion: Outcome,
    /// A check run's id. For a GitHub Actions check it is also its job's id,
    /// which is how the job's log is read.
    #[serde(default, rename = "databaseId")]
    database_id: Option<u64>,
    /// Where a person reads it: a check run's `detailsUrl` or a status
    /// context's `targetUrl`. Dropped on parse unless it is `https`.
    #[serde(default, rename = "detailsUrl", alias = "targetUrl")]
    pub(super) url: Option<String>,
}

impl Check {
    /// The GitHub Actions job this check ran as, if it did: other apps'
    /// check runs have ids too, but no log GitHub serves. `web` is the
    /// address of the server the pull request is on.
    fn job(&self, web: &str) -> Option<u64> {
        self.database_id
            .filter(|_| self.kind == CheckKind::CheckRun)
            .filter(|_| self.url.as_deref().is_some_and(|url| actions_url(url, web)))
    }

    pub(super) fn outcome(&self) -> Outcome {
        match self.kind {
            CheckKind::StatusContext => self.state,
            CheckKind::CheckRun if self.status == CheckStatus::Completed => self.conclusion,
            CheckKind::CheckRun => Outcome::Pending,
        }
    }
}

/// Whether `url` is a run on GitHub Actions on the server at `web`, as its
/// check runs link to.
fn actions_url(url: &str, web: &str) -> bool {
    url.strip_prefix(web)
        .and_then(|path| path.strip_prefix('/'))
        .is_some_and(|path| path.contains("/actions/runs/"))
}

/// One check as the checks list shows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CheckDetail<'a> {
    pub name: &'a str,
    pub outcome: Outcome,
    /// The GitHub Actions job whose log can be read, if it has one.
    pub job: Option<u64>,
    pub url: Option<&'a str>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(from = "String")]
enum CheckKind {
    StatusContext,
    /// Every other GraphQL check type reports like a check run.
    #[default]
    CheckRun,
}

impl From<String> for CheckKind {
    fn from(value: String) -> Self {
        match value.as_str() {
            "StatusContext" => Self::StatusContext,
            _ => Self::CheckRun,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(from = "Option<String>")]
enum CheckStatus {
    Completed,
    #[default]
    Running,
}

impl From<Option<String>> for CheckStatus {
    fn from(value: Option<String>) -> Self {
        match value.as_deref() {
            Some("COMPLETED") => Self::Completed,
            _ => Self::Running,
        }
    }
}

/// What one check contributes to the summary. Declaration order is the order
/// the summary reads in, and indexes the tally in `checks`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(from = "Option<String>")]
pub enum Outcome {
    Passed,
    Failed,
    #[default]
    Pending,
    Skipped,
}

impl Outcome {
    pub(super) const ALL: [Self; 4] = [Self::Passed, Self::Failed, Self::Pending, Self::Skipped];
}

impl std::fmt::Display for Outcome {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Passed => "passed",
            Self::Failed => "failed",
            Self::Pending => "pending",
            Self::Skipped => "skipped",
        })
    }
}

impl From<Option<String>> for Outcome {
    fn from(value: Option<String>) -> Self {
        match value.as_deref() {
            Some("SUCCESS") => Self::Passed,
            Some(
                "FAILURE" | "ERROR" | "CANCELLED" | "TIMED_OUT" | "ACTION_REQUIRED"
                | "STARTUP_FAILURE" | "STALE",
            ) => Self::Failed,
            Some("NEUTRAL" | "SKIPPED") => Self::Skipped,
            _ => Self::Pending,
        }
    }
}

/// What a pull request's badge says about it, before a theme colors it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tone {
    // keep-sorted start
    /// Closed, or something needs fixing: conflicts, failed checks, or
    /// requested changes.
    Attention,
    /// Blocked or behind its base.
    Held,
    /// Merged.
    Merged,
    /// In the merge queue, so GitHub will merge it without anyone acting.
    Queued,
    /// Ready to merge.
    Ready,
    /// Checks are running, a review is required, or GitHub has not decided.
    Waiting,
    // keep-sorted end
    /// Draft, unknown, or a future tone a client does not yet know.
    #[serde(other)]
    Muted,
}

/// Where an open, non-draft pull request stands: what decides its [`Tone`],
/// whichever read it came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Standing {
    pub merge: MergeState,
    pub review: ReviewDecision,
    /// A check failed.
    pub failed: bool,
    /// A check is still running.
    pub running: bool,
}

impl Standing {
    /// Ready only when no known blocker remains.
    pub fn tone(self) -> Tone {
        // GitHub also reports UNSTABLE while checks are still running, so it
        // only means attention once nothing is pending; failed checks are
        // caught directly.
        if self.merge == MergeState::Dirty
            || (self.merge == MergeState::Unstable && !self.running)
            || self.review == ReviewDecision::ChangesRequested
            || self.failed
        {
            return Tone::Attention;
        }
        if self.running || self.review == ReviewDecision::ReviewRequired {
            return Tone::Waiting;
        }
        match self.merge {
            MergeState::Clean => Tone::Ready,
            MergeState::Blocked | MergeState::Behind => Tone::Held,
            _ => Tone::Waiting,
        }
    }
}

/// A badge's tone: the lifecycle first, then, for an open pull request
/// ready for review, `standing`. Shared by pull requests and stack layers.
pub(super) fn lifecycle_tone(state: State, draft: bool, standing: impl FnOnce() -> Tone) -> Tone {
    match state {
        State::Merged => Tone::Merged,
        State::Closed => Tone::Attention,
        State::Unknown => Tone::Muted,
        State::Open if draft => Tone::Muted,
        State::Open => standing(),
    }
}

impl PullRequest {
    /// Lifecycle takes precedence over the [`Standing`]. Shared by sidebar
    /// and titlebar badges and the workspace menu.
    pub fn tone(&self) -> Tone {
        lifecycle_tone(self.state, self.is_draft, || {
            if self.is_in_merge_queue {
                Tone::Queued
            } else {
                self.standing_tone()
            }
        })
    }

    fn standing_tone(&self) -> Tone {
        let has_check = |outcome| {
            self.status_check_rollup
                .iter()
                .flatten()
                .any(|check| check.outcome() == outcome)
        };
        Standing {
            merge: self.merge_state_status,
            review: self.review_decision,
            failed: has_check(Outcome::Failed),
            running: has_check(Outcome::Pending),
        }
        .tone()
    }

    /// The stack this pull request is a layer of, with its own position,
    /// when GitHub reported both and they agree.
    pub fn stack(&self) -> Option<(&super::Stack, u64)> {
        let stack = self.stack.as_ref()?;
        let position = self.stack_entry?.position;
        (1..=stack.size)
            .contains(&position)
            .then_some((stack, position))
    }

    pub fn lifecycle(&self) -> &'static str {
        match self.state {
            State::Merged => "Merged",
            State::Closed => "Closed",
            _ if self.is_draft => "Draft",
            _ => "Open",
        }
    }

    /// Each reported check by name, in GitHub's order, for the checks list.
    pub fn check_list(&self) -> impl Iterator<Item = (&str, Outcome)> {
        self.status_check_rollup
            .iter()
            .flatten()
            .map(|check| (check.name.as_str(), check.outcome()))
    }

    /// The address of the server the pull request is on, from its verified
    /// URL, such as `https://github.com`.
    fn web(&self) -> &str {
        self.url
            .strip_prefix("https://")
            .and_then(|rest| rest.find('/'))
            .map_or("", |end| &self.url[.."https://".len() + end])
    }

    /// [`Self::check_list`] with what a person can follow each check to.
    pub fn check_details(&self) -> impl Iterator<Item = CheckDetail<'_>> {
        let web = self.web();
        self.status_check_rollup
            .iter()
            .flatten()
            .map(|check| CheckDetail {
                name: &check.name,
                outcome: check.outcome(),
                job: check.job(web),
                url: check.url.as_deref(),
            })
    }

    pub fn checks(&self) -> String {
        let mut counts = [0usize; Outcome::ALL.len()];
        for check in self.status_check_rollup.iter().flatten() {
            counts[check.outcome() as usize] += 1;
        }
        if counts.iter().all(|count| *count == 0) {
            return "No checks reported".into();
        }
        Outcome::ALL
            .into_iter()
            .map(|outcome| (counts[outcome as usize], outcome))
            .filter(|(count, _)| *count > 0)
            .map(|(count, label)| format!("{count} {label}"))
            .collect::<Vec<_>>()
            .join(" / ")
    }

    /// The outcome the checks add up to: any failure, else anything still
    /// running, else passed. `None` when nothing but skipped checks reported.
    pub fn checks_outcome(&self) -> Option<Outcome> {
        let outcomes = || self.check_list().map(|(_, outcome)| outcome);
        [Outcome::Failed, Outcome::Pending, Outcome::Passed]
            .into_iter()
            .find(|wanted| outcomes().any(|outcome| outcome == *wanted))
    }

    pub fn merge_status(&self) -> &'static str {
        self.merge_state_status.label()
    }

    pub fn review(&self) -> &'static str {
        self.review_decision.label()
    }
}

/// Daemon worktree metadata as a lookup key. The checkout is resolved later,
/// from Git's own registry, so a workspace never points work at another tree.
pub fn repository_input(
    worktree: Option<&sheprd_client::protocol::ClientShellWorktree>,
    branch: Option<&str>,
) -> crate::Result<Input> {
    repository_input_on(
        worktree.map(|tree| tree.key.as_str()),
        branch,
        &Origin::Local,
    )
}

/// A local checkout's lookup key from its repository's common Git directory,
/// as the app reads it for a folder herdr-core reports no metadata for.
pub fn key_input(key: &str, branch: Option<&str>) -> crate::Result<Input> {
    repository_input_on(Some(key), branch, &Origin::Local)
}

/// A checkout's lookup key from its repository's common Git directory on
/// `origin`, validated with the same rules as `workspace_input`.
pub fn key_input_on(key: &str, branch: Option<&str>, origin: &Origin) -> crate::Result<Input> {
    repository_input_on(Some(key), branch, origin)
}

fn repository_input_on(
    key: Option<&str>,
    branch: Option<&str>,
    origin: &Origin,
) -> crate::Result<Input> {
    let key = key.ok_or(super::Error::Metadata)?;
    let branch = valid_branch(branch)?;
    let absolute = match origin {
        Origin::Local => Path::new(key).is_absolute(),
        // SSH Git commands run in a POSIX shell, including on Windows clients.
        Origin::Ssh(_) => key.starts_with('/') && !key.chars().any(char::is_control),
    };
    if !absolute {
        return Err(super::Error::AbsolutePath.into());
    }
    Ok(Input {
        checkout: None,
        repo_key: Some(key.into()),
        branch: branch.into(),
    })
}

/// A workspace's lookup key. Daemon worktree metadata wins; the daemon only
/// attaches it once a worktree was made through Herdr, so a local workspace
/// that merely sits in a repository falls back to its directory. Its
/// repository is resolved by Git on the worker, and the checkout is still
/// verified against the branch before anything is read. Remote devices keep
/// requiring metadata: their directories are not this machine's. Metadata of
/// a main checkout whose shell has left that repository names a repository
/// the workspace is no longer in, so it is not used.
pub fn workspace_input(
    workspace: &sheprd_client::protocol::ClientShellWorkspace,
    origin: &Origin,
) -> crate::Result<Input> {
    let worktree = workspace.worktree.as_ref().filter(|tree| {
        tree.is_linked_worktree
            || !crate::checkout::left_checkout(&tree.key, &workspace.new_workspace_cwd)
    });
    let branch = workspace.branch.as_deref();
    if worktree.is_some() || *origin != Origin::Local || workspace.new_workspace_cwd.is_empty() {
        return repository_input_on(worktree.map(|tree| tree.key.as_str()), branch, origin);
    }
    let branch = valid_branch(branch)?;
    if !Path::new(&workspace.new_workspace_cwd).is_absolute() {
        return Err(super::Error::AbsolutePath.into());
    }
    Ok(Input {
        checkout: Some(workspace.new_workspace_cwd.clone()),
        repo_key: None,
        branch: branch.into(),
    })
}

fn valid_branch(branch: Option<&str>) -> crate::Result<&str> {
    branch
        .filter(|branch| {
            !branch.is_empty() && branch.len() <= 1024 && !branch.chars().any(char::is_control)
        })
        .ok_or(super::Error::Branch.into())
}

pub fn clean(text: &str) -> String {
    text.chars()
        .take(512)
        .map(|c| {
            if c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}') {
                ' '
            } else {
                c
            }
        })
        .collect()
}

#[cfg(any(test, feature = "test-support"))]
pub fn fixture() -> crate::Result<PullRequest> {
    parse(&serde_json::json!([{
        "number": 8, "url": "https://github.com/example/project/pull/8",
        "title": "Improve workspace context menus with a deliberately long PR title for narrow native layouts",
        "state": "OPEN", "isDraft": false, "headRefName": "feature", "baseRefName": "main",
        "additions": 1730, "deletions": 31, "changedFiles": 16,
        "updatedAt": "2026-09-20T12:00:00Z", "mergeStateStatus": "BLOCKED", "reviewDecision": "REVIEW_REQUIRED",
        "headRepositoryOwner": {"login": "example"},
        "id": "PR_kwDOfixture8", "headRefOid": "0123456789abcdef0123456789abcdef01234567",
        "statusCheckRollup": [
            {"__typename": "CheckRun", "name": "test", "status": "COMPLETED", "conclusion": "SUCCESS"},
            {"__typename": "StatusContext", "context": "ci/lint", "state": "FAILURE"},
            {"__typename": "CheckRun", "name": "build", "status": "IN_PROGRESS", "conclusion": null}
        ]
    }]).to_string(), "example", "project", "feature")?
    .map(|mut pr| {
        pr.merge_methods = MergeMethod::ALL.to_vec();
        pr
    })
    .ok_or(super::Error::Repository.into())
}

/// The pull request number a `pr/<number>` fork branch name carries, if it is one.
pub fn fork_branch_number(branch: &str) -> Option<u64> {
    let digits = branch.strip_prefix("pr/")?;
    if digits.starts_with('0') || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok()
}
