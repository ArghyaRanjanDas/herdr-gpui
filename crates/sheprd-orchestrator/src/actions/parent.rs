//! The workspace a dispatch creates its worktree through. Herdr creates
//! worktrees only from a repository's parent workspace, its main checkout.
use super::*;
use std::path::Path;

/// The workspace new worktrees of `workspace_id`'s repository are created
/// from. A view opened in a linked worktree goes through its parent,
/// opening one on the main checkout when none is.
pub(super) fn parent_workspace(
    site: &Site,
    workspace_id: &str,
    cancelled: &AtomicBool,
) -> Result<String> {
    const READING: &str = "Reading the workspaces";
    const OPENING: &str = "Opening the repository";
    let snapshot = host_snapshot(&site.host, READING, cancelled)?;
    if let Some(parent) = parent_of(&snapshot, workspace_id, &site.main_root) {
        return Ok(parent.to_owned());
    }
    let output = herdr(
        &site.host,
        &[
            "workspace",
            "create",
            "--cwd",
            &site.main_root,
            "--no-focus",
        ],
        OPENING,
        cancelled,
    )?;
    Ok(
        serde_json::from_slice::<Envelope<WorkspaceCreated>>(&output)
            .map_err(|source| Error::OutputJson {
                operation: OPENING,
                source,
            })?
            .result
            .workspace
            .workspace_id,
    )
}

/// `workspace_id` when it is its repository's main checkout, else an open
/// parent workspace of the repository whose main checkout is `main_root`;
/// `None` when a linked worktree has no parent open.
///
/// Herdr's snapshot names a checkout only for workspaces its worktree
/// actions made. Any other workspace, such as one opened on a linked
/// worktree's folder, Herdr reads from its folder, so it goes through the
/// parent on `main_root` when one is open, and is passed through for Herdr
/// to read otherwise, as is a workspace the snapshot lacks.
pub fn parent_of<'a>(
    snapshot: &'a HostSnapshot,
    workspace_id: &'a str,
    main_root: &str,
) -> Option<&'a str> {
    let Some(workspace) = snapshot.workspace(workspace_id) else {
        return Some(workspace_id);
    };
    let own = workspace.worktree.as_ref();
    if own.is_some_and(|tree| !tree.is_linked_worktree) {
        return Some(workspace_id);
    }
    let parent = snapshot
        .workspaces
        .iter()
        .find(|workspace| {
            workspace.worktree.as_ref().is_some_and(|tree| {
                !tree.is_linked_worktree
                    && match own {
                        Some(own) => tree.repo_key == own.repo_key,
                        // Compared by components, so a trailing `/` is no difference.
                        None => Path::new(&tree.repo_root) == Path::new(main_root),
                    }
            })
        })
        .map(|workspace| workspace.workspace_id.as_str());
    match own {
        Some(_) => parent,
        None => parent.or(Some(workspace_id)),
    }
}
