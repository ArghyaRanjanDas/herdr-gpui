//! Pure presentation model for the Memory activity section: discovered
//! repositories, navigation targets, live draft validation, filtering,
//! merged-branch handoff detection, and agent-index preview.

use sheprd_memory::{Entry, Index, Kind, New};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

/// Matches `sheprd memory index`'s default character budget.
pub(crate) const INDEX_BUDGET: usize = 3000;
/// Matches `sheprd_memory::store::LINE` for index preview formatting.
const INDEX_LINE: usize = 240;

/// One local repository discovered from the window's open workspaces.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct RepoMemory {
    /// Canonical Git common directory (shared across every worktree).
    pub(crate) common_dir: PathBuf,
    /// SQLite database path for this repository's memory.
    pub(crate) db_path: PathBuf,
    /// Human-readable repository folder name.
    pub(crate) label: String,
    /// Currently checked-out branch of the primary/focused worktree, if any.
    pub(crate) active_branch: Option<String>,
    /// True when this repository backs the window's currently focused workspace.
    pub(crate) focused: bool,
    /// Local branches currently under `refs/heads` (for merged-handoff pruning).
    pub(crate) local_branches: HashSet<String>,
    /// Entries loaded from `memory.sqlite3`, pinned first then most recently used.
    pub(crate) entries: Vec<Entry>,
    /// True counts in SQLite (may exceed `entries.len()` past `MAX_LIMIT`).
    pub(crate) total: usize,
    pub(crate) pinned: usize,
    /// Read error if the database could not be opened or read.
    pub(crate) error: Option<String>,
}

impl RepoMemory {
    /// Distinct branches that have at least one visible entry, sorted.
    pub(crate) fn entry_branches(&self, hidden: &HashSet<(PathBuf, i64)>) -> Vec<String> {
        let mut branches: Vec<String> = self
            .entries
            .iter()
            .filter(|entry| !hidden.contains(&(self.common_dir.clone(), entry.id)))
            .filter_map(|entry| entry.branch.clone())
            .collect();
        branches.sort();
        branches.dedup();
        branches
    }

    /// Visible entry count excluding any entries staged for deferred deletion.
    pub(crate) fn visible_count(&self, hidden: &HashSet<(PathBuf, i64)>) -> usize {
        self.entries
            .iter()
            .filter(|entry| !hidden.contains(&(self.common_dir.clone(), entry.id)))
            .count()
    }

    /// Visible repo-wide entries (not tied to a branch).
    pub(crate) fn repo_wide_count(&self, hidden: &HashSet<(PathBuf, i64)>) -> usize {
        self.entries
            .iter()
            .filter(|entry| {
                entry.branch.is_none() && !hidden.contains(&(self.common_dir.clone(), entry.id))
            })
            .count()
    }

    /// Visible entries for `branch`.
    pub(crate) fn branch_count(&self, branch: &str, hidden: &HashSet<(PathBuf, i64)>) -> usize {
        self.entries
            .iter()
            .filter(|entry| {
                entry.branch.as_deref() == Some(branch)
                    && !hidden.contains(&(self.common_dir.clone(), entry.id))
            })
            .count()
    }

    /// Visible branch-scoped `handoff` entries whose branch no longer exists
    /// under `refs/heads`. Only reported when `local_branches` was read.
    pub(crate) fn stale_handoffs(&self, hidden: &HashSet<(PathBuf, i64)>) -> Vec<Entry> {
        if self.local_branches.is_empty() {
            return Vec::new();
        }
        self.entries
            .iter()
            .filter(|entry| !hidden.contains(&(self.common_dir.clone(), entry.id)))
            .filter(|entry| entry.kind == Kind::Handoff)
            .filter(|entry| {
                entry
                    .branch
                    .as_deref()
                    .is_some_and(|branch| !self.local_branches.contains(branch))
            })
            .cloned()
            .collect()
    }

