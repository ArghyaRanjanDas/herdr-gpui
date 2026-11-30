//! Which Git checkout a folder is, as Herdr 1 reports it for each of its
//! workspaces: the repository every checkout of it shares, whether this one
//! is a linked worktree, and its branch. herdr-core reports none of this, so
//! the app asks Git for the workspaces it keeps for Herdr 2.

use crate::git::git;
use std::{
    io::{self, Read},
    path::{Path, PathBuf},
    time::Instant,
};

const MAX_GIT_META_BYTES: u64 = 4096;

/// A folder's checkout.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Identity {
    /// The checked-out branch; `None` when `HEAD` is detached.
    pub branch: Option<String>,
    /// The repository's common Git directory, absolute: every checkout of
    /// one repository shares it, as Herdr 1's worktree key.
    pub key: String,
    /// The repository's name, from that directory.
    pub label: String,
    /// A linked worktree rather than the repository's main checkout.
    pub linked: bool,
    /// The top-level folder of this checkout, including a linked worktree's own root.
    pub root: String,
}

/// Resolved local Git directory paths from the filesystem without spawning `git`.
pub(crate) struct LocalGit {
    pub(crate) common: PathBuf,
    pub(crate) own: PathBuf,
    pub(crate) root: PathBuf,
    pub(crate) branch: Option<String>,
}

/// Fast in-process Git discovery for standard checkouts and linked worktrees.
/// Returns `Some(Some(git))` when resolved, `Some(None)` when confirmed outside
/// any Git repository, or `None` when callers should fall back to `git`.
pub(crate) fn discover_local(dir: &str) -> Option<Option<LocalGit>> {
    if std::env::var_os("GIT_DIR").is_some()
        || std::env::var_os("GIT_WORK_TREE").is_some()
        || std::env::var_os("GIT_COMMON_DIR").is_some()
    {
        return None;
    }
    let canonical = std::fs::canonicalize(dir).ok()?;
    if !canonical.is_dir() {
        return None;
    }
    for ancestor in canonical.ancestors() {
        let dot_git = ancestor.join(".git");
        let meta = match std::fs::symlink_metadata(&dot_git) {
            Ok(meta) => meta,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                // A bare repository has HEAD and objects directly in the directory;
                // fall back to `git` so bare checkouts are never mistaken for plain dirs.
                if ancestor.join("HEAD").is_file() && ancestor.join("objects").is_dir() {
                    return None;
                }
                continue;
            }
            Err(_) => return None,
        };
        let (own, common) = if meta.is_dir() {
            if !dot_git.join("HEAD").is_file() {
                return None;
            }
            let own = std::fs::canonicalize(&dot_git).ok()?;
            (own.clone(), own)
        } else if meta.is_file() {
            let text = read_small(&dot_git)?;
            let raw = text.lines().next()?.strip_prefix("gitdir:")?.trim();
            if raw.is_empty() {
                return None;
            }
            let raw_path = Path::new(raw);
            let joined = if raw_path.is_absolute() {
                raw_path.to_path_buf()
            } else {
                ancestor.join(raw_path)
            };
            let own = std::fs::canonicalize(&joined).ok()?;
            if !own.join("HEAD").is_file() {
                return None;
            }
            let commondir_path = own.join("commondir");
            let common = match std::fs::symlink_metadata(&commondir_path) {
                Ok(m) if m.is_file() => {
                    let rel = read_small(&commondir_path)?;
                    let rel = rel.trim();
                    if rel.is_empty() {
                        return None;
                    }
                    let p = Path::new(rel);
                    let resolved = if p.is_absolute() {
                        p.to_path_buf()
                    } else {
                        own.join(p)
                    };
                    std::fs::canonicalize(&resolved).ok()?
                }
                Err(error) if error.kind() == io::ErrorKind::NotFound => own.clone(),
                _ => return None,
            };
            (own, common)
        } else {
            return None;
        };
        let head = read_small(&own.join("HEAD"))?;
        let head = head.trim_end_matches(['\r', '\n']);
        let branch = if let Some(target) = head.strip_prefix("ref:") {
            let branch = target.trim().strip_prefix("refs/heads/")?;
            if branch.is_empty() {
                return None;
            }
            Some(branch.to_owned())
        } else if (head.len() == 40 || head.len() == 64)
            && head.bytes().all(|byte| byte.is_ascii_hexdigit())
        {
            None
        } else {
            return None;
        };
        return Some(Some(LocalGit {
            common,
            own,
            root: ancestor.to_path_buf(),
            branch,
        }));
    }
    Some(None)
}

