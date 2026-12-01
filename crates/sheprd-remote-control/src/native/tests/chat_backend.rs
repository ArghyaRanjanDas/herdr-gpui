//! A chat names the terminal backend its pane runs on, from its pane id's
//! namespace, so a phone can show Herdr 1, Herdr 2, or tmux.

use super::*;
use crate::control::pull_requests::PullRequests;
use model::{Home, Sources};
use sheprd_backend::TerminalBackend;

fn home_with(pane: &str) -> Home {
    let mut layout = layout(EndpointId::random());
    layout.workspaces[0].chats[0].pane = pane.to_owned();
    Home::project(Sources {
        labels: &Default::default(),
        checkouts: &Default::default(),
        recognized: &Default::default(),
        computer: "Studio",
        favorites: &Default::default(),
        fingerprint: "FP",
        layout: &layout,
        load: None,
        summaries: Default::default(),
        pull_requests: &PullRequests::default(),
        shortcuts_ms: 0,
        tags: Default::default(),
        version: "20261130.1",
        unread: &Default::default(),
        waiting: 0,
    })
}

fn backend(pane: &str) -> serde_json::Value {
    let home = home_with(pane);
    assert_eq!(
        home.workspaces[0].chats[0].backend,
        Some(crate::hub::pane_backend(pane))
    );
    serde_json::to_value(&home).unwrap()["workspaces"][0]["chats"][0]["backend"].clone()
}

#[test]
fn each_backend_names_itself_on_the_wire() {
    assert_eq!(backend("p1"), "herdr");
    assert_eq!(backend("herdr:wsl-Ubuntu:p1"), "herdr");
    assert_eq!(
        backend(&crate::control::favorites::core_pane("boot", "t1")),
        "herdr-core"
    );
    assert_eq!(
        backend(&crate::control::favorites::tmux_pane("abc")),
        "tmux"
    );
}

#[test]
fn pane_namespaces_pick_the_backend() {
    assert_eq!(crate::hub::pane_backend("p1"), TerminalBackend::Herdr);
    assert_eq!(crate::hub::pane_backend("core:x:t1"), TerminalBackend::Core);
    assert_eq!(crate::hub::pane_backend("tmux:abc"), TerminalBackend::Tmux);
}
