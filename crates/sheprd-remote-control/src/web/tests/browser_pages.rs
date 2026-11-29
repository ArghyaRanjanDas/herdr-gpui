//! A desktop tab's page, as a signed-in phone asks this daemon for it.
use super::*;
use crate::control::{
    Request, Response,
    browser_tabs::{BrowserTab, BrowserTabs, TabPage},
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

fn tabs(pages: Vec<(u64, TabPage)>) -> BrowserTabs {
    BrowserTabs {
        boot_id: "b".into(),
        tabs: pages
            .into_iter()
            .map(|(id, page)| BrowserTab {
                id,
                workspace_id: "w1".into(),
                title: "Mockups".into(),
                page,
            })
            .collect(),
        theme_css: ":root{--hk-bg:#000}".into(),
    }
}

fn signed(path: &str, token: &str) -> HttpRequest<Body> {
    HttpRequest::get(path)
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .body(Body::empty())
        .unwrap()
}

#[tokio::test]
async fn a_file_tab_serves_its_folder_and_nothing_else() {
    // Not `.tmp…`: hidden folders are never served.
    let dir = tempfile::Builder::new().prefix("pages").tempdir().unwrap();
    let pages = dir.path().join("mocks");
    std::fs::create_dir_all(pages.join("img")).unwrap();
    std::fs::write(pages.join("index.html"), "<link href=\"style.css\">").unwrap();
    std::fs::write(pages.join("style.css"), "p{}").unwrap();
    std::fs::write(pages.join("img/a b.svg"), "<svg/>").unwrap();
    std::fs::write(dir.path().join("secret.txt"), "no").unwrap();
    let state = state(dir.path());
    let (stop, _) = tokio::sync::watch::channel(false);
    let page = TabPage::File {
        root: pages.to_str().unwrap().into(),
        entry: "index.html".into(),
    };
    assert_eq!(
        crate::server::answer_for_tests(
            &state,
            &stop,
            Request::BrowserTabs {
                snapshot: tabs(vec![(7, page)])
            }
        ),
        Response::Done
    );
    let (_, token) = signed_in(&state, 4);

    let (status, headers, body) =
        send(&state, signed("/api/v2/browser/7/page/index.html", &token)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers[header::CONTENT_TYPE], "text/html; charset=utf-8");
    assert_eq!(body, "<link href=\"style.css\">");
    assert!(headers.get(header::CONTENT_SECURITY_POLICY).is_none());
    assert!(headers.get(header::X_FRAME_OPTIONS).is_none());

    let (status, _, body) = send(&state, signed("/api/v2/browser/7/page/", &token)).await;
    assert_eq!(
        (status, body.as_str()),
        (StatusCode::OK, "<link href=\"style.css\">")
    );
    let (status, headers, _) = send(
        &state,
        signed("/api/v2/browser/7/page/img/a%20b.svg", &token),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers[header::CONTENT_TYPE], "image/svg+xml");
    let (status, _, body) = send(
        &state,
        signed("/api/v2/browser/7/page/.herdr/theme.css", &token),
    )
    .await;
    assert_eq!(
        (status, body.as_str()),
        (StatusCode::OK, ":root{--hk-bg:#000}")
    );

    for refused in [
        "/api/v2/browser/7/page/..%2Fsecret.txt",
        "/api/v2/browser/7/page/%2e%2e/secret.txt",
        "/api/v2/browser/8/page/index.html",
    ] {
        let (status, _, _) = send(&state, signed(refused, &token)).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{refused}");
    }
    let (status, _, _) = send(&state, get("/api/v2/browser/7/page/index.html")).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn a_loopback_tab_passes_requests_to_its_port_without_the_token() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        let mut seen = Vec::new();
        let mut buffer = [0; 4096];
        while !seen.windows(4).any(|w| w == b"\r\n\r\n") {
            let read = stream.read(&mut buffer).await.unwrap();
            seen.extend_from_slice(&buffer[..read]);
        }
        let body = "hello";
        let answer = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        stream.write_all(answer.as_bytes()).await.unwrap();
        String::from_utf8(seen).unwrap()
    });
    let dir = tempfile::tempdir().unwrap();
    let state = state(dir.path());
    let (stop, _) = tokio::sync::watch::channel(false);
    let page = TabPage::Web {
        url: format!("http://localhost:{port}/app"),
    };
    crate::server::answer_for_tests(
        &state,
        &stop,
        Request::BrowserTabs {
            snapshot: tabs(vec![(9, page)]),
        },
    );
    let (_, token) = signed_in(&state, 5);
    // "9" is 0x39: the tab's own page writes.
    let request = HttpRequest::post("/api/v2/browser/9/page/app?x=1")
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .header("x-sheprd-page-origin", "sheprd-tab://tab-39")
        .body(Body::empty())
        .unwrap();
    let (status, _, body) = send(&state, request).await;
    assert_eq!((status, body.as_str()), (StatusCode::OK, "hello"));
    let seen = server.await.unwrap();
    assert!(seen.starts_with("POST /app?x=1 HTTP/1.1\r\n"), "{seen}");
    // A write carries the page's own origin, never the phone's.
    assert!(
        seen.to_ascii_lowercase()
            .contains(&format!("origin: http://localhost:{port}"))
    );
    assert!(
        seen.to_ascii_lowercase()
            .contains(&format!("host: localhost:{port}"))
    );
    assert!(!seen.contains(&token));
    assert!(!seen.to_ascii_lowercase().contains("authorization"));
}

