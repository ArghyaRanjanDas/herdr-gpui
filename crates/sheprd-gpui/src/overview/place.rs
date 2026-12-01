//! Where a row's agent runs, past its host: the Git repository it works in,
//! the checkout of it, and the folder its shell stands in. A row's second
//! line and the inspector's Where block read it.
//!
//! Herdr names a workspace's repository only for workspaces its worktree
//! actions made, so a missing repository says nothing about the checkout:
//! such a row names its workspace instead and claims no main checkout.

use sheprd_client::protocol::{ClientShellAgent, ClientShellSnapshot};

/// Untrusted names and paths are cut here: a row has one line for them.
const PART_LIMIT: usize = 200;

/// Which checkout of its repository an agent works in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Checkout {
    /// The repository's own folder.
    Main,
    /// A linked worktree, by its folder's name.
    Linked(String),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Place {
    /// The repository's name, when Herdr said which one it is.
    pub repository: Option<String>,
    /// Known only with the repository.
    pub checkout: Option<Checkout>,
    /// The folder the agent's shell stands in, else its workspace's.
    pub folder: Option<String>,
    /// Commits the branch is ahead of and behind its upstream.
    pub ahead_behind: Option<(usize, usize)>,
}

impl Place {
    /// Where `agent` of `snapshot` runs.
    pub(crate) fn of(snapshot: &ClientShellSnapshot, agent: &ClientShellAgent) -> Self {
        let workspace = snapshot
            .workspaces
            .iter()
            .find(|workspace| workspace.workspace_id == agent.workspace_id);
        let pane = snapshot
            .panes
            .iter()
            .find(|pane| pane.pane_id == agent.pane_id);
        let root = workspace
            .map(|workspace| workspace.new_workspace_cwd.as_str())
            .filter(|cwd| !cwd.is_empty());
        let folder = pane
            .and_then(|pane| pane.foreground_cwd.as_deref().or(pane.cwd.as_deref()))
            .filter(|cwd| !cwd.is_empty())
            .or(root)
            .map(bounded);
        let tree = workspace.and_then(|workspace| workspace.worktree.as_ref());
        let checkout = tree.map(|tree| {
            if !tree.is_linked_worktree {
                return Checkout::Main;
            }
            // A linked worktree's root is its own folder; the shell may have
            // moved below it.
            root.or(folder.as_deref())
                .and_then(worktree_name)
                .map_or(Checkout::Main, Checkout::Linked)
        });
        Self {
            repository: tree
                .map(|tree| bounded(&tree.label))
                .filter(|name| !name.is_empty()),
            checkout,
            folder,
            ahead_behind: workspace.and_then(|workspace| workspace.git_ahead_behind),
        }
    }

    /// Where a Herdr 2 terminal in `folder` runs: core reports no repository.
    pub(crate) fn of_folder(folder: Option<&std::path::Path>) -> Self {
        Self {
            folder: folder.map(|folder| bounded(&folder.to_string_lossy())),
            ..Self::default()
        }
    }

    /// The linked worktree's name, which a row shows in place of a branch
    /// of the same name.
    pub(crate) fn worktree(&self) -> Option<&str> {
        match &self.checkout {
            Some(Checkout::Linked(name)) => Some(name),
            _ => None,
        }
    }
}

/// A linked worktree's folder name, without the `worktree-` Herdr starts the
/// folders it makes with.
fn worktree_name(path: &str) -> Option<String> {
    let name = path
        .trim_end_matches(['/', '\\'])
        .rsplit(['/', '\\'])
        .next()?;
    let name = name.strip_prefix("worktree-").unwrap_or(name);
    (!name.is_empty()).then(|| bounded(name))
}

/// Whether `branch` only repeats `worktree`, as Herdr's worktree actions name
/// the branch they make after the folder.
pub(crate) fn repeats(branch: &str, worktree: &str) -> bool {
    let branch = branch.strip_prefix("worktree/").unwrap_or(branch);
    let branch = branch.strip_prefix("worktree-").unwrap_or(branch);
    branch == worktree
}

fn bounded(text: &str) -> String {
    crate::notifications::safe_text(text, PART_LIMIT)
        .trim()
        .to_owned()
}