fn read_small(path: &Path) -> Option<String> {
    let file = std::fs::File::open(path).ok()?;
    let mut bytes = Vec::new();
    file.take(MAX_GIT_META_BYTES + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() as u64 > MAX_GIT_META_BYTES {
        return None;
    }
    String::from_utf8(bytes).ok()
}

/// `dir`'s checkout, or `None` when it is no Git checkout. Reads standard
/// checkouts directly from `.git` and falls back to `git` for unusual setups.
pub fn identity(
    dir: &str,
    deadline: Instant,
    cancelled: &impl Fn() -> bool,
) -> crate::Result<Option<Identity>> {
    if let Some(found) = discover_local(dir) {
        match found {
            None => return Ok(None),
            Some(local) => {
                if let (Some(key), Some(root)) = (local.common.to_str(), local.root.to_str()) {
                    return Ok(Some(Identity {
                        branch: local.branch,
                        key: key.to_owned(),
                        label: repository_name(&local.common),
                        linked: local.own != local.common,
                        root: root.to_owned(),
                    }));
                }
            }
        }
    }
    let dirs = match git(
        dir,
        &[
            "rev-parse",
            "--path-format=absolute",
            "--git-common-dir",
            "--git-dir",
            "--show-toplevel",
        ],
        "rev-parse",
        deadline,
        cancelled,
    ) {
        Ok(dirs) => dirs,
        // Only a confirmed non-checkout clears a previously known identity.
        Err(crate::Error::Git(crate::git::Error::Failed { .. })) if outside_repository(dir) => {
            return Ok(None);
        }
        Err(error) => return Err(error),
    };
    let mut lines = dirs.lines();
    let (Some(common), Some(own), Some(root)) = (lines.next(), lines.next(), lines.next()) else {
        return Ok(None);
    };
    // Unlike `rev-parse --abbrev-ref HEAD`, this answers on a branch with
    // no commit yet; it fails, quietly, only when HEAD is detached.
    let branch = git(
        dir,
        &["symbolic-ref", "--quiet", "--short", "HEAD"],
        "symbolic-ref",
        deadline,
        cancelled,
    )
    .ok()
    .filter(|branch| !branch.is_empty());
    Ok(Some(Identity {
        branch,
        key: common.to_owned(),
        label: repository_name(Path::new(common)),
        linked: Path::new(own) != Path::new(common),
        root: root.to_owned(),
    }))
}

/// A failed Git child alone cannot prove a folder is outside Git: a broken
/// checkout, permission error, or unavailable executable must not erase a
/// previous identity. Confirm absence through readable ancestor directories.
fn outside_repository(dir: &str) -> bool {
    if std::env::var_os("GIT_DIR").is_some() {
        return false;
    }
    let Ok(dir) = std::fs::canonicalize(dir) else {
        return false;
    };
    if !dir.is_dir() {
        return false;
    }
    for ancestor in dir.ancestors() {
        match std::fs::symlink_metadata(ancestor.join(".git")) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            _ => return false,
        }
    }
    true
}

/// The repository's folder name from its common Git directory: the folder
/// holding `.git`, or a bare repository's name without `.git`.
fn repository_name(common: &Path) -> String {
    let name = match common.file_name() {
        Some(name) if name == ".git" => common.parent().and_then(Path::file_name),
        Some(_) => common.file_stem(),
        None => None,
    };
    name.map_or_else(String::new, |name| name.to_string_lossy().into_owned())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
