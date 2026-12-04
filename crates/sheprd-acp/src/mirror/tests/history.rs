use super::*;
use sheprd_chat_protocol::HistoryPage;

fn page(lines: &[&str], live: bool) -> Transcript {
    Transcript {
        history: Some(HistoryPage {
            older: None,
            newer: None,
            is_live: live,
        }),
        ..transcript(lines)
    }
}

#[test]
fn historical_clients_stay_frozen_while_other_clients_stream_then_latest_resumes() {
    let mut mirror = Mirror::new(page(&["one"], true), None);
    let (older_out, older) = bounded(16);
    let (live_out, live) = bounded(16);
    for (conn, outbox) in [(ConnId(1), older_out), (ConnId(2), live_out)] {
        mirror.input(Input::Attach(Attach {
            conn,
            outbox,
            local: false,
            since: None,
        }));
    }
    older.try_iter().for_each(drop);
    live.try_iter().for_each(drop);
    let id = CommandId::random();
    mirror.history(ConnId(1), id, Ok(page(&["past"], false)));
    assert!(
        matches!(older.recv().unwrap(), ServerMessage::Snapshot { transcript, .. } if !transcript.history.as_ref().unwrap().is_live)
    );
    assert_eq!(
        older.recv().unwrap(),
        ServerMessage::Ack { id, rejected: None }
    );
    mirror.update(page(&["one", "two"], true));
    assert!(older.try_recv().is_err());
    assert!(matches!(
        live.recv().unwrap(),
        ServerMessage::Change {
            change: Change::Push { .. },
            ..
        }
    ));
    mirror.history(ConnId(1), id, Ok(page(&["one", "two"], true)));
    assert!(
        matches!(older.recv().unwrap(), ServerMessage::Snapshot { transcript, .. } if transcript.history.as_ref().unwrap().is_live)
    );
    assert_eq!(
        older.recv().unwrap(),
        ServerMessage::Ack { id, rejected: None }
    );
    mirror.update(page(&["one", "two", "three"], true));
    assert!(matches!(
        older.recv().unwrap(),
        ServerMessage::Change {
            change: Change::Push { .. },
            ..
        }
    ));
}

#[test]
fn stale_history_is_refused_without_resetting_the_current_view() {
    let mut mirror = Mirror::new(page(&["one"], true), None);
    let (outbox, queue) = bounded(8);
    mirror.input(Input::Attach(Attach {
        conn: ConnId(1),
        outbox,
        local: false,
        since: None,
    }));
    queue.try_iter().for_each(drop);
    let id = CommandId::random();
    mirror.history(ConnId(1), id, Err(Error::StaleHistory));
    assert_eq!(
        queue.recv().unwrap(),
        ServerMessage::Ack {
            id,
            rejected: Some(Rejection::NotReady)
        }
    );
    assert!(queue.try_recv().is_err());
}
