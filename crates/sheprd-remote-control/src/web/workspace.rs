//! `POST /api/v2/workspaces/{workspace}/close` and `.../remove-worktree`: a
//! phone closes a workspace, or deletes its linked worktree and closes it,
//! as Sheprd's workspace menu does. Herdr 1 does both through its API; a
//! workspace Sheprd keeps for Herdr 2 is Sheprd's to change, while it runs.
//!
//! A checkout with uncommitted changes stays unless the phone asks with
//! `?discard=true`, which it sends only once the person confirmed losing
//! them. One whose `.herdr/worktree.toml` has an archive script is left for
//! Sheprd, which runs that script first.

use super::{ApiError, Device, Shared};
use crate::{
    control::layout::{HerdrCloseTarget, Op},
    hub::ApiMethod,
};
use axum::{
    Json,
    extract::{Path, Query, State},
};
use serde_json::{Value, json};
use sheprd_client::{ConnectTarget, ScriptHost, ScriptLimits, run_script, shell_quote};
use std::{io::Read as _, path::Path as FsPath, sync::atomic::AtomicBool, time::Duration};

/// Where a checkout's worktree scripts live, as Sheprd reads them.
const SCRIPTS: &str = ".herdr/worktree.toml";
/// Larger script files are not read, as Sheprd refuses them.
const MAX_SCRIPTS: u64 = 64 * 1024;
/// How long a phone waits for a running desktop Sheprd to record (or clear)
/// a Herdr 1 workspace close mark before proceeding directly to Herdr 1.
const HERDR_CLOSE_NOTIFY_WAIT: Duration = Duration::from_secs(2);

/// What a phone does to a workspace.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Action {
    Close,
    /// `discard`: the person confirmed losing uncommitted changes.
    RemoveWorktree {
        discard: bool,
    },
}

impl Action {
    /// The change Sheprd makes to a workspace it keeps.
    fn op(self, workspace: String) -> Op {
        match self {
            Self::Close => Op::CloseWorkspace { workspace },
            Self::RemoveWorktree { discard } => Op::RemoveWorktree { workspace, discard },
        }
    }
}

/// The Herdr 1 method and parameters for `action` on `workspace`. A close
/// closes this workspace alone, never its repository's other checkouts.
pub(crate) fn herdr_call(action: Action, workspace: &str) -> (ApiMethod, Value) {
    match action {
        Action::Close => (
            ApiMethod::WorkspaceClose,
            json!({ "workspace_id": workspace, "close_group": false }),
        ),
        Action::RemoveWorktree { discard } => (
            ApiMethod::WorktreeRemove,
            json!({ "workspace_id": workspace, "force": discard, "trust_repository": false }),
        ),
    }
}

/// Whether the worktree scripts at `checkout` name an archive script, or
/// cannot be read to tell: either way Sheprd should delete it.
pub(crate) fn needs_archive(checkout: &std::path::Path) -> bool {
    let file = match std::fs::File::open(checkout.join(SCRIPTS)) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return false,
        Err(_) => return true,
    };
    let mut text = String::new();
    if file
        .take(MAX_SCRIPTS + 1)
        .read_to_string(&mut text)
        .is_err()
        || text.len() as u64 > MAX_SCRIPTS
    {
        return true;
    }
    needs_archive_text(&text)
}

#[derive(serde::Deserialize, Default)]
struct WorktreeFile {
    #[serde(default)]
    scripts: WorktreeScripts,
}

#[derive(serde::Deserialize, Default)]
struct WorktreeScripts {
    archive: Option<String>,
}

fn needs_archive_text(text: &str) -> bool {
    toml::from_str::<WorktreeFile>(text).map_or(true, |file| {
        file.scripts
            .archive
            .is_some_and(|script| !script.trim().is_empty())
    })
}

/// Checks the archive script at the Git checkout root of `cwd`. Workspaces
/// may use a subdirectory as their working directory; failing to resolve the
/// root must leave deletion to Sheprd rather than skip its cleanup script.
pub(super) fn wsl_archive_script(output: &[u8]) -> bool {
    const MISSING: &[u8] = b"missing\n";
    let Some(text) = output.strip_prefix(b"present\n") else {
        return output != MISSING;
    };
    if text.len() as u64 > MAX_SCRIPTS {
        return true;
    }
    std::str::from_utf8(text).map_or(true, needs_archive_text)
}

fn needs_archive_for(target: &ConnectTarget, cwd: &str) -> bool {
    if let ConnectTarget::Wsl { distro, .. } = target {
        let script = format!(
            r#"root=$(git -C {} rev-parse --show-toplevel) || exit 1
directory="$root/.herdr"
if [ ! -e "$directory" ]; then printf 'missing\n'; exit 0; fi
if [ ! -d "$directory" ] || [ ! -r "$directory" ] || [ ! -x "$directory" ]; then exit 1; fi
file="$directory/worktree.toml"
if [ ! -e "$file" ]; then printf 'missing\n'; exit 0; fi
printf 'present\n'
head -c {} "$file""#,
            shell_quote(cwd),
            MAX_SCRIPTS + 1
        );
        let mut output = Vec::new();
        let result = run_script(
            ScriptHost::Wsl(distro),
            &script,
            std::io::empty(),
            &mut output,
            ScriptLimits {
                output: MAX_SCRIPTS + 16,
                idle: Duration::from_secs(5),
            },
            &AtomicBool::new(false),
        );
        return result.is_err() || wsl_archive_script(&output);
    }
    let Ok(root) = crate::native::changes::local::root(FsPath::new(cwd)) else {
        return true;
    };
    needs_archive(&root)
}

