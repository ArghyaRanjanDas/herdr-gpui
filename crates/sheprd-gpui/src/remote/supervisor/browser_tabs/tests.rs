use super::browser_tab;
use crate::browser::{LocalFile, Location, Scope, Tab, TabId, WebUrl};
use sheprd_remote_control::control::browser_tabs::TabPage;
use std::path::Path;

fn tab(location: Option<Location>) -> Tab {
    Tab {
        id: TabId::test(7),
        scope: Scope::local(Path::new("/tmp/herdr.sock")),
        workspace_id: "w1".into(),
        location,
        title: "Mockups".into(),
        origin: None,
        place: Default::default(),
        space: None,
        zoom: Default::default(),
    }
}

#[test]
fn pages_are_sent_with_what_serves_them() {
    let file = LocalFile::new(Path::new("/tmp/mocks/index.html"), None).unwrap();
    let sent = browser_tab(&tab(Some(Location::Local { file }))).unwrap();
    assert_eq!(sent.id, 7);
    assert_eq!(
        sent.page,
        TabPage::File {
            root: "/tmp/mocks".into(),
            entry: "index.html".into(),
        }
    );
    let url = WebUrl::try_from("http://localhost:5173/app").unwrap();
    let sent = browser_tab(&tab(Some(Location::Web { url }))).unwrap();
    assert_eq!(
        sent.page,
        TabPage::Web {
            url: "http://localhost:5173/app".into()
        }
    );
}

#[test]
fn views_the_app_draws_and_new_tabs_are_left_out() {
    assert!(browser_tab(&tab(None)).is_none());
    assert!(browser_tab(&tab(Some(Location::Devices))).is_none());
}
