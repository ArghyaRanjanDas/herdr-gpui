use super::proxy::{origin_for_server, outgoing_headers, same_server};
use super::*;
use axum::http::HeaderMap;

#[test]
fn requests_name_plain_files_under_the_root() {
    let root = Path::new("/tmp/mockups");
    assert_eq!(
        requested_file(root, "/index.html"),
        Some(root.join("index.html"))
    );
    assert_eq!(requested_file(root, ""), Some(root.join("index.html")));
    assert_eq!(
        requested_file(root, "/a/"),
        Some(root.join("a").join("index.html"))
    );
    assert_eq!(
        requested_file(root, "/My%20Mock.html"),
        Some(root.join("My Mock.html"))
    );
    for refused in [
        "/../etc/passwd",
        "/%2e%2e/etc/passwd",
        "/.env",
        "/a/.git/config",
        "/a//b",
        "/a%2Fb",
        "/%00",
    ] {
        assert_eq!(requested_file(root, refused), None, "{refused}");
    }
}

#[test]
fn links_never_lead_out_of_the_folder() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("page");
    std::fs::create_dir(&root).unwrap();
    std::fs::write(root.join("index.html"), "<p>hi</p>").unwrap();
    std::fs::write(dir.path().join("secret.txt"), "no").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(dir.path().join("secret.txt"), root.join("out.txt")).unwrap();
    let (body, kind) = read(&root, &root.join("index.html")).unwrap();
    assert_eq!(body, b"<p>hi</p>");
    assert_eq!(kind, "text/html; charset=utf-8");
    #[cfg(unix)]
    assert!(read(&root, &root.join("out.txt")).is_none());
    assert!(read(&root, &root.join("missing.html")).is_none());
    assert!(read(&root, &root).is_none(), "a folder is no file");
}

#[test]
fn the_kit_is_served_with_the_desktop_theme() {
    let (css, kind) = kit("/.herdr/theme.css", ":root{}".into()).unwrap();
    assert_eq!((css.as_str(), kind), (":root{}", "text/css; charset=utf-8"));
    assert!(kit("/.herdr/kit.css", String::new()).is_some());
    assert!(kit("/.herdr/other.css", String::new()).is_none());
}

#[test]
fn the_phone_credentials_stay_here() {
    let mut headers = HeaderMap::new();
    headers.insert(header::AUTHORIZATION, "Bearer secret".parse().unwrap());
    headers.insert(header::COOKIE, "a=b".parse().unwrap());
    headers.insert(header::ORIGIN, "sheprd-tab://tab-7".parse().unwrap());
    headers.insert(header::HOST, "studio.local:8443".parse().unwrap());
    headers.insert(header::ACCEPT, "text/html".parse().unwrap());
    outgoing_headers(&mut headers, "localhost:5173");
    assert!(headers.get(header::AUTHORIZATION).is_none());
    assert!(headers.get(header::COOKIE).is_none());
    assert!(headers.get(header::ORIGIN).is_none());
    assert_eq!(headers[header::HOST], "localhost:5173");
    assert_eq!(headers[header::ACCEPT], "text/html");
}

#[test]
fn redirects_to_the_same_server_stay_in_the_tab() {
    let page = url::Url::parse("http://localhost:5173/app").unwrap();
    assert_eq!(
        same_server("http://localhost:5173/login?next=1", &page),
        Some("/login?next=1".into())
    );
    assert_eq!(same_server("https://example.com/", &page), None);
    assert_eq!(same_server("http://localhost:3000/", &page), None);
    assert_eq!(same_server("/relative", &page), None);
}

#[test]
fn only_the_tab_itself_speaks_with_the_page_origin() {
    let page = url::Url::parse("http://localhost:5173/app").unwrap();
    // "7" is 0x37.
    assert_eq!(
        origin_for_server(Some("sheprd-tab://tab-37"), 7, &page).unwrap(),
        "http://localhost:5173"
    );
    assert_eq!(
        origin_for_server(Some("sheprd-tab://tab-38"), 7, &page).unwrap(),
        "sheprd-tab://tab-38"
    );
    assert_eq!(
        origin_for_server(Some("https://evil.example"), 7, &page).unwrap(),
        "https://evil.example"
    );
    assert!(origin_for_server(None, 7, &page).is_none());
}
