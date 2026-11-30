use super::*;
use serde_json::Value;
use std::io::{BufRead, BufReader, Write};

#[test]
fn socket_for_client_strips_client_suffix() {
    assert_eq!(
        socket_for_client(Path::new("/home/me/.config/herdr/herdr-client.sock")),
        Some(PathBuf::from("/home/me/.config/herdr/herdr.sock"))
    );
    assert_eq!(
        socket_for_client(Path::new("/tmp/custom-client.sock")),
        Some(PathBuf::from("/tmp/custom.sock"))
    );
    assert_eq!(socket_for_client(Path::new("/tmp/-client.sock")), None);
    assert_eq!(socket_for_client(Path::new("/tmp/herdr.sock")), None);
}

#[test]
fn send_pane_line_on_writes_pane_send_input_with_enter() {
    let (mut client, mut server) = Stream::pair().unwrap();
    let handle = std::thread::spawn(move || {
        let mut line = String::new();
        BufReader::new(&mut server).read_line(&mut line).unwrap();
        let request: Value = serde_json::from_str(&line).unwrap();
        server
            .write_all(br#"{"id":"sheprd","result":{"type":"ok"}}"#)
            .unwrap();
        server.write_all(b"\n").unwrap();
        server.flush().unwrap();
        request
    });
    send_pane_line_on(&mut client, "w1:p9", " sh -c 'exec \"$HERDR_ACP\" codex'").unwrap();
    let request = handle.join().unwrap();
    assert_eq!(request["method"], "pane.send_input");
    assert_eq!(request["params"]["pane_id"], "w1:p9");
    assert_eq!(
        request["params"]["text"],
        " sh -c 'exec \"$HERDR_ACP\" codex'"
    );
    assert_eq!(request["params"]["keys"], json!(["Enter"]));
}

#[test]
fn send_pane_line_on_surfaces_endpoint_error_and_redacts_controls() {
    let (mut client, mut server) = Stream::pair().unwrap();
    let handle = std::thread::spawn(move || {
        let mut line = String::new();
        BufReader::new(&mut server).read_line(&mut line).unwrap();
        server
            .write_all(
                br#"{"id":"sheprd","error":{"code":"pane_not_found","message":"missing\u001b[31m pane"}}"#,
            )
            .unwrap();
        server.write_all(b"\n").unwrap();
        server.flush().unwrap();
    });
    let error = send_pane_line_on(&mut client, "w1:p99", "echo hi").unwrap_err();
    handle.join().unwrap();
    assert!(matches!(
        error,
        Error::Endpoint {
            code: EndpointErrorCode::PaneNotFound,
            ref message,
        } if message == "missing[31m pane"
    ));
}

#[test]
fn send_pane_line_on_rejects_closed_missing_result_and_oversized_replies() {
    let (mut client, server) = Stream::pair().unwrap();
    drop(server);
    assert!(matches!(
        send_pane_line_on(&mut client, "w1:p1", "echo hi"),
        Err(Error::SocketClosed | Error::Io(_))
    ));

    let (mut client, mut server) = Stream::pair().unwrap();
    let handle = std::thread::spawn(move || {
        let mut line = String::new();
        BufReader::new(&mut server).read_line(&mut line).unwrap();
        server.write_all(br#"{"id":"sheprd"}"#).unwrap();
        server.write_all(b"\n").unwrap();
        server.flush().unwrap();
    });
    assert!(matches!(
        send_pane_line_on(&mut client, "w1:p1", "echo hi"),
        Err(Error::ResponseMissingResult)
    ));
    handle.join().unwrap();

    let (mut client, mut server) = Stream::pair().unwrap();
    let handle = std::thread::spawn(move || {
        let mut line = String::new();
        BufReader::new(&mut server).read_line(&mut line).unwrap();
        let big = "x".repeat(MAX_ANSWER_BYTES as usize + 16);
        let _ = server.write_all(big.as_bytes());
        let _ = server.flush();
    });
    assert!(matches!(
        send_pane_line_on(&mut client, "w1:p1", "echo hi"),
        Err(Error::ResponseLimit)
    ));
    handle.join().unwrap();
}

#[test]
fn ssh_target_returns_no_local_socket() {
    let target = ConnectTarget::Ssh {
        target: "host".into(),
        session: "default".into(),
    };
    assert!(matches!(
        send_pane_line(&target, "w1:p1", "echo hi"),
        Err(Error::NoLocalSocket)
    ));
}

#[cfg(unix)]
#[test]
fn send_pane_line_reaches_sibling_api_socket_for_socket_target() {
    use std::os::unix::net::UnixListener;

    let dir = tempfile::Builder::new()
        .prefix("ha")
        .tempdir_in("/tmp")
        .unwrap();
    let api_path = dir.path().join("herdr.sock");
    let client_path = dir.path().join("herdr-client.sock");
    let listener = UnixListener::bind(&api_path).unwrap();
    let handle = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut line = String::new();
        BufReader::new(&mut stream).read_line(&mut line).unwrap();
        let request: Value = serde_json::from_str(&line).unwrap();
        stream
            .write_all(br#"{"id":"sheprd","result":{"type":"ok"}}"#)
            .unwrap();
        stream.write_all(b"\n").unwrap();
        stream.flush().unwrap();
        request
    });
    let target = ConnectTarget::Socket(client_path);
    send_pane_line(&target, "w2:p4", "echo bg").unwrap();
    let request = handle.join().unwrap();
    assert_eq!(request["method"], "pane.send_input");
    assert_eq!(request["params"]["pane_id"], "w2:p4");
    assert_eq!(request["params"]["text"], "echo bg");
    assert_eq!(request["params"]["keys"], json!(["Enter"]));
}

#[cfg(unix)]
#[test]
fn send_pane_line_verified_aborts_before_writing_when_verify_fails() {
    use std::io::Read;
    use std::os::unix::net::UnixListener;

    let dir = tempfile::Builder::new()
        .prefix("hv")
        .tempdir_in("/tmp")
        .unwrap();
    let api_path = dir.path().join("herdr.sock");
    let client_path = dir.path().join("herdr-client.sock");
    let listener = UnixListener::bind(&api_path).unwrap();
    let handle = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut received = Vec::new();
        stream.read_to_end(&mut received).unwrap();
        received
    });
    let target = ConnectTarget::Socket(client_path);
    let error = send_pane_line_verified(&target, "w2:p4", "echo bg", |_| Err(Error::CommandBoot))
        .unwrap_err();
    assert!(matches!(error, Error::CommandBoot));
    assert!(
        handle.join().unwrap().is_empty(),
        "no bytes may be written once verify rejects the connected peer"
    );
}

