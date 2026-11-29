//! Exercise the recording agent over the same stdio connection as a chat.
#![allow(clippy::unwrap_used)]
use std::process::Command;

fn binary() -> Command {
    sheprd_client::new_command(env!("CARGO_BIN_EXE_sheprd-acp"))
}

#[test]
fn mockup_availability_matches_the_test_feature() {
    let help = binary().arg("--help").output().unwrap();
    assert_eq!(
        String::from_utf8(help.stdout)
            .unwrap()
            .contains("sheprd-acp mockup FILE"),
        cfg!(feature = "integration-test")
    );
    #[cfg(not(feature = "integration-test"))]
    for command in ["mockup", "mockup-serve"] {
        let result = binary().args([command, "example.json"]).output().unwrap();
        assert!(
            String::from_utf8(result.stderr)
                .unwrap()
                .contains("unknown agent")
        );
    }
}

#[cfg(feature = "integration-test")]
mod playback {
    use super::*;
    use serde_json::{Value, json};
    use std::{
        io::{BufRead, BufReader, Write},
        process::Stdio,
        time::{Duration, Instant},
    };

    #[test]
    fn invalid_script_fails_before_opening_a_chat() {
        for fixture in [r#"{"tokens_per_second":0,"replies":{"hi":"hello"}}"#, "{"] {
            let mut file = tempfile::NamedTempFile::new().unwrap();
            file.write_all(fixture.as_bytes()).unwrap();
            let result = binary().arg("mockup").arg(file.path()).output().unwrap();
            assert!(!result.status.success());
            assert!(
                String::from_utf8(result.stderr)
                    .unwrap()
                    .contains("reading")
            );
        }
    }

    #[test]
    fn streams_cancels_and_accepts_another_prompt() {
        let mut fixture = tempfile::NamedTempFile::new().unwrap();
        let text = "Hi 🐝\n**hello**";
        write!(
            fixture,
            "{}",
            json!({"tokens_per_second":40,"replies":{
                "short":text, "long":"1234".repeat(1000)
            }})
        )
        .unwrap();
        let mut child = binary()
            .arg("mockup-serve")
            .arg(fixture.path())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut stdin = child.stdin.take().unwrap();
        let stdout = child.stdout.take().unwrap();
        let (sender, receiver) = crossbeam_channel::unbounded();
        let reader = std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                sender
                    .send(serde_json::from_str::<Value>(&line.unwrap()).unwrap())
                    .unwrap();
            }
        });
        let read = || receiver.recv_timeout(Duration::from_secs(5)).unwrap();
        let mut send = |id: Option<u32>, method, params: Value| {
            let mut msg = json!({"jsonrpc":"2.0","method":method,"params":params});
            if let Some(id) = id {
                msg["id"] = id.into();
            }
            writeln!(stdin, "{msg}").unwrap();
        };
        send(Some(1), "initialize", json!({"protocolVersion":1}));
        assert_eq!(read()["result"]["protocolVersion"], 1);
        send(Some(2), "session/new", json!({}));
        let session = read()["result"]["sessionId"].clone();
        let prompt = |text| {
            json!({"sessionId":session,"prompt":[
                {"type":"text","text":"Sheprd device context"},
                {"type":"text","text":text}
            ]})
        };
        send(Some(3), "session/prompt", prompt("long"));
        assert_eq!(read()["params"]["update"]["content"]["text"], "1234");
        send(None, "session/cancel", json!({"sessionId":session}));
        loop {
            let message = read();
            if message.get("id").is_some() {
                assert_eq!(message["id"], 3);
                assert_eq!(message["result"]["stopReason"], "cancelled");
                break;
            }
        }
        send(Some(4), "session/prompt", prompt("unknown"));
        assert_eq!(read()["error"]["code"], -32602);
        let start = Instant::now();
        send(Some(5), "session/prompt", prompt("short"));
        let mut chunks = Vec::new();
        loop {
            let message = read();
            if message.get("id").is_some() {
                assert_eq!(message["id"], 5);
                assert_eq!(message["result"]["stopReason"], "end_turn");
                break;
            }
            assert_eq!(message["params"]["sessionId"], session);
            chunks.push(
                message["params"]["update"]["content"]["text"]
                    .as_str()
                    .unwrap()
                    .to_owned(),
            );
        }
        assert_eq!(chunks.concat(), text);
        assert_eq!(chunks.len(), text.chars().count().div_ceil(4));
        assert!(start.elapsed() >= Duration::from_millis(25 * chunks.len() as u64));
        drop(stdin);
        assert!(child.wait().unwrap().success());
        reader.join().unwrap();
    }
}
