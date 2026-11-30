//! Persistent SQLite cache for kept-workspace Git identities and upstream counts,
//! read once at startup before the UI loop so restarts show every worktree's
//! branch and repository group on frame 1 without waiting for Git.

use crate::cache::{Cache, Kind};
use serde::{Deserialize, Serialize};
use sheprd_client::ConnectTarget;
use sheprd_vcs::git::Identity;
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct CachedIdentity {
    branch: Option<String>,
    key: String,
    label: String,
    linked: bool,
    root: String,
}

impl From<&Identity> for CachedIdentity {
    fn from(identity: &Identity) -> Self {
        Self {
            branch: identity.branch.clone(),
            key: identity.key.clone(),
            label: identity.label.clone(),
            linked: identity.linked,
            root: identity.root.clone(),
        }
    }
}

impl From<CachedIdentity> for Identity {
    fn from(cached: CachedIdentity) -> Self {
        Self {
            branch: cached.branch,
            key: cached.key,
            label: cached.label,
            linked: cached.linked,
            root: cached.root,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct CachedCheckout {
    identity: Option<CachedIdentity>,
    upstream: Option<(usize, usize)>,
}

impl CachedCheckout {
    pub(super) fn from_parts(
        identity: Option<&Identity>,
        upstream: Option<(usize, usize)>,
    ) -> Self {
        Self {
            identity: identity.map(CachedIdentity::from),
            upstream,
        }
    }

    pub(super) fn into_parts(self) -> (Option<Identity>, Option<(usize, usize)>) {
        (self.identity.map(Identity::from), self.upstream)
    }
}

pub(super) struct SeededCheckouts {
    pub(super) known: HashMap<String, Option<Identity>>,
    pub(super) upstream: HashMap<String, (usize, usize)>,
}

/// Kept-workspace checkout metadata loaded from `cache.sqlite3` before GPUI starts.
#[derive(Clone, Default)]
pub(crate) struct CachedCheckouts {
    path: Option<PathBuf>,
    entries: HashMap<String, CachedCheckout>,
}

impl gpui::Global for CachedCheckouts {}

impl CachedCheckouts {
    pub(crate) fn load() -> Self {
        let Ok(path) = crate::cache::path() else {
            return Self::default();
        };
        Self::load_from(path)
    }

    pub(crate) fn load_from(path: PathBuf) -> Self {
        let entries = Cache::open_read_only(&path)
            .inspect_err(|error| tracing::debug!(%error, "Cannot read checkout cache"))
            .ok()
            .flatten()
            .and_then(|cache| {
                cache
                    .get_all::<CachedCheckout>(Kind::Checkout)
                    .inspect_err(|error| tracing::debug!(%error, "Cannot load cached checkouts"))
                    .ok()
            })
            .map(|rows| {
                rows.into_iter()
                    .map(|(key, entry)| (key, entry.value))
                    .collect()
            })
            .unwrap_or_default();
        Self {
            path: Some(path),
            entries,
        }
    }

    pub(crate) fn install(self, cx: &mut gpui::App) {
        cx.set_global(self);
    }

    pub(super) fn path(&self) -> Option<PathBuf> {
        self.path.clone()
    }

    pub(super) fn entries_for(&self, target: &ConnectTarget) -> SeededCheckouts {
        let prefix = format!("{target:?}\n");
        let mut known = HashMap::new();
        let mut upstream = HashMap::new();
        for (key, value) in &self.entries {
            if let Some(cwd) = key.strip_prefix(&prefix) {
                let (identity, counts) = value.clone().into_parts();
                known.insert(cwd.to_owned(), identity);
                if let Some(counts) = counts {
                    upstream.insert(cwd.to_owned(), counts);
                }
            }
        }
        SeededCheckouts { known, upstream }
    }
}

pub(super) fn key(target: &ConnectTarget, cwd: &str) -> String {
    format!("{target:?}\n{cwd}")
}

/// Writes updated checkout entries to `cache.sqlite3` in one transaction.
pub(super) fn save_batch(
    path: &Path,
    target: &ConnectTarget,
    updates: &[(String, CachedCheckout)],
) {
    if updates.is_empty() {
        return;
    }
    let Ok(mut cache) = Cache::open_at(path)
        .inspect_err(|error| tracing::debug!(%error, "Cannot open checkout cache for writing"))
    else {
        return;
    };
    let keyed: Vec<(String, &CachedCheckout)> = updates
        .iter()
        .map(|(cwd, value)| (key(target, cwd), value))
        .collect();
    let refs: Vec<(&str, &CachedCheckout)> = keyed
        .iter()
        .map(|(key, value)| (key.as_str(), *value))
        .collect();
    if let Err(error) = cache.put_many(Kind::Checkout, &refs) {
        tracing::debug!(%error, "Cannot persist cached checkouts");
    }
}
