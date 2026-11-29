use super::*;
use crate::work::{
    fanout::checkouts,
    owned_agent::{self, Owner},
};

#[test]
fn creation_receipt_recovers_without_creating_or_removing_someone_elses_checkout() {
    let fixture = Fixture::new();
    let host = fixture.host();
    let repo = fixture.repo.to_str().unwrap();
    let new = NewWorktree {
        branch: "fan-out/lane-a",
        base: "HEAD",
        label: None,
    };
    let tree = checkouts::plan(&host, repo, new.branch, &never()).unwrap();
    assert!(!Path::new(&tree.path).exists());
    assert!(checkouts::verify(&host, &tree, new.branch, "lane-a", &never()).is_err());
    checkouts::create(&host, repo, &tree, &new, "lane-a", &never()).unwrap();
    checkouts::verify(&host, &tree, new.branch, "lane-a", &never()).unwrap();
    assert!(checkouts::create(&host, repo, &tree, &new, "other", &never()).is_err());
    assert!(checkouts::discard(&host, &tree, new.branch, "other", &never()).is_err());
    fs::write(Path::new(&tree.path).join("retained"), "work").unwrap();
    git(Path::new(&tree.path), &["switch", "-c", "unrelated"]);
    assert!(checkouts::discard(&host, &tree, new.branch, "lane-a", &never()).is_err());
    assert!(Path::new(&tree.path).join("retained").exists());
    git(Path::new(&tree.path), &["switch", new.branch]);
    checkouts::discard(&host, &tree, new.branch, "lane-a", &never()).unwrap();
    assert!(!Path::new(&tree.path).exists());
    assert_eq!(
        git(&fixture.repo, &["branch", "--list", new.branch]),
        new.branch
    );
}

#[test]
fn interrupted_creation_without_receipt_never_claims_a_matching_branch() {
    let fixture = Fixture::new();
    let host = fixture.host();
    let repo = fixture.repo.to_str().unwrap();
    let new = NewWorktree {
        branch: "fan-out/lane-a",
        base: "HEAD",
        label: None,
    };
    let tree = checkouts::plan(&host, repo, new.branch, &never()).unwrap();
    git(
        &fixture.repo,
        &["worktree", "add", "-b", new.branch, &tree.path],
    );
    assert!(checkouts::verify(&host, &tree, new.branch, "lane-a", &never()).is_err());
    assert!(checkouts::discard(&host, &tree, new.branch, "lane-a", &never()).is_err());
    assert!(Path::new(&tree.path).exists());
}

#[test]
fn atomic_agent_run_labels_ownership_and_never_types_a_second_start() {
    let fixture = Fixture::new();
    fixture.program("lane-interpreter", "exit 0");
    crate::test_executable::write(
        fixture.home.join(".local/bin/claude"),
        "#!/usr/bin/env lane-interpreter\n",
        0o755,
    )
    .unwrap();
    fixture.program(
        "herdr-core",
        r#"[ "$1" = connect ] || exit 1
PATH=/usr/bin:/bin exec python3 -c '
import json, os, subprocess, sys
request = json.load(sys.stdin)
params = request["params"]
assert request["method"] == "terminal.run" and params["keep"] and params["no_parent"]
assert params["labels"]["sheprd.fanout.lane"] == "lane-a"
assert params["argv"] == [params["labels"]["sheprd.agent.program"]]
subprocess.run(params["argv"], env=dict(os.environ, **params["env"]), check=True)
print(json.dumps({"id": request["id"], "result": {"address": "t9"}}))'
"#,
    );
    let tree = Worktree {
        path: "/work/lane".into(),
        opened: Opened::Herdr2,
    };
    let agent = Agent {
        kind: AgentKind::Claude,
        name: "lane-a",
        model: None,
        prompt: None,
    };
    owned_agent::start(
        &fixture.host(),
        &tree,
        &agent,
        Owner {
            key: "sheprd.fanout.lane",
            value: agent.name,
        },
        &never(),
    )
    .unwrap();
    let calls = fixture.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0], "connect");
    assert!(calls[1].ends_with("/.local/bin/claude"));
}
