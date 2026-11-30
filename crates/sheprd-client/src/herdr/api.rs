//! Direct requests to Herdr 1's public JSON API socket (`herdr.sock`).
//!
//! Herdr's client-shell lane (`ClientShellPaneInput`) drops input for any pane
//! the client is not currently viewing, and `ClientShellEndpointRequest` does
//! not advertise `pane.send_input`, `pane.send_text`, or `pane.send_keys`.
//! Herdr's public API socket accepts `pane.send_input` for any pane without
//! view-gating, focusing, or resizing it.

use crate::{ConnectTarget, Error, Result, Stream, scrollback::EndpointErrorCode};
use serde::Deserialize;
use serde_json::json;
use std::{
    io::{BufRead, BufReader, ErrorKind, Read, Write},
    path::{Path, PathBuf},
    time::Duration,
};

/// How long a single API request waits for Herdr's answer.
const TIMEOUT: Duration = Duration::from_secs(15);
/// Maximum answer size read from the public API socket for a status reply.
const MAX_ANSWER_BYTES: u64 = 64 * 1024;
/// Maximum display length kept from an endpoint error message.
const MAX_ERROR_CHARS: usize = 200;

/// Herdr's public API socket beside its client socket: `herdr.sock` beside
/// `herdr-client.sock`, `X.sock` beside `X-client.sock`.
pub fn socket_for_client(client: &Path) -> Option<PathBuf> {
    let name = client.file_name()?.to_str()?;
    let stem = name.strip_suffix("-client.sock")?;
    (!stem.is_empty()).then(|| client.with_file_name(format!("{stem}.sock")))
}

/// Sends `line` followed by Enter to `pane_id` through Herdr's public API
/// socket (`pane.send_input`), without requiring the pane to be viewed or
/// changing focus.
///
/// Supports local, named-session, explicit-socket (with a `-client.sock`
/// sibling), and WSL targets. SSH and cloud targets return
/// [`Error::NoLocalSocket`] and must use a remote `herdr pane run` command.
/// Blocking: run off the UI thread.
pub fn send_pane_line(target: &ConnectTarget, pane_id: &str, line: &str) -> Result<()> {
    send_pane_input(target, pane_id, line, &["Enter"])
}

/// [`send_pane_line`], invoking `verify` on the connected stream immediately
/// before writing any bytes so callers can verify the peer still matches the
/// expected daemon boot or process. Blocking: run off the UI thread.
pub fn send_pane_line_verified(
    target: &ConnectTarget,
    pane_id: &str,
    line: &str,
    verify: impl FnOnce(&Stream) -> Result<()>,
) -> Result<()> {
    send_pane_input_verified(target, pane_id, line, &["Enter"], verify)
}

/// Sends `line` followed by Enter to `pane_id` over the explicit public API
/// socket at `api_socket`. Blocking: run off the UI thread.
pub fn send_pane_line_at(api_socket: &Path, pane_id: &str, line: &str) -> Result<()> {
    let mut stream = Stream::connect(api_socket)?;
    send_pane_input_on(&mut stream, pane_id, line, &["Enter"])
}

/// Sends `text` and `keys` to `pane_id` through Herdr's public API
/// (`pane.send_input`). Blocking: run off the UI thread.
pub fn send_pane_input(
    target: &ConnectTarget,
    pane_id: &str,
    text: &str,
    keys: &[&str],
) -> Result<()> {
    send_pane_input_verified(target, pane_id, text, keys, |_| Ok(()))
}

fn send_pane_input_verified(
    target: &ConnectTarget,
    pane_id: &str,
    text: &str,
    keys: &[&str],
    verify: impl FnOnce(&Stream) -> Result<()>,
) -> Result<()> {
    if let ConnectTarget::Wsl { distro, session } = target {
        let mut bridge = crate::wsl_api_bridge(distro, session)?;
        verify(bridge.stream_mut())?;
        return send_pane_input_on(bridge.stream_mut(), pane_id, text, keys);
    }
    let client_socket = target.socket_path()?;
    let api_socket = socket_for_client(&client_socket).ok_or(Error::NoLocalSocket)?;
    let mut stream = Stream::connect(&api_socket)?;
    verify(&stream)?;
    send_pane_input_on(&mut stream, pane_id, text, keys)
}

/// Sends `line` followed by Enter to `pane_id` over an already-connected
/// public API stream. Blocking: run off the UI thread.
pub fn send_pane_line_on(stream: &mut Stream, pane_id: &str, line: &str) -> Result<()> {
    send_pane_input_on(stream, pane_id, line, &["Enter"])
}

