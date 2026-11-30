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
    time::Duration,
};

/// Maximum age of persisted checkout metadata loaded at startup or retained on write.
const CHECKOUT_TTL: Duration = Duration::from_secs(30 * 24 * 60 * 60);
/// Entries older than this still seed frame 1, but refresh their `saved_at` on the next probe.
const CHECKOUT_REFRESH_AGE: Duration = Duration::from_secs(7 * 24 * 60 * 60);
/// Hard cap on persisted checkout entries so startup work stays bounded.
const MAX_CACHED_CHECKOUTS: usize = 1_000;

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

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct PersistedCheckout {
    pub(super) checkout: CachedCheckout,
    pub(super) saved_at: chrono::DateTime<chrono::Utc>,
}

impl PersistedCheckout {
    pub(super) fn is_fresh_at(&self, now: chrono::DateTime<chrono::Utc>) -> bool {
        let max_age =
            chrono::Duration::from_std(CHECKOUT_REFRESH_AGE).unwrap_or(chrono::Duration::MAX);
        self.saved_at >= now - max_age
    }
}

pub(super) struct SeededCheckouts {
    pub(super) known: HashMap<String, Option<Identity>>,
    pub(super) upstream: HashMap<String, (usize, usize)>,
    pub(super) persisted: HashMap<String, PersistedCheckout>,
}

/// Kept-workspace checkout metadata loaded from `cache.sqlite3` before GPUI starts.
#[derive(Clone, Default)]
pub(crate) struct CachedCheckouts {
    path: Option<PathBuf>,
    entries: HashMap<String, PersistedCheckout>,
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
                    .get_recent::<CachedCheckout>(
                        Kind::Checkout,
                        CHECKOUT_TTL,
                        MAX_CACHED_CHECKOUTS,
                    )
                    .inspect_err(|error| tracing::debug!(%error, "Cannot load cached checkouts"))
                    .ok()
            })
            .map(|rows| {
                rows.into_iter()
                    .map(|(key, entry)| {
                        (
                            key,
                            PersistedCheckout {
                                checkout: entry.value,
                                saved_at: entry.saved_at,
                            },
                        )
                    })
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
        let mut persisted = HashMap::new();
        for (key, entry) in &self.entries {
            if let Some(cwd) = key.strip_prefix(&prefix) {
                let (identity, counts) = entry.checkout.clone().into_parts();
                known.insert(cwd.to_owned(), identity);
                if let Some(counts) = counts {
                    upstream.insert(cwd.to_owned(), counts);
                }
                persisted.insert(cwd.to_owned(), entry.clone());
            }
        }
        SeededCheckouts {
            known,
            upstream,
            persisted,
        }
    }
}

pub(super) fn key(target: &ConnectTarget, cwd: &str) -> String {
    format!("{target:?}\n{cwd}")
}

/// Persists updated checkout entries, prunes closed checkouts, and enforces
/// retention bounds in `cache.sqlite3` in one transaction. Returns the save
/// timestamp when the write succeeded so callers can track age and retry failures.
pub(super) fn sync_batch(
    path: &Path,
    target: &ConnectTarget,
    updates: &[(String, CachedCheckout)],
    remove: &[String],
) -> Option<chrono::DateTime<chrono::Utc>> {
    let saved_at = chrono::Utc::now();
    if updates.is_empty() && remove.is_empty() {
        return Some(saved_at);
    }
    let Ok(mut cache) = Cache::open_at(path)
        .inspect_err(|error| tracing::debug!(%error, "Cannot open checkout cache for writing"))
    else {
        return None;
    };
    let keyed_updates: Vec<(String, &CachedCheckout)> = updates
        .iter()
        .map(|(cwd, value)| (key(target, cwd), value))
        .collect();
    let update_refs: Vec<(&str, &CachedCheckout)> = keyed_updates
        .iter()
        .map(|(key, value)| (key.as_str(), *value))
        .collect();
    let keyed_remove: Vec<String> = remove.iter().map(|cwd| key(target, cwd)).collect();
    let remove_refs: Vec<&str> = keyed_remove.iter().map(String::as_str).collect();
    if let Err(error) = cache.sync_kind(
        Kind::Checkout,
        &update_refs,
        &remove_refs,
        CHECKOUT_TTL,
        MAX_CACHED_CHECKOUTS,
    ) {
        tracing::debug!(%error, "Cannot persist cached checkouts");
        return None;
    }
    Some(saved_at)
}
