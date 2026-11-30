//! Workspaces open on the same main checkout of a repository. Only one
//! checkout of a repository is not a linked worktree, so two workspaces with
//! the same repository key that are both not linked work in the same folder:
//! the same files, the same index, and the same branch. The first in daemon
//! order stands for the checkout, as the only one did; each later one is
//! listed under it, like a linked worktree, and marked as sharing it.

use sheprd_client::protocol::AgentStatus;
use sheprd_session::Workspace;
use std::collections::{HashMap, HashSet};

/// What a row says about the checkout it shares.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Sharing {
    /// A later workspace on a checkout another one already stands for.
    Quiet,
    /// Agents work in this workspace and in another one on the same
    /// checkout at once, so their changes can overwrite each other's.
    Contended,
}

impl Sharing {
    /// How scripts and the host layout read it.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Quiet => "checkout",
            Self::Contended => "contended",
        }
    }
}

/// The workspaces on shared main checkouts among a session's workspaces.
#[derive(Debug, Default)]
pub(crate) struct SharedCheckouts {
    /// Each later workspace's index, with the index of the first one open on
    /// its checkout.
    heads: HashMap<usize, usize>,
    contended: HashSet<usize>,
}

impl SharedCheckouts {
    pub(crate) fn of(workspaces: &[Workspace]) -> Self {
        let mut first = HashMap::<&str, usize>::new();
        let mut heads = HashMap::new();
        let mut members = HashMap::<usize, Vec<usize>>::new();
        for (index, workspace) in workspaces.iter().enumerate() {
            let Some(tree) = workspace.worktree.as_ref() else {
                continue;
            };
            // A shell that left the checkout shares none of its files.
            if tree.linked || sheprd_github::checkout::left_checkout(&tree.key, &workspace.cwd) {
                continue;
            }
            match first.get(tree.key.as_str()) {
                Some(&head) => {
                    heads.insert(index, head);
                    members
                        .entry(head)
                        .or_insert_with(|| vec![head])
                        .push(index);
                }
                None => {
                    first.insert(&tree.key, index);
                }
            }
        }
        let mut contended = HashSet::new();
        for group in members.values() {
            let working: Vec<usize> = group
                .iter()
                .copied()
                .filter(|&index| workspaces[index].status == AgentStatus::Working)
                .collect();
            if working.len() > 1 {
                contended.extend(working);
            }
        }
        Self { heads, contended }
    }

    /// Whether `index` is a later workspace on a checkout another one already
    /// stands for, which the sidebar lists under that one.
    pub(crate) fn is_later(&self, index: usize) -> bool {
        self.heads.contains_key(&index)
    }

    /// The workspace `index` shares its checkout with: the first one open
    /// there for a later one, and the first later one for that one.
    pub(crate) fn partner(&self, index: usize) -> Option<usize> {
        self.heads.get(&index).copied().or_else(|| {
            self.heads
                .iter()
                .filter(|&(_, &head)| head == index)
                .map(|(&later, _)| later)
                .min()
        })
    }

    /// What the row at `index` says: every later workspace says it shares
    /// the checkout, and the first one only while agents collide there.
    pub(crate) fn sharing(&self, index: usize) -> Option<Sharing> {
        if self.contended.contains(&index) {
            Some(Sharing::Contended)
        } else if self.is_later(index) {
            Some(Sharing::Quiet)
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests;