    /// Exact `sheprd memory index` preview over currently visible entries, so
    /// deferred deletes and edits reflect immediately before SQLite commits.
    pub(crate) fn preview_index(&self, hidden: &HashSet<(PathBuf, i64)>) -> Index {
        let mut scoped: Vec<&Entry> = self
            .entries
            .iter()
            .filter(|entry| !hidden.contains(&(self.common_dir.clone(), entry.id)))
            .filter(|entry| {
                entry.branch.is_none()
                    || (self.active_branch.is_some() && entry.branch == self.active_branch)
            })
            .collect();
        scoped.sort_by(|a, b| {
            b.pinned
                .cmp(&a.pinned)
                .then_with(|| b.branch.is_some().cmp(&a.branch.is_some()))
                .then_with(|| (b.kind == Kind::Handoff).cmp(&(a.kind == Kind::Handoff)))
                .then_with(|| b.used.cmp(&a.used))
                .then_with(|| b.id.cmp(&a.id))
        });
        let total = scoped.len();
        let mut index = Index {
            lines: Vec::new(),
            ids: Vec::new(),
            total,
        };
        let mut used = 0usize;
        for entry in scoped {
            let line = entry.line(INDEX_LINE);
            used += line.chars().count() + 1;
            if used > INDEX_BUDGET {
                break;
            }
            index.lines.push(line);
            index.ids.push(entry.id);
        }
        index
    }
}

/// What the left rail selects in the three-column browser.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Nav {
    AllPinned,
    BranchHandoffs,
    RepoAll(PathBuf),
    RepoWide(PathBuf),
    RepoBranch { repo: PathBuf, branch: String },
}

impl Nav {
    pub(crate) fn repo(&self) -> Option<&Path> {
        match self {
            Self::RepoAll(repo) | Self::RepoWide(repo) | Self::RepoBranch { repo, .. } => {
                Some(repo.as_path())
            }
            Self::AllPinned | Self::BranchHandoffs => None,
        }
    }
}

/// The two tabs of the right-hand pane.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum EditorTab {
    #[default]
    Entry,
    Index,
}

/// Whether an entry applies to the whole repository or a single branch.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum ScopeChoice {
    #[default]
    Repository,
    Branch,
}

/// Identifies one entry across repositories.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct EntryRef {
    pub(crate) repo: PathBuf,
    pub(crate) id: i64,
}

/// In-progress form state in the right-hand editor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Draft {
    pub(crate) repo: PathBuf,
    pub(crate) kind: Kind,
    pub(crate) scope: ScopeChoice,
    pub(crate) branch: String,
    pub(crate) name: String,
    pub(crate) text: String,
    pub(crate) details: String,
    pub(crate) pinned: bool,
}

/// Why a draft cannot be saved yet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum DraftError {
    BranchEmpty,
    Memory(String),
}

impl Draft {
    pub(crate) fn blank(repo: PathBuf, default_branch: Option<&str>) -> Self {
        Self {
            repo,
            kind: Kind::Gotcha,
            scope: ScopeChoice::Repository,
            branch: default_branch.unwrap_or_default().to_owned(),
            name: String::new(),
            text: String::new(),
            details: String::new(),
            pinned: false,
        }
    }

    pub(crate) fn from_entry(repo: PathBuf, entry: &Entry, default_branch: Option<&str>) -> Self {
        Self {
            repo,
            kind: entry.kind,
            scope: if entry.branch.is_some() {
                ScopeChoice::Branch
            } else {
                ScopeChoice::Repository
            },
            branch: entry
                .branch
                .clone()
                .or_else(|| default_branch.map(str::to_owned))
                .unwrap_or_default(),
            name: entry.name.clone().unwrap_or_default(),
            text: entry.text.clone(),
            details: entry.details.clone().unwrap_or_default(),
            pinned: entry.pinned,
        }
    }

    pub(crate) fn branch_value(&self) -> Option<&str> {
        match self.scope {
            ScopeChoice::Repository => None,
            ScopeChoice::Branch => {
                let trimmed = self.branch.trim();
                (!trimmed.is_empty()).then_some(trimmed)
            }
        }
    }

    pub(crate) fn name_value(&self) -> Option<&str> {
        let trimmed = self.name.trim();
        (!trimmed.is_empty()).then_some(trimmed)
    }

    pub(crate) fn details_value(&self) -> Option<&str> {
        let trimmed = self.details.trim();
        (!trimmed.is_empty()).then_some(trimmed)
    }

