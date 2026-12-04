//! Exercise the real host probe against descriptors held by this test process.

#![cfg(target_os = "linux")]

use super::*;
use crate::chat::existing::ownership as evidence;
use std::{
    fs,
    io::{BufRead, Read, Write},
    path::Path,
    process::{Child, Stdio},
    time::{Duration, Instant},
};

const CHILD_DIRECTORY: &str = "HERDR_TEST_PICKER_OWNER_DIRECTORY";
const TEST_NAME: &str =
    "chat::existing::tests::ownership::picker_ownership_flows_through_the_batched_host_probe";

fn hold_descriptors(directory: &Path) {
    let id = fs::read_to_string(directory.join("owner-id")).unwrap();
    let lock = fs::File::create(directory.join(format!("thread-writer-locks/{id}.lock"))).unwrap();
    lock.try_lock().unwrap();
    let mut rollout =
        fs::File::create(directory.join(format!("sessions/2026/10/28/rollout-date-{id}.jsonl")))
            .unwrap();
    writeln!(
        rollout,
        "{}",
        serde_json::json!({"type":"session_meta","payload":{
            "id":id,"source":"cli","parent_thread_id":null
        }})
    )
    .unwrap();
    println!("owner-ready");
    std::io::stdout().flush().unwrap();
    std::io::stdin().read_exact(&mut [0]).unwrap();
    lock.unlock().unwrap();
    println!("owner-unlocked");
    std::io::stdout().flush().unwrap();
    std::io::stdin().read_to_end(&mut Vec::new()).unwrap();
}

struct Owner(Child, mpsc::Receiver<String>);

impl Owner {
    fn start(directory: &Path) -> Self {
        let mut child = sheprd_client::new_command(std::env::current_exe().unwrap())
            .args(["--exact", TEST_NAME, "--nocapture", "--test-threads=1"])
            .env(CHILD_DIRECTORY, directory)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let stdout = child.stdout.take().unwrap();
        let (sender, receiver) = mpsc::sync_channel(2);
        std::thread::spawn(move || {
            for line in std::io::BufReader::new(stdout)
                .lines()
                .map_while(|line| line.ok())
            {
                if let Some(marker) = line
                    .split_whitespace()
                    .find(|word| matches!(*word, "owner-ready" | "owner-unlocked"))
                    && sender.send(marker.to_owned()).is_err()
                {
                    break;
                }
            }
        });
        let owner = Self(child, receiver);
        owner.wait_for("owner-ready");
        owner
    }

    fn wait_for(&self, marker: &str) {
        assert_eq!(
            self.1.recv_timeout(Duration::from_secs(10)).unwrap(),
            marker
        );
    }

    fn unlock(&mut self) {
        self.0.stdin.as_mut().unwrap().write_all(b"u").unwrap();
        self.wait_for("owner-unlocked");
    }
}

impl Drop for Owner {
    fn drop(&mut self) {
        self.0.stdin.take();
        let deadline = Instant::now() + Duration::from_secs(2);
        while Instant::now() < deadline {
            if self.0.try_wait().ok().flatten().is_some() {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn picker_ownership_flows_through_the_batched_host_probe() {
    if let Some(directory) = std::env::var_os(CHILD_DIRECTORY) {
        hold_descriptors(Path::new(&directory));
        return;
    }
    let (temp, host) = host::fixture(false, false);
    let id = uuid::Uuid::new_v4().to_string();
    for name in ["before.json", "after.json"] {
        let path = temp.path().join(name);
        let mut snapshot: serde_json::Value =
            serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        snapshot["result"]["snapshot"]["panes"][0]["agent_session"]["value"] =
            serde_json::json!(id);
        fs::write(path, snapshot.to_string()).unwrap();
    }
    let process = temp.path().join("process.json");
    let mut info: serde_json::Value = serde_json::from_slice(&fs::read(&process).unwrap()).unwrap();
    let directory = temp.path().join(".codex");
    fs::create_dir_all(directory.join("thread-writer-locks")).unwrap();
    fs::create_dir_all(directory.join("sessions/2026/10/28")).unwrap();
    fs::write(directory.join("owner-id"), &id).unwrap();
    // A real agent has its own descriptor table. The parallel test runner
    // opens/closes unrelated descriptors, which deliberately invalidates a
    // fail-closed /proc inventory if an entry vanishes during the scan.
    let mut owner = Owner::start(&directory);
    let pid = owner.0.id();
    info["result"]["process_info"]["shell_pid"] = serde_json::json!(std::process::id());
    info["result"]["process_info"]["foreground_processes"][0]["pid"] = serde_json::json!(pid);

    for selector in [vec!["codex", "resume"], vec!["codex", "resume", "--last"]] {
        info["result"]["process_info"]["foreground_processes"][0]["argv"] =
            serde_json::json!(selector);
        fs::write(&process, info.to_string()).unwrap();
        let bindings =
            inspect_host(&host, &scope(), &["w1:p1".into()], &AtomicBool::new(false)).unwrap();
        assert_eq!(bindings.len(), 1);
        assert_eq!(bindings[0].session_id, id);
    }

    // Capping a proof midway through a record must preserve the next pane's
    // frame, so a large picker session cannot hide an unrelated healthy pane.
    let mut script = STAT_SCRIPT.replace("{pid}", &pid.to_string());
    script.push_str(&evidence::script(pid, 32));
    batch::section(&mut script, "healthy");
    script.push_str("printf '11 12 13\\n'\n");
    batch::finish(&mut script);
    let bytes = batch::query(&host, &script, &AtomicBool::new(false)).unwrap();
    let frames = batch::frames(&bytes, &[pid.to_string(), "healthy".into()]).unwrap();
    assert!(evidence::root(frames[0], pid).is_none());
    assert_eq!(frames[1], "11 12 13\n");

    // Even valid ownership must not excuse an explicit conflicting launch ID.
    info["result"]["process_info"]["foreground_processes"][0]["argv"] =
        serde_json::json!(["codex", "resume", binding().session_id]);
    fs::write(&process, info.to_string()).unwrap();
    assert!(
        inspect_host(&host, &scope(), &["w1:p1".into()], &AtomicBool::new(false))
            .unwrap()
            .is_empty()
    );

    info["result"]["process_info"]["foreground_processes"][0]["argv"] =
        serde_json::json!(["codex", "resume"]);
    fs::write(&process, info.to_string()).unwrap();
    owner.unlock();
    assert!(
        inspect_host(&host, &scope(), &["w1:p1".into()], &AtomicBool::new(false))
            .unwrap()
            .is_empty()
    );
}
