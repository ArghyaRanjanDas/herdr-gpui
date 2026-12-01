//! Workspaces open on the same main checkout of a repository. Only one
//! checkout of a repository is not a linked worktree, so two workspaces with
//! the same repository key that are both not linked work in the same folder:
//! the same files, the same index, and the same branch. The first in daemon
//! order stands for the checkout, as the only one did; each later one is
//! listed under it, like a linked worktree, and marked as sharing it. Marks
//! look across a host's sessions, since Herdr 1 and the app's own workspaces
//! can open the same folder.

use sheprd_client::protocol::AgentStatus;
use sheprd_session::{Session, Workspace};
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

/// Whether `workspace` stands on a repository's main checkout, as the key it
/// shares with every workspace there.
fn main_checkout(workspace: &Workspace) -> Option<&str> {
    let tree = workspace.worktree.as_ref()?;
    // A shell that left the checkout shares none of its files.
    (!tree.linked && !sheprd_github::checkout::left_checkout(&tree.key, &workspace.cwd))
        .then_some(tree.key.as_str())
}

/// The later workspaces on shared main checkouts among one session's
/// workspaces, which the sidebar lists under the first one there. Rows of
/// another session are laid out apart, so [`HostSharing`] marks those.
#[derive(Debug, Default)]
pub(crate) struct SharedCheckouts {
    later: HashSet<usize>,
}

impl SharedCheckouts {
    pub(crate) fn of(workspaces: &[Workspace]) -> Self {
        let mut first = HashSet::<&str>::new();
        let later = workspaces
            .iter()
            .enumerate()
            .filter_map(|(index, workspace)| {
                let key = main_checkout(workspace)?;
                (!first.insert(key)).then_some(index)
            })
            .collect();
        Self { later }
    }

    /// Whether `index` is a later workspace on a checkout another one already
    /// stands for, which the sidebar lists under that one.
    pub(crate) fn is_later(&self, index: usize) -> bool {
        self.later.contains(&index)
    }
}

/// What a row says about the checkout it shares, and the name of the
/// workspace it shares it with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Mark {
    pub(crate) sharing: Sharing,
    /// For a contended row, another workspace whose agent works there now;
    /// otherwise the first workspace on the checkout.
    pub(crate) partner: String,
}

/// Sharing across every session of one host: Herdr 1's workspaces and the
/// ones the app keeps for herdr-core open the same folders, so a workspace of
/// one can share a checkout with a workspace of the other.
#[derive(Debug, Default)]
pub(crate) struct HostSharing {
    /// By session, in `Sessions::each` order, then by workspace.
    marks: Vec<Vec<Option<Mark>>>,
}

impl HostSharing {
    pub(crate) fn of(sessions: &crate::session_model::Sessions) -> Self {
        Self::of_sessions(sessions.each())
    }

    pub(crate) fn of_sessions<'a>(sessions: impl IntoIterator<Item = &'a Session>) -> Self {
        let sessions: Vec<&Session> = sessions.into_iter().collect();
        // Each checkout's workspaces, as (session, index), first to last.
        let mut checkouts = HashMap::<&str, Vec<(usize, usize)>>::new();
        for (number, session) in sessions.iter().enumerate() {
            for (index, workspace) in session.workspaces.iter().enumerate() {
                if let Some(key) = main_checkout(workspace) {
                    checkouts.entry(key).or_default().push((number, index));
                }
            }
        }
        let workspace = |(number, index): (usize, usize)| &sessions[number].workspaces[index];
        // A workspace's status shows its most pressing agent, so a blocked
        // agent would hide a working one beside it: ask the agents.
        let working = |(number, index): (usize, usize)| {
            let session = sessions[number];
            let workspace = &session.workspaces[index];
            workspace.status == AgentStatus::Working
                || session.agents.iter().any(|agent| {
                    agent.workspace == workspace.id && agent.status == AgentStatus::Working
                })
        };
        let name = |member: (usize, usize)| {
            crate::sidebar::workspace_label(workspace(member), false).to_owned()
        };
        let mut marks: Vec<Vec<Option<Mark>>> = sessions
            .iter()
            .map(|session| vec![None; session.workspaces.len()])
            .collect();
        for members in checkouts.values().filter(|members| members.len() > 1) {
            let busy: Vec<(usize, usize)> = members
                .iter()
                .copied()
                .filter(|&member| working(member))
                .collect();
            for (position, &member) in members.iter().enumerate() {
                let other = busy.iter().copied().find(|&other| other != member);
                let mark = match other.filter(|_| busy.contains(&member)) {
                    Some(other) => Some(Mark {
                        sharing: Sharing::Contended,
                        partner: name(other),
                    }),
                    None => (position > 0).then(|| Mark {
                        sharing: Sharing::Quiet,
                        partner: name(members[0]),
                    }),
                };
                marks[member.0][member.1] = mark;
            }
        }
        Self { marks }
    }

    /// What the row of workspace `index` in session `number` says, if it
    /// shares its checkout.
    pub(crate) fn mark(&self, number: usize, index: usize) -> Option<&Mark> {
        self.marks.get(number)?.get(index)?.as_ref()
    }

    /// [`Self::mark`] for the workspace with `id` kept by `keeper`.
    pub(crate) fn mark_of(
        &self,
        sessions: &crate::session_model::Sessions,
        keeper: sheprd_session::Keeper,
        id: &str,
    ) -> Option<&Mark> {
        sessions
            .keyed()
            .enumerate()
            .filter(|(_, (kept, _))| *kept == keeper)
            .find_map(|(number, (_, session))| {
                let index = session.workspaces.iter().position(|w| w.id == id)?;
                self.mark(number, index)
            })
    }
}

#[cfg(test)]
mod tests;