#[test]
fn pane_terminal_id_on_reads_terminal_id_and_envelope_parser_extracts_it() {
    let (mut client, mut server) = Stream::pair().unwrap();
    let handle = std::thread::spawn(move || {
        let mut line = String::new();
        BufReader::new(&mut server).read_line(&mut line).unwrap();
        let request: Value = serde_json::from_str(&line).unwrap();
        server
            .write_all(
                br#"{"id":"sheprd","result":{"type":"pane_info","pane":{"pane_id":"w1:p9","terminal_id":"term_abc"}}}"#,
            )
            .unwrap();
        server.write_all(b"\n").unwrap();
        server.flush().unwrap();
        request
    });
    let terminal_id = pane_terminal_id_on(&mut client, "w1:p9").unwrap();
    let request = handle.join().unwrap();
    assert_eq!(request["method"], "pane.get");
    assert_eq!(request["params"]["pane_id"], "w1:p9");
    assert_eq!(terminal_id.as_deref(), Some("term_abc"));

    // Untrusted pane title mentioning terminal_id never spoofs the JSON field.
    let parsed = parse_pane_terminal_id_envelope(
        r#"{"id":"cli","result":{"type":"pane_info","pane":{"pane_id":"w1:p9","terminal_id":"term_real","title":"\"terminal_id\":\"term_fake\""}}}"#,
    )
    .unwrap();
    assert_eq!(parsed.as_deref(), Some("term_real"));
}
