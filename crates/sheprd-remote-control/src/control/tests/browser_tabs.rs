use super::super::browser_tabs::*;
use serde_json::json;

fn tab(page: TabPage) -> BrowserTab {
    BrowserTab {
        id: 1,
        workspace_id: "w1".into(),
        title: "Mockups".into(),
        page,
    }
}

#[test]
fn snapshots_keep_their_wire_names() {
    let snapshot = BrowserTabs {
        boot_id: "b".into(),
        tabs: vec![tab(TabPage::File {
            root: "/tmp/mockups".into(),
            entry: "index.html".into(),
        })],
        theme_css: String::new(),
    };
    assert_eq!(
        serde_json::to_value(&snapshot).unwrap(),
        json!({"boot_id": "b", "theme_css": "", "tabs": [{
            "id": 1, "workspace_id": "w1", "title": "Mockups",
            "page": {"kind": "file", "root": "/tmp/mockups", "entry": "index.html"},
        }]})
    );
    assert!(snapshot.valid());
}

#[test]
fn file_pages_stay_plain() {
    let file = |root: &str, entry: &str| {
        TabPage::File {
            root: root.into(),
            entry: entry.into(),
        }
        .valid()
    };
    assert!(file("/tmp/mockups", "index.html"));
    assert!(file("/tmp/mockups", "a/b.html"));
    assert!(!file("tmp/mockups", "index.html"), "relative root");
    assert!(!file("/", "index.html"), "the whole disk");
    assert!(!file("/tmp/.secret", "index.html"), "hidden folder");
    assert!(!file("/tmp/../etc", "passwd"), "climbs out");
    assert!(!file("/tmp/mockups", "../x.html"));
    assert!(!file("/tmp/mockups", ".env"));
    assert!(!file("/tmp/mockups", "a//b"));
    assert!(!file("/tmp/mockups", ""));
    if let Some(home) = std::env::var_os("HOME") {
        let home = home.to_string_lossy().into_owned();
        assert!(!file(&home, "index.html"), "home itself");
    }
}

#[test]
fn only_loopback_pages_have_a_port() {
    let web = |url: &str| TabPage::Web { url: url.into() };
    assert_eq!(web("http://localhost:5173/app").loopback_port(), Some(5173));
    assert_eq!(web("http://127.0.0.1:8000/").loopback_port(), Some(8000));
    assert_eq!(web("http://[::1]:3000/").loopback_port(), Some(3000));
    assert_eq!(web("http://app.localhost/").loopback_port(), Some(80));
    assert_eq!(web("https://docs.rs/").loopback_port(), None);
    assert!(!web("file:///etc/passwd").valid());
    assert!(!web("http://localhost/a b").valid());
}

#[test]
fn duplicate_ids_are_refused() {
    let page = TabPage::Web {
        url: "https://docs.rs/".into(),
    };
    let snapshot = BrowserTabs {
        boot_id: "b".into(),
        tabs: vec![tab(page.clone()), tab(page)],
        theme_css: String::new(),
    };
    assert!(!snapshot.valid());
}