/// Reads `pane_id`'s current `terminal_id` through Herdr's public API
/// (`pane.get`). Herdr allocates a fresh `terminal_id` for every pane after a
/// daemon restart, so callers on remote or non-PID-verified targets can verify
/// the pane still belongs to the original daemon boot before sending input.
/// Blocking: run off the UI thread.
pub fn pane_terminal_id(target: &ConnectTarget, pane_id: &str) -> Result<Option<String>> {
    if let ConnectTarget::Wsl { distro, session } = target {
        let mut bridge = crate::wsl_api_bridge(distro, session)?;
        return pane_terminal_id_on(bridge.stream_mut(), pane_id);
    }
    let client_socket = target.socket_path()?;
    let api_socket = socket_for_client(&client_socket).ok_or(Error::NoLocalSocket)?;
    let mut stream = Stream::connect(&api_socket)?;
    pane_terminal_id_on(&mut stream, pane_id)
}

/// Reads `pane_id`'s `terminal_id` over an already-connected public API
/// stream (`pane.get`). Blocking: run off the UI thread.
pub fn pane_terminal_id_on(stream: &mut Stream, pane_id: &str) -> Result<Option<String>> {
    let request = json!({
        "id": "sheprd",
        "method": "pane.get",
        "params": {
            "pane_id": pane_id,
        },
    });
    let result = exchange_json(stream, &request)?;
    Ok(parse_pane_terminal_id_result(&result))
}

/// Extracts `pane.terminal_id` from a `pane.get` JSON response envelope (such
/// as `herdr pane get <pane>` stdout).
pub fn parse_pane_terminal_id_envelope(json_text: &str) -> Result<Option<String>> {
    let result = parse_result_envelope(json_text)?;
    Ok(parse_pane_terminal_id_result(&result))
}

fn parse_pane_terminal_id_result(result: &serde_json::Value) -> Option<String> {
    result
        .get("pane")
        .and_then(|pane| pane.get("terminal_id"))
        .and_then(serde_json::Value::as_str)
        .filter(|id| !id.is_empty())
        .map(str::to_owned)
}

/// Sends `text` and `keys` to `pane_id` over an already-connected public API
/// stream. Blocking: run off the UI thread.
pub fn send_pane_input_on(
    stream: &mut Stream,
    pane_id: &str,
    text: &str,
    keys: &[&str],
) -> Result<()> {
    let request = json!({
        "id": "sheprd",
        "method": "pane.send_input",
        "params": {
            "pane_id": pane_id,
            "text": text,
            "keys": keys,
        },
    });
    exchange_json(stream, &request).map(|_| ())
}

fn exchange_json(stream: &mut Stream, request: &serde_json::Value) -> Result<serde_json::Value> {
    stream.set_read_timeout(Some(TIMEOUT))?;
    stream.set_write_timeout(Some(TIMEOUT))?;
    let mut line = request.to_string();
    line.push('\n');
    stream
        .write_all(line.as_bytes())
        .and_then(|()| stream.flush())
        .map_err(map_io)?;
    let mut answer = String::new();
    let read = BufReader::new(stream.take(MAX_ANSWER_BYTES))
        .read_line(&mut answer)
        .map_err(map_io)?;
    if read == 0 {
        return Err(Error::SocketClosed);
    }
    if !answer.ends_with('\n') && answer.len() as u64 >= MAX_ANSWER_BYTES {
        return Err(Error::ResponseLimit);
    }
    parse_result_envelope(&answer)
}

fn map_io(error: std::io::Error) -> Error {
    match error.kind() {
        ErrorKind::WouldBlock | ErrorKind::TimedOut => Error::RequestTimeout,
        _ => Error::Io(error),
    }
}

#[derive(Deserialize)]
struct ErrorBody {
    code: String,
    message: String,
}

#[derive(Deserialize)]
struct Envelope {
    #[serde(default)]
    result: Option<serde_json::Value>,
    #[serde(default)]
    error: Option<ErrorBody>,
}

fn parse_result_envelope(line: &str) -> Result<serde_json::Value> {
    let envelope: Envelope = serde_json::from_str(line).map_err(Error::ResponseSchema)?;
    if let Some(ErrorBody { code, message }) = envelope.error {
        let message: String = message
            .chars()
            .filter(|ch| !ch.is_control())
            .take(MAX_ERROR_CHARS)
            .collect();
        return Err(Error::Endpoint {
            code: EndpointErrorCode::from(code),
            message,
        });
    }
    envelope.result.ok_or(Error::ResponseMissingResult)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests;