#[tokio::test]
async fn a_public_tab_is_not_passed_anywhere() {
    let dir = tempfile::tempdir().unwrap();
    let state = state(dir.path());
    let (stop, _) = tokio::sync::watch::channel(false);
    let page = TabPage::Web {
        url: "https://example.com/".into(),
    };
    crate::server::answer_for_tests(
        &state,
        &stop,
        Request::BrowserTabs {
            snapshot: tabs(vec![(3, page)]),
        },
    );
    let (_, token) = signed_in(&state, 6);
    let (status, _, _) = send(&state, signed("/api/v2/browser/3/page/", &token)).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn a_local_https_tab_is_reached_over_tls() {
    use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
    let own = rcgen::generate_simple_self_signed(vec!["localhost".to_owned()]).unwrap();
    let config = rustls::ServerConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .unwrap()
    .with_no_client_auth()
    .with_single_cert(
        vec![CertificateDer::from(own.cert.der().to_vec())],
        PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(own.signing_key.serialize_der())),
    )
    .unwrap();
    let acceptor = tokio_rustls::TlsAcceptor::from(Arc::new(config));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        let (stream, _) = listener.accept().await.unwrap();
        let mut stream = acceptor.accept(stream).await.unwrap();
        let mut seen = Vec::new();
        let mut buffer = [0; 4096];
        while !seen.windows(4).any(|w| w == b"\r\n\r\n") {
            let read = stream.read(&mut buffer).await.unwrap();
            seen.extend_from_slice(&buffer[..read]);
        }
        stream
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 6\r\nConnection: close\r\n\r\nsecure")
            .await
            .unwrap();
        stream.shutdown().await.ok();
    });
    let dir = tempfile::tempdir().unwrap();
    let state = state(dir.path());
    let (stop, _) = tokio::sync::watch::channel(false);
    let page = TabPage::Web {
        url: format!("https://localhost:{port}/"),
    };
    crate::server::answer_for_tests(
        &state,
        &stop,
        Request::BrowserTabs {
            snapshot: tabs(vec![(2, page)]),
        },
    );
    let (_, token) = signed_in(&state, 7);
    let (status, _, body) = send(&state, signed("/api/v2/browser/2/page/", &token)).await;
    assert_eq!((status, body.as_str()), (StatusCode::OK, "secure"));
}

#[tokio::test]
async fn tabs_of_another_boot_are_not_served() {
    let dir = tempfile::Builder::new().prefix("pages").tempdir().unwrap();
    std::fs::write(dir.path().join("index.html"), "old").unwrap();
    let state = state(dir.path());
    let mut stale = tabs(vec![(
        7,
        TabPage::File {
            root: dir.path().to_str().unwrap().into(),
            entry: "index.html".into(),
        },
    )]);
    stale.boot_id = "an earlier boot".into();
    state.browser_tabs.send_replace(Arc::new(stale));
    let (_, token) = signed_in(&state, 8);
    let (status, _, _) = send(&state, signed("/api/v2/browser/7/page/index.html", &token)).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}
