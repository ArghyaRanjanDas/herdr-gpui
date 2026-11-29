//! Bounded cache of worktree task context files (`<git-dir>/herdr/context.json`)
//! written when a checkout was created from a pull request or issue in the New
//! Worktree dialog. Probing runs off the UI thread; rendering only reads.

use crate::repo_items::SavedContext;
use std::collections::{HashMap, HashSet};

/// Upper bound on cached `(endpoint, checkout)` entries so long sessions stay
/// bounded without stalling discovery of newly opened workspaces.
pub(super) const MAX_ENTRIES: usize = 256;

#[derive(Clone, Debug)]
struct Entry {
    value: Option<SavedContext>,
    touched: u64,
}

#[derive(Default)]
pub(crate) struct WorktreeOriginCache {
    entries: HashMap<(String, String), Entry>,
    in_flight: HashSet<(String, String)>,
    clock: u64,
}

impl WorktreeOriginCache {
    pub(crate) fn get(&self, endpoint: &str, checkout: &str) -> Option<&SavedContext> {
        if checkout.is_empty() {
            return None;
        }
        self.entries
            .get(&(endpoint.to_owned(), checkout.to_owned()))?
            .value
            .as_ref()
    }

    /// Inserts or replaces an entry (used when seeding from a newly created
    /// worktree note). Evicts the oldest entry if the cache is at capacity.
    pub(crate) fn insert(
        &mut self,
        endpoint: String,
        checkout: String,
        value: Option<SavedContext>,
    ) {
        if checkout.is_empty() {
            return;
        }
        let key = (endpoint, checkout);
        self.in_flight.remove(&key);
        if !self.entries.contains_key(&key) {
            self.evict_one_if_full();
        }
        self.clock = self.clock.wrapping_add(1);
        let touched = self.clock;
        self.entries.insert(key, Entry { value, touched });
    }

    /// Records the result of a background probe without allowing a late `None`
    /// result to overwrite a `Some(...)` origin seeded while the probe ran.
    pub(crate) fn finish_probe(
        &mut self,
        endpoint: String,
        checkout: String,
        value: Option<SavedContext>,
    ) {
        if checkout.is_empty() {
            return;
        }
        let key = (endpoint, checkout);
        self.in_flight.remove(&key);
        if value.is_none()
            && self
                .entries
                .get(&key)
                .is_some_and(|entry| entry.value.is_some())
        {
            return;
        }
        if !self.entries.contains_key(&key) {
            self.evict_one_if_full();
        }
        self.clock = self.clock.wrapping_add(1);
        let touched = self.clock;
        self.entries.insert(key, Entry { value, touched });
    }

    /// Returns `(endpoint, checkout)` pairs from `checkouts` on `endpoint` that
    /// are neither cached nor already in flight, marking them in flight.
    /// Prunes stale entries for closed workspaces on `endpoint` and evicts old
    /// entries when needed so discovery never stalls at capacity.
    pub(crate) fn take_unprobed(
        &mut self,
        endpoint: &str,
        checkouts: &[String],
    ) -> Vec<(String, String)> {
        let active: HashSet<&str> = checkouts
            .iter()
            .map(String::as_str)
            .filter(|path| !path.is_empty())
            .collect();
        // Drop cached misses (and any stale entries if over half capacity) for
        // checkouts that are no longer open on this endpoint.
        let prune_hits = self.entries.len() + active.len() > MAX_ENTRIES;
        self.entries.retain(|(entry_endpoint, path), entry| {
            entry_endpoint != endpoint
                || active.contains(path.as_str())
                || (!prune_hits && entry.value.is_some())
        });
        let mut pending = Vec::new();
        for checkout in checkouts {
            if checkout.is_empty() {
                continue;
            }
            let key = (endpoint.to_owned(), checkout.clone());
            if let Some(entry) = self.entries.get_mut(&key) {
                self.clock = self.clock.wrapping_add(1);
                entry.touched = self.clock;
                continue;
            }
            if !self.in_flight.insert(key.clone()) {
                continue;
            }
            if self.entries.len() + self.in_flight.len() > MAX_ENTRIES {
                self.evict_one_outside(endpoint, &active);
            }
            if self.entries.len() + self.in_flight.len() > MAX_ENTRIES {
                // Every slot is currently occupied by active workspaces or
                // probes; cap this batch and try remaining ones next tick.
                self.in_flight.remove(&key);
                break;
            }
            pending.push(key);
        }
        pending
    }

    /// Evicts one entry, preferring `None` misses over `Some(...)` hits and
    /// older entries over newer ones.
    fn evict_one_if_full(&mut self) {
        if self.entries.len() < MAX_ENTRIES {
            return;
        }
        if let Some(victim) = self
            .entries
            .iter()
            .min_by_key(|(_, entry)| (entry.value.is_some(), entry.touched))
            .map(|(key, _)| key.clone())
        {
            self.entries.remove(&victim);
        }
    }

    /// Evicts one cached entry, always preferring recoverable `None` misses
    /// over `Some(...)` hits and entries on the polled `endpoint` over remote
    /// endpoints that cannot be re-probed from local disk.
    fn evict_one_outside(&mut self, endpoint: &str, active: &HashSet<&str>) {
        if let Some(victim) = self
            .entries
            .iter()
            .min_by_key(|((entry_endpoint, path), entry)| {
                let on_polled = entry_endpoint == endpoint;
                (
                    entry.value.is_some(),
                    !on_polled,
                    on_polled && active.contains(path.as_str()),
                    entry.touched,
                )
            })
            .map(|(key, _)| key.clone())
        {
            self.entries.remove(&victim);
        }
    }
}
