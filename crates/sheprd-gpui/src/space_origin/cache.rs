//! Bounded cache of worktree task context files (`<git-dir>/herdr/context.json`)
//! written when a checkout was created from a pull request or issue in the New
//! Worktree dialog. Probing runs off the UI thread; rendering only reads.

use crate::repo_items::SavedContext;
use std::collections::{HashMap, HashSet};

/// Upper bound on cached `(endpoint, checkout)` entries so long sessions stay
/// bounded.
const MAX_ENTRIES: usize = 256;

#[derive(Default)]
pub(crate) struct WorktreeOriginCache {
    entries: HashMap<(String, String), Option<SavedContext>>,
    in_flight: HashSet<(String, String)>,
}

impl WorktreeOriginCache {
    pub(crate) fn get(&self, endpoint: &str, checkout: &str) -> Option<&SavedContext> {
        if checkout.is_empty() {
            return None;
        }
        self.entries
            .get(&(endpoint.to_owned(), checkout.to_owned()))?
            .as_ref()
    }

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
        if self.entries.len() >= MAX_ENTRIES && !self.entries.contains_key(&key) {
            self.entries.clear();
        }
        self.entries.insert(key, value);
    }

    /// Returns `(endpoint, checkout)` pairs from `candidates` that are neither
    /// cached nor already in flight, marking them in flight.
    pub(crate) fn take_unprobed(
        &mut self,
        candidates: impl IntoIterator<Item = (String, String)>,
    ) -> Vec<(String, String)> {
        let mut pending = Vec::new();
        for (endpoint, checkout) in candidates {
            if checkout.is_empty() || self.entries.len() + self.in_flight.len() >= MAX_ENTRIES {
                continue;
            }
            let key = (endpoint, checkout);
            if self.entries.contains_key(&key) || !self.in_flight.insert(key.clone()) {
                continue;
            }
            pending.push(key);
        }
        pending
    }
}
