//! Read-only PR prefetch. One worker, bounded memory, and no UI-thread I/O.
//! Writes to a pull request live in `pr_actions`, behind explicit user actions.

mod batch;
mod cache;
mod error;
mod fetch;
mod lookup;
mod model;
mod parse;
mod remote;
mod stack;
mod store;

#[cfg(test)]
mod tests;

pub use {
    cache::Cache,
    error::Error,
    fetch::{fetch, local_checkout, run, run_bytes},
    lookup::Lookup,
    model::{
        CheckDetail, Input, MergeMethod, Origin, Outcome, PullRequest, ReviewDecision,
        SavedPullRequest, Standing, State, Tone, clean, fork_branch_number, key_input,
        key_input_on, repository_input, workspace_input,
    },
    remote::{Base, Remote, base_repository, remote_repository},
    stack::{Blocker, LAYER_LIMIT, Layer, QueueEntry, QueueState, Stack, Verdict},
    store::{Store, View},
};

pub use fetch::{by_number, local_repository, repository_key};
pub use model::MergeState;
#[cfg(any(test, feature = "test-support"))]
pub use {
    model::fixture,
    stack::{ready_stacked_fixture, restack_fixture, stacked_fixture},
};

use fetch::Origins;
use parse::{parse_graphql, parse_numbered};

/// Absence is a successful lookup with no PR, not an error.
type Result = crate::Result<Option<PullRequest>>;