    pub(crate) fn as_new(&self) -> New<'_> {
        New {
            branch: self.branch_value(),
            name: self.name_value(),
            kind: self.kind,
            text: self.text.as_str(),
            details: self.details_value(),
            pinned: self.pinned,
        }
    }

    /// Validates using `sheprd_memory::validate` so the editor enforces the
    /// exact same length, slug, and safety checks as the database.
    pub(crate) fn validate(&self) -> Result<(), DraftError> {
        if self.scope == ScopeChoice::Branch && self.branch.trim().is_empty() {
            return Err(DraftError::BranchEmpty);
        }
        sheprd_memory::validate(&self.as_new())
            .map_err(|error| DraftError::Memory(error.to_string()))
    }

    pub(crate) fn differs_from(&self, entry: &Entry) -> bool {
        let expected_branch = self.branch_value();
        let expected_name = self.name_value();
        let expected_details = self.details_value();
        self.kind != entry.kind
            || self.pinned != entry.pinned
            || expected_branch != entry.branch.as_deref()
            || expected_name != entry.name.as_deref()
            || self.text.trim() != entry.text.trim()
            || expected_details != entry.details.as_deref()
    }
}

/// Entries hidden from the UI while a 5-second Undo window runs before
/// committing `DELETE FROM memories` to SQLite.
#[derive(Clone, Debug)]
pub(crate) struct PendingDelete {
    pub(crate) repo: PathBuf,
    pub(crate) db_path: PathBuf,
    pub(crate) entries: Vec<Entry>,
    pub(crate) from_prune: bool,
}

impl PendingDelete {
    pub(crate) fn hidden_set(&self) -> HashSet<(PathBuf, i64)> {
        self.entries
            .iter()
            .map(|entry| (self.repo.clone(), entry.id))
            .collect()
    }
}

/// One row shown in the middle column.
#[derive(Clone, Debug)]
pub(crate) struct ListedEntry<'a> {
    pub(crate) repo: &'a RepoMemory,
    pub(crate) entry: &'a Entry,
}

/// Entries matching `nav`, optional `kind`, and whitespace-separated `query`
/// words across name, text, details, branch, kind, repo label, and `#id`.
pub(crate) fn filter_entries<'a>(
    repos: &'a [RepoMemory],
    nav: &Nav,
    kind: Option<Kind>,
    query: &str,
    hidden: &HashSet<(PathBuf, i64)>,
) -> Vec<ListedEntry<'a>> {
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    let mut out = Vec::new();
    for repo in repos {
        if let Some(target_repo) = nav.repo()
            && repo.common_dir != target_repo
        {
            continue;
        }
        for entry in &repo.entries {
            if hidden.contains(&(repo.common_dir.clone(), entry.id)) {
                continue;
            }
            let nav_match = match nav {
                Nav::AllPinned => entry.pinned,
                Nav::BranchHandoffs => entry.kind == Kind::Handoff,
                Nav::RepoAll(_) => true,
                Nav::RepoWide(_) => entry.branch.is_none(),
                Nav::RepoBranch { branch, .. } => entry.branch.as_deref() == Some(branch.as_str()),
            };
            if !nav_match {
                continue;
            }
            if let Some(wanted_kind) = kind
                && entry.kind != wanted_kind
            {
                continue;
            }
            if !words.is_empty() && !matches_words(repo, entry, &words) {
                continue;
            }
            out.push(ListedEntry { repo, entry });
        }
    }
    out.sort_by(|a, b| {
        b.entry
            .pinned
            .cmp(&a.entry.pinned)
            .then_with(|| b.entry.used.cmp(&a.entry.used))
            .then_with(|| b.entry.id.cmp(&a.entry.id))
    });
    out
}

fn matches_words(repo: &RepoMemory, entry: &Entry, words: &[String]) -> bool {
    let id = format!("#{}", entry.id);
    let fields = [
        entry.name.as_deref().unwrap_or_default(),
        entry.text.as_str(),
        entry.details.as_deref().unwrap_or_default(),
        entry.branch.as_deref().unwrap_or_default(),
        entry.kind.as_str(),
        repo.label.as_str(),
        id.as_str(),
    ];
    words.iter().all(|word| {
        fields
            .iter()
            .any(|field| field.to_lowercase().contains(word.as_str()))
    })
}
