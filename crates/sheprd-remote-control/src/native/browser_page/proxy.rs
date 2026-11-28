//! A phone's request to a tab on this computer's loopback, passed to its
//! port as the desktop would have made it. The phone's bearer token and
//! its own origin never reach the page's server.

use crate::control::browser_tabs::TabPage;
use axum::{
    body::Body,
    extract::Request,
    http::{HeaderMap, HeaderName, HeaderValue, StatusCode, Uri, header},
    response::{IntoResponse, Response},
};
use hyper::client::conn::http1;
use hyper_util::rt::TokioIo;
use std::{
    net::{Ipv4Addr, Ipv6Addr, SocketAddr},
    time::Duration,
};

const CONNECT: Duration = Duration::from_secs(5);
/// How long a page's server may take to start answering.
const ANSWER: Duration = Duration::from_secs(60);

/// Headers that describe one connection, never passed on.
const HOP_BY_HOP: [HeaderName; 8] = [
    header::CONNECTION,
    HeaderName::from_static("keep-alive"),
    header::PROXY_AUTHENTICATE,
    header::PROXY_AUTHORIZATION,
    header::TE,
    header::TRAILER,
    header::TRANSFER_ENCODING,
    header::UPGRADE,
];

pub(super) async fn forward(tab: u64, page: &TabPage, port: u16, request: Request) -> Response {
    let TabPage::Web { url } = page else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Ok(url) = url::Url::parse(url) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let (mut parts, body) = request.into_parts();
    let prefix = parts
        .uri
        .path()
        .find("/page")
        .map_or(0, |at| at + "/page".len());
    let path = &parts.uri.path()[prefix..];
    let path = if path.is_empty() { "/" } else { path };
    let target = match parts.uri.query() {
        Some(query) => format!("{path}?{query}"),
        None => path.to_owned(),
    };
    let Ok(uri) = target.parse::<Uri>() else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    parts.uri = uri;
    let host = match url.port() {
        Some(port) => format!("{}:{port}", url.host_str().unwrap_or("localhost")),
        None => url.host_str().unwrap_or("localhost").to_owned(),
    };
    outgoing_headers(&mut parts.headers, &host);
    let sent = parts.headers.remove(PAGE_ORIGIN);
    let sent = sent.as_ref().and_then(|value| value.to_str().ok());
    if let Some(origin) = origin_for_server(sent, tab, &url) {
        parts.headers.insert(header::ORIGIN, origin);
    }
    let Some(stream) = connect(port).await else {
        return (StatusCode::BAD_GATEWAY, "Nothing answers on that port").into_response();
    };
    let request = hyper::Request::from_parts(parts, body);
    let answer = if url.scheme() == "https" {
        let tls = super::loopback_tls::connector()
            .zip(url.host_str().and_then(super::loopback_tls::server_name));
        let Some((connector, name)) = tls else {
            return StatusCode::BAD_GATEWAY.into_response();
        };
        let Ok(Ok(stream)) = tokio::time::timeout(CONNECT, connector.connect(name, stream)).await
        else {
            return (StatusCode::BAD_GATEWAY, "The page's server refused TLS").into_response();
        };
        exchange(stream, request).await
    } else {
        exchange(stream, request).await
    };
    let answer = match answer {
        Ok(answer) => answer,
        Err(status) => return status.into_response(),
    };
    let (mut parts, body) = answer.into_parts();
    for name in &HOP_BY_HOP {
        parts.headers.remove(name);
    }
    if let Some(location) = parts.headers.get(header::LOCATION).cloned()
        && let Some(relative) = location
            .to_str()
            .ok()
            .and_then(|location| same_server(location, &url))
        && let Ok(value) = HeaderValue::from_str(&relative)
    {
        parts.headers.insert(header::LOCATION, value);
    }
    Response::from_parts(parts, Body::new(body))
}

/// One request over a fresh connection to the page's server.
async fn exchange<T>(
    io: T,
    request: hyper::Request<Body>,
) -> Result<hyper::Response<hyper::body::Incoming>, StatusCode>
where
    T: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send + 'static,
{
    let (mut sender, connection) = http1::handshake(TokioIo::new(io))
        .await
        .map_err(|_| StatusCode::BAD_GATEWAY)?;
    tokio::spawn(connection);
    match tokio::time::timeout(ANSWER, sender.send_request(request)).await {
        Ok(Ok(answer)) => Ok(answer),
        Ok(Err(_)) => Err(StatusCode::BAD_GATEWAY),
        Err(_) => Err(StatusCode::GATEWAY_TIMEOUT),
    }
}

/// The origin WebKit gave the page's request, which the phone sends as
/// this header: its own `Origin` would name no origin of this daemon's.
pub(super) const PAGE_ORIGIN: &str = "x-sheprd-page-origin";

/// The `Origin` the page's server sees: its own page's for a request from
/// the tab itself (`sheprd-tab://tab-<hex of the id>`), anything else as
/// sent so the server can refuse a cross-site write, and none when none
/// was sent.
pub(super) fn origin_for_server(
    sent: Option<&str>,
    tab: u64,
    page: &url::Url,
) -> Option<HeaderValue> {
    let sent = sent?;
    let own = format!(
        "sheprd-tab://tab-{}",
        tab.to_string()
            .bytes()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>()
    );
    if sent.eq_ignore_ascii_case(&own) {
        HeaderValue::from_str(&page.origin().ascii_serialization()).ok()
    } else {
        HeaderValue::from_str(sent).ok()
    }
}

/// Takes out what belongs to the phone's connection to this daemon, and
/// names the page's own host, as dev servers check it.
pub(super) fn outgoing_headers(headers: &mut HeaderMap, host: &str) {
    for name in &HOP_BY_HOP {
        headers.remove(name);
    }
    for name in [
        header::AUTHORIZATION,
        header::COOKIE,
        header::ORIGIN,
        header::REFERER,
        header::HOST,
    ] {
        headers.remove(name);
    }
    if let Ok(host) = HeaderValue::from_str(host) {
        headers.insert(header::HOST, host);
    }
}

/// A redirect to the page's own server, as a path the phone asks this
/// daemon for under the same tab.
pub(super) fn same_server(location: &str, page: &url::Url) -> Option<String> {
    let target = url::Url::parse(location).ok()?;
    let same = target.host_str() == page.host_str()
        && target.port_or_known_default() == page.port_or_known_default();
    same.then(|| with_query_and_fragment(&target))
}

/// The port on IPv4 loopback, else IPv6's, as `localhost` names both.
async fn connect(port: u16) -> Option<tokio::net::TcpStream> {
    for address in [
        SocketAddr::from((Ipv4Addr::LOCALHOST, port)),
        SocketAddr::from((Ipv6Addr::LOCALHOST, port)),
    ] {
        if let Ok(Ok(stream)) =
            tokio::time::timeout(CONNECT, tokio::net::TcpStream::connect(address)).await
        {
            return Some(stream);
        }
    }
    None
}

/// The path of `url`, with its query and fragment: what the phone asks for
/// under the tab, where the fragment stays in its own address.
pub(crate) fn with_query_and_fragment(url: &url::Url) -> String {
    let mut target = url.path().to_owned();
    if let Some(query) = url.query() {
        target.push('?');
        target.push_str(query);
    }
    if let Some(fragment) = url.fragment() {
        target.push('#');
        target.push_str(fragment);
    }
    target
}