pub(super) async fn close(
    State(state): State<Shared>,
    _device: Device,
    Path(workspace): Path<String>,
) -> Result<Json<Value>, ApiError> {
    act(&state, workspace, Action::Close).await
}

/// The query of a deletion; a phone that predates it sends none.
#[derive(serde::Deserialize, Default)]
pub(super) struct Removal {
    #[serde(default)]
    discard: bool,
}

pub(super) async fn remove_worktree(
    State(state): State<Shared>,
    _device: Device,
    Path(workspace): Path<String>,
    Query(removal): Query<Removal>,
) -> Result<Json<Value>, ApiError> {
    let action = Action::RemoveWorktree {
        discard: removal.discard,
    };
    act(&state, workspace, action).await
}

async fn act(state: &Shared, workspace: String, action: Action) -> Result<Json<Value>, ApiError> {
    let (cwd, worktree, target) = {
        let layout = state.hub.layout();
        let listed = layout.workspace(&workspace).ok_or(ApiError::NotFound)?;
        (
            listed.cwd.clone(),
            listed.worktree.clone(),
            state.hub.workspace_target(listed.session.as_deref()),
        )
    };
    if matches!(action, Action::RemoveWorktree { .. }) {
        if worktree.is_some_and(|tree| !tree.is_linked_worktree) {
            return Err(ApiError::Invalid("only a linked worktree can be deleted"));
        }
        if cwd.is_empty() {
            return Err(ApiError::Invalid(
                "this workspace has no checkout to delete",
            ));
        }
        let check_target = target.clone();
        let archive = tokio::task::spawn_blocking(move || needs_archive_for(&check_target, &cwd))
            .await
            .unwrap_or(true);
        if archive {
            return Err(ApiError::Invalid(
                "this worktree has an archive script; delete it in Sheprd, which runs it first",
            ));
        }
    }
    if state.hub.kept_workspace(&workspace) {
        let keeper = crate::hub::Keeper::Saved {
            tab: crate::hub::TabRef::File(0),
            terminal: String::new(),
        };
        crate::native::changes::arrange(state, keeper, action.op(workspace)).await?;
        return Ok(Json(json!({})));
    }
    let (_, raw_workspace) = crate::hub::split_workspace_id(&workspace);
    let raw_workspace = raw_workspace.to_owned();
    let close_target = herdr_close_target(&target);
    let notified = match close_target.as_ref() {
        Some(close_target) => {
            notify_desktop_herdr_close(state, &raw_workspace, close_target, false).await
        }
        None => false,
    };
    let (method, params) = herdr_call(action, &workspace);
    let result = state.hub.call(method, params).await;
    if result.is_err()
        && notified
        && let Some(close_target) = close_target.as_ref()
    {
        let _ = notify_desktop_herdr_close(state, &raw_workspace, close_target, true).await;
    }
    result?;
    Ok(Json(json!({})))
}

/// Identifies the exact Herdr 1 daemon owning a workspace so desktop never marks
/// an unrelated endpoint sharing the same raw workspace ID.
pub(crate) fn herdr_close_target(target: &ConnectTarget) -> Option<HerdrCloseTarget> {
    match target {
        ConnectTarget::Wsl { distro, session } => Some(HerdrCloseTarget::Wsl {
            distro: distro.clone(),
            session: session.clone(),
        }),
        _ => target
            .socket_path()
            .ok()
            .map(|path| HerdrCloseTarget::Local {
                scope: format!("local:{}", path.display()),
            }),
    }
}

/// Tells a running desktop Sheprd that the phone is explicitly closing or
/// deleting Herdr 1 `workspace` (or clears that mark when `cancel` is true
/// after Herdr refused), so desktop tears down its Herdr 2 tabs instead of
/// promoting them when the workspace disappears.
async fn notify_desktop_herdr_close(
    state: &Shared,
    workspace: &str,
    target: &HerdrCloseTarget,
    cancel: bool,
) -> bool {
    let op = Op::HerdrWorkspaceClosing {
        workspace: workspace.to_owned(),
        target: target.clone(),
        cancel,
    };
    let Ok(mut pending) = state
        .changes
        .ask_layout(0, String::new(), op, std::time::Instant::now())
    else {
        return false;
    };
    match tokio::time::timeout(HERDR_CLOSE_NOTIFY_WAIT, pending.answer()).await {
        Ok(Some(crate::control::layout::Answer::Done)) => true,
        Ok(Some(other)) => {
            tracing::debug!(?other, "Sheprd did not acknowledge a Herdr 1 close mark");
            false
        }
        Ok(None) | Err(_) => !pending.withdraw_layout(),
    }
}
