//! The Details provider runs on Moonframe's provider thread. Only the host
//! sets the local root. A mod can select a discovered repository or browse a
//! directory beneath that root.
use moonframe::{Data, Handle, Native};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, VecDeque},
    fs,
    path::{Component, Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

pub(super) type Scope = Arc<Mutex<Option<String>>>;

#[derive(Clone, Default)]
pub(super) struct Details {
    pub(super) scope: Scope,
    current: Option<String>,
    repository: String,
    directory: String,
    last: Option<Value>,
}

impl Native for Details {
    fn start(&mut self, host: &Handle) -> Result<(), String> {
        self.tick(host);
        Ok(())
    }

    fn tick(&mut self, host: &Handle) {
        let scope = self.scope.lock().ok().and_then(|scope| scope.clone());
        if scope != self.current {
            self.current.clone_from(&scope);
            self.repository.clear();
            self.directory.clear();
        }
        let value = scope.as_deref().map_or(Value::Null, |root| {
            snapshot(root, &self.repository, &self.directory)
        });
        if self.last.as_ref() != Some(&value) {
            host.publish_json(&value);
            self.last = Some(value);
        }
    }

    fn receive(&mut self, host: &Handle, _: &str, message: Data) {
        let Some(scope) = message.get("scope").and_then(Data::as_str) else {
            return;
        };
        if self.current.as_deref() != Some(scope) {
            return;
        }
        if let Some(repo) = message
            .get("repository")
            .and_then(Data::as_str)
            .filter(|s| s.len() <= 4096)
        {
            repo.clone_into(&mut self.repository);
        } else if let Some(dir) = message.get("directory").and_then(Data::as_str).filter(|s| {
            s.len() <= 4096
                && Path::new(s)
                    .components()
                    .all(|c| matches!(c, Component::Normal(_)))
        }) {
            dir.clone_into(&mut self.directory);
        } else {
            return;
        }
        self.tick(host);
    }
}

fn git(root: &Path, args: &[&str], deadline: Instant) -> Option<String> {
    let bytes = sheprd_vcs::git::git_bytes(
        root.to_str()?,
        args,
        "read project details",
        deadline,
        &|| false,
        512 * 1024,
    )
    .ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

fn repositories(root: &Path, deadline: Instant) -> Vec<PathBuf> {
    if let Some(top) = git(root, &["rev-parse", "--show-toplevel"], deadline) {
        return vec![PathBuf::from(top.trim_end_matches(['\r', '\n']))];
    }
    let mut found = Vec::new();
    let mut queue = VecDeque::from([(root.to_owned(), 0)]);
    let mut budget = 3000usize;
    while let Some((path, depth)) = queue.pop_front() {
        if Instant::now() >= deadline || found.len() == 24 {
            break;
        }
        if path.join(".git").exists() {
            found.push(path);
        } else if depth < 5
            && let Ok(entries) = fs::read_dir(path)
        {
            for entry in entries.take(budget).flatten() {
                budget -= 1;
                let name = entry.file_name();
                let name = name.to_string_lossy();
                if !name.starts_with('.')
                    && !matches!(
                        name.as_ref(),
                        "target" | "node_modules" | "build" | "dist" | "DerivedData"
                    )
                    && entry.file_type().is_ok_and(|kind| kind.is_dir())
                {
                    queue.push_back((entry.path(), depth + 1));
                }
            }
        }
    }
    found.sort();
    found
}

fn checkout_details(repo: &Path, deadline: Instant) -> Value {
    let read = |args: &[&str]| git(repo, args, deadline);
    let diff = read(&[
        "diff",
        "--no-ext-diff",
        "--no-renames",
        "--numstat",
        "-z",
        "HEAD",
        "--",
    ])
    .or_else(|| {
        read(&[
            "diff",
            "--no-ext-diff",
            "--no-renames",
            "--numstat",
            "-z",
            "--cached",
            "--",
        ])
    })
    .unwrap_or_default();
    let counts: HashMap<_, _> = diff
        .split_terminator('\0')
        .filter_map(|row| {
            let mut fields = row.splitn(3, '\t');
            let counts = (fields.next()?, fields.next()?);
            Some((fields.next()?, counts))
        })
        .collect();
    let changes = read(&["status", "--porcelain=v1", "--no-renames", "-z"]).map(|status| {
        status.split_terminator('\0').take(200).filter_map(|row| {
            let path = row.get(3..)?;
            Some(json!({ "path": path, "status": row.get(..2)?.trim(), "counts": counts.get(path) }))
        }).collect::<Vec<_>>()
    });
    let commits = read(&["log", "-60", "--format=%h %s"])
        .map(|log| log.lines().map(str::to_owned).collect::<Vec<_>>());
    let branch = read(&["symbolic-ref", "--quiet", "--short", "HEAD"])
        .or_else(|| read(&["rev-parse", "--short", "HEAD"]));
    json!({ "path": repo, "branch": branch.as_deref().map(str::trim_end), "changes": changes, "commits": commits })
}

fn files(root: &Path, directory: &str) -> Option<Vec<Value>> {
    let root = root.canonicalize().ok()?;
    let dir = root.join(directory).canonicalize().ok()?;
    if !dir.starts_with(&root) {
        return None;
    }
    let mut entries: Vec<_> = fs::read_dir(dir)
        .ok()?
        .take(256)
        .flatten()
        .filter_map(|entry| {
            let kind = entry.file_type().ok()?;
            let name = entry.file_name().into_string().ok()?;
            (name != ".git").then_some((!kind.is_dir(), name))
        })
        .collect();
    entries.sort();
    Some(entries.into_iter().map(|(file, name)| {
        json!({ "name": name, "dir": !file, "relative": Path::new(directory).join(&name) })
    }).collect())
}

fn snapshot(scope: &str, wanted: &str, directory: &str) -> Value {
    let root = Path::new(scope);
    let deadline = Instant::now() + Duration::from_secs(2);
    let repos = repositories(root, deadline);
    let selected = repos
        .iter()
        .find(|repo| repo.as_path() == Path::new(wanted))
        .or_else(|| repos.first());
    let git = selected.map(|repo| checkout_details(repo, deadline));
    json!({ "scope": scope, "repos": repos, "git": git, "files": files(root, directory),
        "directory": directory, "parent": Path::new(directory).parent() })
}

#[cfg(test)]
mod tests;
