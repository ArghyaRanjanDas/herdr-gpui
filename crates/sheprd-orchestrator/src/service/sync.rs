//! Periodic and on-demand source synchronization for the orchestrator worker.

use super::{
    Access, Error, Provider, Result, SourceKey, SyncState, Worker, beads, gitlab, naming,
    recognize, retry_wait, schedule, sources, ssh_slots, statuses,
};
use chrono::Utc;
use sheprd_github::Tokens;
use sheprd_remote::teleport::Host;
use std::{sync::Arc, time::Instant};

impl Worker {
    pub(super) fn sync(&mut self, token: Option<&Tokens>) {
        if self.unreached {
            let found = Host::new(&self.request.target)
                .map_err(|_| Error::UnsupportedHost)
                .and_then(|host| self.find(&host));
            if let Err(error) = found
                && !matches!(error, Error::Cancelled)
            {
                self.snapshot.error = Some(Arc::new(error));
                self.publish();
            }
            // Still unreached: the sources' scripts would not reach it either.
            if self.unreached {
                return;
            }
        }
        self.recognize(gitlab::cli_hosts::read);
        let Some(info) = self.snapshot.repo.clone() else {
            return;
        };
        let (target, cancelled) = (&self.request.target, &self.cancelled);
        if !std::mem::take(&mut self.branches_fresh)
            && let Some(host) = &self.host
        {
            // The branches last read stay when they cannot be read now.
            match ssh_slots::run(target, cancelled, || {
                naming::local_branches(host, &info.main_root, cancelled)
            }) {
                Ok(branches) => self.snapshot.branches = Arc::new(branches),
                Err(error) => tracing::debug!(%error, "Cannot read the branches"),
            }
        }
        for (key, supported) in sources(&info, self.request.token.as_ref()) {
            if self.cancelled() {
                return;
            }
            let now = Instant::now();
            self.retry.retain(|(_, until)| *until > now);
            if !supported || self.retry.iter().any(|(waiting, _)| *waiting == key) {
                continue;
            }
            self.set_syncing(&key);
            self.publish();
            // Only this source's own GitHub reply may set its pause: a delay
            // left by a pull request lookup or another source must not apply.
            self.cooldown = None;
            let state = match self.sync_source(&key, token) {
                // The view shows no sync times, so the log keeps them.
                Ok(state) => {
                    self.failures.remove(&key);
                    tracing::debug!(
                        category = "orchestrator_sync",
                        provider = ?key.provider,
                        host = key.host.as_str(),
                        repository = key.repository.as_str(),
                        elapsed_ms = now.elapsed().as_millis(),
                        state = ?state,
                        "Orchestrator source synced"
                    );
                    state
                }
                Err(Error::Cancelled) => return,
                Err(error) => {
                    let failures = self.failures.entry(key.clone()).or_default();
                    *failures = failures.saturating_add(1);
                    let wait =
                        schedule::backoff(retry_wait(&error, self.cooldown.take()), *failures);
                    tracing::warn!(
                        category = "orchestrator_sync",
                        provider = ?key.provider,
                        host = key.host.as_str(),
                        repository = key.repository.as_str(),
                        retry_in_secs = wait.as_secs(),
                        error = %error,
                        "Orchestrator source sync failed"
                    );
                    self.retry.push((key.clone(), Instant::now() + wait));
                    match &error {
                        // Waits as a failure does, but offers the sign-in.
                        Error::Azure(source) if source.needs_sign_in() => SyncState::SignIn,
                        Error::Gitlab(source) if source.needs_sign_in() => SyncState::SignIn,
                        _ => SyncState::Failed(Arc::new(error)),
                    }
                }
            };
            self.set_state(&key, state);
            if let Err(error) = self.reload() {
                self.snapshot.error = Some(Arc::new(error));
            }
            self.publish();
            self.wal.checkpoint_if_due(self.store.as_ref());
        }
    }

    fn sync_source(&mut self, key: &SourceKey, token: Option<&Tokens>) -> Result<SyncState> {
        let (Some(store), Some(host)) = (self.store.as_mut(), self.host.as_ref()) else {
            return Ok(SyncState::Unsupported);
        };
        let writable = store.access() == Access::ReadWrite;
        match key.provider {
            Provider::Beads => {
                let (items, checkpoint) =
                    ssh_slots::run(&self.request.target, &self.cancelled, || {
                        beads::sync(host, key, &self.cancelled)
                    })?;
                let count = items.len();
                if writable {
                    store.replace_items(key, &items, &checkpoint)?;
                    self.wal.mark_dirty();
                    self.uncached.remove(key);
                } else {
                    self.uncached.insert(key.clone(), items);
                }
                Ok(SyncState::Synced {
                    at: Utc::now(),
                    count,
                })
            }
            Provider::Github => match token {
                Some(tokens) => self.github_listing(key, tokens),
                None => Ok(SyncState::SignIn),
            },
            Provider::Azure => self.sync_azure(key, writable),
            Provider::Gitlab => {
                let previous = store.checkpoint(key)?;
                let listing = self.gitlab_listing(key, previous.as_ref())?;
                let Some(store) = self.store.as_mut() else {
                    return Ok(SyncState::Unsupported);
                };
                let count = listing.items.len();
                if !listing.complete || !writable {
                    self.uncached.insert(key.clone(), listing.items);
                    return Ok(if listing.complete {
                        SyncState::Synced {
                            at: Utc::now(),
                            count,
                        }
                    } else {
                        SyncState::Capped { count }
                    });
                }
                store.replace_items(key, &listing.items, &listing.checkpoint)?;
                self.wal.mark_dirty();
                self.uncached.remove(key);
                Ok(SyncState::Synced {
                    at: Utc::now(),
                    count,
                })
            }
        }
    }

    /// Reads the shown remote as GitLab once glab knows its host, such as
    /// through an `ssh_host` added after the repository was found.
    pub(super) fn recognize(&mut self, cli: impl FnOnce() -> Vec<gitlab::cli_hosts::CliHost>) {
        let Some(mut info) = self.snapshot.repo.clone() else {
            return;
        };
        if recognize(&mut info, cli) {
            self.snapshot.sources = statuses(&info, self.request.token.as_ref());
            self.snapshot.repo = Some(info);
        }
    }

    pub(super) fn set_state(&mut self, key: &SourceKey, state: SyncState) {
        if let Some(status) = self.snapshot.sources.iter_mut().find(|s| s.key == *key) {
            status.state = state;
        }
    }
}
