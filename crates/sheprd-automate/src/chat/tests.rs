use super::*;
use sheprd_chat_protocol::{PullRequest, PullRequestAction, Transcript};
use std::{
    os::unix::net::UnixStream,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

fn spawn_mock_chat(
    initial_status: Status,
    complete_turn: bool,
    prs: Vec<u64>,
) -> (UnixStream, thread::JoinHandle<Vec<String>>) {
    let (client, mut server) = UnixStream::pair().unwrap();
    let handle = thread::spawn(move || {
        let mut received = Vec::new();
        let hello: ClientMessage = read_frame(&mut server).unwrap().unwrap();
        assert!(matches!(hello, ClientMessage::Hello { .. }));
        write_frame(
            &mut server,
            &ServerMessage::Welcome {
                agent: "claude".into(),
                pane: Some("p1".into()),
                version: VERSION,
            },
        )
        .unwrap();
        let mut transcript = Transcript::new("Claude");
        transcript.status = initial_status;
        transcript.pull_requests = prs
            .into_iter()
            .filter_map(|number| {
                PullRequest::new("org/app", number, vec![PullRequestAction::Pushed])
            })
            .collect();
        let cursor = sheprd_chat_protocol::Cursor::new_epoch();
        write_frame(
            &mut server,
            &ServerMessage::Snapshot {
                cursor,
                transcript: Box::new(transcript),
            },
        )
        .unwrap();
        if let Ok(Some(ClientMessage::Command {
            id,
            command: Command::Prompt { text, .. },
        })) = read_frame(&mut server)
        {
            received.push(text);
            write_frame(&mut server, &ServerMessage::Ack { id, rejected: None }).unwrap();
            if complete_turn {
                write_frame(
                    &mut server,
                    &ServerMessage::Change {
                        cursor,
                        change: Change::Status {
                            status: Status::Working,
                        },
                    },
                )
                .unwrap();
                write_frame(
                    &mut server,
                    &ServerMessage::Change {
                        cursor,
                        change: Change::Status {
                            status: Status::Idle,
                        },
                    },
                )
                .unwrap();
            }
        }
        received
    });
    (client, handle)
}

#[test]
fn inspect_reads_status_and_tracked_pull_requests() {
    let (client, handle) = spawn_mock_chat(Status::Idle, false, vec![42, 99]);
    let stop = Arc::new(AtomicBool::new(false));
    let until = Until {
        deadline: Instant::now() + Duration::from_secs(5),
        stop: &stop,
    };
    let (stream, state) = handshake_stream(client, "test", until).unwrap();
    drop(stream);
    assert!(state.is_idle());
    assert_eq!(state.pull_requests, vec![42, 99]);
    let _ = handle.join();
}

#[test]
fn send_prompt_respects_idle_only_and_waits_for_turn_completion() {
    let stop = Arc::new(AtomicBool::new(false));
    let until = Until {
        deadline: Instant::now() + Duration::from_secs(5),
        stop: &stop,
    };

    let (busy_client, busy_handle) = spawn_mock_chat(Status::Working, false, vec![]);
    let (busy_stream, busy_state) = handshake_stream(busy_client, "busy", until).unwrap();
    let err =
        send_prompt_over(busy_stream, busy_state, "busy", "hi", true, false, until).unwrap_err();
    assert!(matches!(err, Error::Busy), "{err:?}");
    let _ = busy_handle.join();

    let (idle_client, idle_handle) = spawn_mock_chat(Status::Idle, true, vec![7]);
    let (idle_stream, idle_state) = handshake_stream(idle_client, "idle", until).unwrap();
    send_prompt_over(
        idle_stream,
        idle_state,
        "idle",
        "Make greptile 5/5",
        true,
        true,
        until,
    )
    .unwrap();
    let prompts = idle_handle.join().unwrap();
    assert_eq!(prompts, vec!["Make greptile 5/5"]);
    assert!(!stop.load(Ordering::Relaxed));
}
