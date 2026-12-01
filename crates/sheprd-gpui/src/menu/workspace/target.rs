use super::Source;
use sheprd_client::protocol::ClientShellWorktree;

pub(crate) struct WorkspaceTarget {
    pub(in crate::menu) boot_id: String,
    pub(in crate::menu) id: String,
    pub(in crate::menu) label: String,
    pub(in crate::menu) worktree: Option<ClientShellWorktree>,
    pub(in crate::menu) close_members: Vec<String>,
    /// The key toggled by the sidebar row's chevron.
    pub(in crate::menu) fold_key: Option<String>,
    pub(in crate::menu) branch: Option<String>,
    /// The branch a new worktree starts from, when it is not this checkout's
    /// `HEAD`: a linked checkout asks its main checkout, the only source the
    /// daemon accepts, to branch from the linked checkout's branch instead.
    pub(in crate::menu) base: Option<String>,
    /// How worktree requests name the repository to the daemon.
    pub(in crate::menu) source: Source,
    /// Who carries out what the menu asks: Herdr 1's daemon, or the app for
    /// a workspace it keeps for Herdr 2 (`kept.rs`).
    pub(in crate::menu) keeper: sheprd_session::Keeper,
    /// A remembered folder with no live daemon workspace behind its row.
    pub(in crate::menu) retained: bool,
    /// Last known pull request persisted on a retained closed folder.
    pub(in crate::menu) retained_pr: Option<crate::pull_request::SavedPullRequest>,
    /// Whether the user muted the workspace's notifications when the menu
    /// opened, which picks what the toggle in its header does.
    pub(in crate::menu) muted: bool,
}

impl WorkspaceTarget {
    pub(crate) fn id(&self) -> &str {
        &self.id
    }

    /// Who renames it: Herdr 1's daemon, or the app.
    pub(crate) fn keeper(&self) -> sheprd_session::Keeper {
        self.keeper
    }

    /// A saved project row, whose folder is available without a live workspace.
    pub(in crate::menu) fn retained(
        id: String,
        label: String,
        cwd: String,
        branch: Option<String>,
        worktree: Option<ClientShellWorktree>,
        retained_pr: Option<crate::pull_request::SavedPullRequest>,
    ) -> Self {
        Self {
            boot_id: String::new(),
            id,
            label,
            worktree,
            close_members: Vec::new(),
            fold_key: None,
            branch,
            base: None,
            source: Source::Directory(cwd),
            keeper: sheprd_session::Keeper::Herdr1,
            muted: false,
            retained: true,
            retained_pr,
        }
    }
}
