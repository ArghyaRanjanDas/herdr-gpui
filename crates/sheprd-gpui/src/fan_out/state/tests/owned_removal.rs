//! Keep removes an owned lane's checkout only once its agent is ended, and
//! never while another program runs there. A stand-in `herdr-core` on an
//! isolated `HOME` answers; the lane is a real linked checkout with its
//! owner receipt, so only the core's inventory decides.

use super::*;
use std::path::Path;

/// This computer with `HOME` at `home`, whose `herdr-core` logs each call
/// and answers `terminal.list` with `terminals`.
fn host(home: &Path, terminals: &str) -> Host {
    let script = r#"#!/usr/bin/env python3
import json, os, sys
from pathlib import Path

home = Path(os.environ["HOME"])
inventory = home / "inventory"
args = sys.argv[1:]
with (home / "calls.log").open("a") as log:
    print(" ".join(args), file=log)

if args == ["connect"]:
    request = json.load(sys.stdin)
    assert request["method"] == "terminal.list" and request["params"]["all"]
    print(json.dumps({"jsonrpc": "2.0", "id": request["id"], "result": json.loads(inventory.read_text())}))
elif args == ["kill", "--json", "--", "t9"]:
    inventory.write_text('{"terminals":[]}')
elif args != ["keep", "--off", "--json", "--", "t9"]:
    sys.exit(1)
"#;
    let bin = home.join(".local/bin");
    std::fs::create_dir_all(&bin).unwrap();
    crate::test_executable::write(bin.join("herdr-core"), script, 0o755).unwrap();
    std::fs::write(home.join("inventory"), terminals).unwrap();
    let mut host = origin().host;
    host.env = vec![("HOME".into(), home.display().to_string())];
    host
}

fn calls(home: &Path) -> Vec<String> {
    std::fs::read_to_string(home.join("calls.log"))
        .unwrap_or_default()
        .lines()
        .map(str::to_owned)
        .collect()
}

const OWNER: &str = "lane-a";

fn git(dir: &Path, args: &[&str]) {
    let status = std::process::Command::new("git")
        .arg("-C")
        .arg(dir)
        .args([
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .status()
        .unwrap();
    assert!(status.success(), "git {args:?}");
}

/// A linked checkout on branch `lane` carrying `OWNER`'s creation receipt.
fn lane(dir: &Path) -> work::Worktree {
    let repo = dir.join("repo");
    std::fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init", "-q"]);
    git(&repo, &["commit", "-q", "--allow-empty", "-m", "base"]);
    let path = dir.join("lane").canonicalize().unwrap_or(dir.join("lane"));
    git(
        &repo,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "lane",
            path.to_str().unwrap(),
        ],
    );
    let gitdir = std::process::Command::new("git")
        .arg("-C")
        .arg(&path)
        .args(["rev-parse", "--absolute-git-dir"])
        .output()
        .unwrap();
    let gitdir = String::from_utf8(gitdir.stdout).unwrap();
    std::fs::write(
        Path::new(gitdir.trim()).join("sheprd-fanout-owner"),
        format!("{OWNER}\n"),
    )
    .unwrap();
    work::Worktree {
        path: path.display().to_string(),
        opened: work::Opened::Herdr2,
    }
}

fn remove(host: &Host, tree: &work::Worktree) -> Result<()> {
    job::remove(
        host,
        tree,
        "/tmp/repo/.git",
        "lane",
        Some(OWNER),
        Some((AgentKind::Claude, Some("t9"))),
        &AtomicBool::new(false),
    )
}

#[test]
fn a_shell_in_the_lane_keeps_its_checkout_and_nothing_is_killed() {
    let dir = tempfile::tempdir().unwrap();
    let tree = lane(dir.path());
    let home = dir.path().join("home");
    let shell = format!(
        r#"{{"terminals":[{{"address":"t3","state":"live","cwd":"{}","argv":["sh"]}}]}}"#,
        tree.path
    );
    let host = host(&home, &shell);
    let removed = remove(&host, &tree);
    assert!(matches!(removed, Err(Error::AgentUncertain)), "{removed:?}");
    assert_eq!(calls(&home), ["connect"]);
    assert!(Path::new(&tree.path).exists());
}

#[test]
fn a_running_lane_agent_is_ended_before_its_checkout_goes() {
    let dir = tempfile::tempdir().unwrap();
    let tree = lane(dir.path());
    let home = dir.path().join("home");
    let agent = format!(
        r#"{{"terminals":[{{"address":"t9","state":"live","cwd":"{}","argv":["claude"],"labels":{{"sheprd.fanout.lane":"lane-a"}},"foreground":{{"name":"claude","argv":["claude"],"pid":9}}}}]}}"#,
        tree.path
    );
    let host = host(&home, &agent);
    remove(&host, &tree).unwrap();
    let calls = calls(&home);
    assert!(
        calls.iter().any(|call| call == "kill --json -- t9"),
        "{calls:?}"
    );
    assert!(!Path::new(&tree.path).exists());
}
