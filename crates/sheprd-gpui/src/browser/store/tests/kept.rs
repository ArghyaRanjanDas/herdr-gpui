use super::*;
use crate::reorder::Beside;

fn ids<'a>(store: &'a Store, scope: &'a Scope) -> Vec<&'a str> {
    store
        .kept_workspaces(scope)
        .map(|workspace| workspace.id.as_str())
        .collect()
}

#[test]
fn kept_workspaces_take_random_ids_and_are_listed_per_host() {
    let (here, there) = (Scope::endpoint("here"), Scope::endpoint("there"));
    let mut store = Store::default();
    assert!(store.keep_default(&here, "herdr-2", "Herdr 2"));
    assert!(
        !store.keep_default(&here, "herdr-2", "Herdr 2"),
        "kept once"
    );
    let first = store
        .keep_workspace(&here, "api", "/src/api", false)
        .unwrap();
    let second = store
        .keep_workspace(&there, "web", "/src/web", false)
        .unwrap();
    assert_ne!(first, second);
    for id in [&first, &second] {
        let digits = id.strip_prefix("space-").unwrap();
        assert_eq!(digits.len(), 16);
        assert!(digits.chars().all(|c| c.is_ascii_hexdigit()));
    }
    assert_eq!(ids(&store, &here), ["herdr-2", first.as_str()]);
    assert_eq!(ids(&store, &there), [second.as_str()]);
    assert_eq!(store.kept_workspace(&here, &first).unwrap().cwd, "/src/api");
    assert!(store.kept_workspace(&there, &first).is_none());
}

#[test]
fn a_kept_workspace_renames_moves_and_closes_with_its_tabs() {
    let scope = Scope::endpoint("here");
    let mut store = Store::default();
    let a = store.keep_workspace(&scope, "a", "", false).unwrap();
    let b = store.keep_workspace(&scope, "b", "", false).unwrap();
    let c = store.keep_workspace(&scope, "c", "", false).unwrap();
    assert!(store.rename_kept(&scope, &a, "  api\n"));
    assert_eq!(store.kept_workspace(&scope, &a).unwrap().label, "api");
    assert!(!store.rename_kept(&scope, &a, " "), "a name is kept");
    assert!(store.move_kept(&scope, &c, Beside::Before(a.as_str())));
    assert_eq!(ids(&store, &scope), [c.as_str(), &a, &b]);
    assert!(store.move_kept(&scope, &c, Beside::After(b.as_str())));
    assert_eq!(ids(&store, &scope), [a.as_str(), &b, &c]);
    assert!(
        !store.move_kept(&scope, &c, Beside::After(b.as_str())),
        "already there"
    );
    store
        .open(scope.clone(), &b, url("https://example.com"), None)
        .unwrap();
    store
        .open(scope.clone(), &a, url("https://example.org"), None)
        .unwrap();
    let closed = store.forget_kept(&scope, &b);
    assert_eq!(closed.len(), 1);
    assert_eq!(ids(&store, &scope), [a.as_str(), &c]);
    assert_eq!(store.in_workspace(&scope, &b).count(), 0);
    assert_eq!(store.in_workspace(&scope, &a).count(), 1);
}

#[test]
fn kept_workspaces_survive_a_restart_and_a_damaged_one_costs_only_itself() {
    let saved = r#"{"workspaces": [
        {"id": "space-1", "scope": "s", "label": "api", "cwd": "/a"},
        {"id": "", "scope": "s", "label": "bad", "cwd": ""},
        {"id": "space-2", "scope": "s", "label": 7},
        {"id": "space-3"}
    ], "tabs": []}"#;
    let restored = parse(saved.as_bytes()).unwrap();
    assert_eq!(restored.workspaces.len(), 1);
    let bytes = serde_json::to_vec(&restored).unwrap();
    let reread = sheprd_session::SavedTabs::parse(&bytes).unwrap();
    assert_eq!(reread.workspaces("s").next().unwrap().label, "api");
    let without = serde_json::to_string(&Saved {
        synced: Default::default(),
        tabs: Vec::new(),
        workspaces: Vec::new(),
    })
    .unwrap();
    assert!(
        !without.contains("workspaces"),
        "older readers see no change"
    );
}

#[test]
fn the_app_keeps_a_bounded_number_of_workspaces() {
    let scope = Scope::endpoint("here");
    let mut store = Store::default();
    for _ in 0..super::super::kept::MAX_WORKSPACES {
        store.keep_workspace(&scope, "w", "", false).unwrap();
    }
    assert!(store.keep_workspace(&scope, "w", "", false).is_none());
    assert!(
        store
            .keep_workspace(&scope, "w", &"x".repeat(5000), false)
            .is_none()
    );
}

#[test]
fn a_closed_workspace_id_is_not_given_again() {
    let scope = Scope::endpoint("here");
    let mut store = Store::default();
    let first = store.keep_workspace(&scope, "a", "", false).unwrap();
    store.forget_kept(&scope, &first);
    let second = store.keep_workspace(&scope, "b", "", false).unwrap();
    assert_ne!(first, second);
    assert!(is_kept_id(&second) && is_kept_id(crate::core_terminals::WORKSPACE));
    assert!(!is_kept_id("w_1"));
}

#[test]
fn the_last_folder_and_user_name_survive_serialization() {
    let scope = Scope::endpoint("ssh:box");
    let mut store = Store::default();
    let id = store.keep_workspace(&scope, "old", "/old", false).unwrap();
    assert!(!store.follow_kept_folder(&Scope::endpoint("other"), &id, "/wrong"));
    assert!(!store.follow_kept_folder(&scope, &id, ""));
    assert!(!store.follow_kept_folder(&scope, &id, &"x".repeat(5000)));
    assert!(store.follow_kept_folder(&scope, &id, "/work/repo"));
    assert_eq!(store.kept_workspace(&scope, &id).unwrap().label, "old");
    assert!(!store.follow_kept_folder(&scope, &id, "/work/repo"));
    store.rename_kept(&scope, &id, "My project");
    assert!(store.follow_kept_folder(&scope, &id, "/work/final"));
    let bytes = serde_json::to_vec(&Saved {
        tabs: Vec::new(),
        workspaces: store.workspaces.clone(),
        synced: Default::default(),
    })
    .unwrap();
    let restored = sheprd_session::SavedTabs::parse(&bytes).unwrap();
    let saved = restored.workspaces(scope.as_str()).next().unwrap();
    assert_eq!(saved.cwd, "/work/final");
    assert_eq!(saved.label, "My project");
    assert!(saved.custom);
}

#[test]
fn only_a_tab_in_a_herdr_workspace_needs_herdr() {
    let (here, there) = (Scope::endpoint("here"), Scope::endpoint("there"));
    let mut store = Store::default();
    assert!(!store.holds_herdr_tabs(&here), "nothing saved");
    store.open(here.clone(), sheprd_session::DEFAULT_WORKSPACE, None, None);
    let kept = store
        .keep_workspace(&here, "api", "/src/api", false)
        .unwrap();
    store.open(here.clone(), &kept, None, None);
    assert!(
        !store.holds_herdr_tabs(&here),
        "the app lists its own workspaces"
    );
    store.open(there.clone(), "w2", None, None);
    assert!(!store.holds_herdr_tabs(&here), "another host's tab");
    assert!(store.holds_herdr_tabs(&there));
    store.open(here.clone(), "w2", None, None);
    assert!(store.holds_herdr_tabs(&here));
}

#[test]
fn an_automatic_name_follows_its_folder_and_a_user_name_stays() {
    let scope = Scope::endpoint("here");
    let mut store = Store::default();
    let auto = store
        .keep_workspace(&scope, "old", "/work/old", false)
        .unwrap();
    let named = store
        .keep_workspace(&scope, "Mine", "/work/old", true)
        .unwrap();
    assert!(!store.follow_kept_label(&Scope::endpoint("other"), &auto, "new"));
    assert!(!store.follow_kept_label(&scope, &auto, " \n"));
    assert!(store.follow_kept_label(&scope, &auto, " new\n"));
    assert!(
        !store.follow_kept_label(&scope, &auto, "new"),
        "already its name"
    );
    let followed = store.kept_workspace(&scope, &auto).unwrap();
    assert_eq!(followed.label, "new");
    assert!(!followed.custom);
    assert!(!store.follow_kept_label(&scope, &named, "new"));
    assert_eq!(store.kept_workspace(&scope, &named).unwrap().label, "Mine");
}

#[test]
fn promoting_a_herdr_workspace_moves_tabs_without_ending_terminals() {
    use crate::core_terminals::panes::Panes;
    use sheprd_backend::TerminalId;

    let scope = Scope::endpoint("local");
    let mut store = Store::default();

    // A workspace with only a web tab or an observing mirror is not promoted.
    let web_only = store
        .open(scope.clone(), "w_web", url("https://example.com"), None)
        .unwrap();
    let mirror = store
        .open(
            scope.clone(),
            "w_mirror",
            Some(Location::core_terminal(
                Panes::single(TerminalId::new("t_obs").unwrap()),
                true,
            )),
            None,
        )
        .unwrap();
    assert!(
        store
            .promote_workspace(&scope, "w_web", "web", "/work/web", false)
            .is_none()
    );
    assert!(
        store
            .promote_workspace(&scope, "w_mirror", "mirror", "/work/mirror", false)
            .is_none()
    );
    assert!(store.get(web_only).is_some() && store.get(mirror).is_some());

    // A mixed workspace with a driving Herdr 2 terminal + web tab promotes cleanly.
    let core_tab = store
        .open(
            scope.clone(),
            "w1",
            Some(Location::core_terminal(
                Panes::single(TerminalId::new("t1").unwrap()),
                false,
            )),
            None,
        )
        .unwrap();
    let page_tab = store
        .open(scope.clone(), "w1", url("https://docs.example.com"), None)
        .unwrap();
    let closed_page = store
        .open(scope.clone(), "w1", url("https://closed.example.com"), None)
        .unwrap();
    store.close(closed_page).unwrap();
    store.record_closed_herdr_tab(
        scope.clone(),
        crate::browser::ClosedHerdrTab {
            workspace_id: "w1".into(),
            tab_id: "w1:t1".into(),
            label: Some("1".into()),
            cwd: Some("/work/lucky-valley".into()),
        },
    );

    let kept_id = store
        .promote_workspace(&scope, "w1", "lucky-valley", "/work/lucky-valley", true)
        .unwrap();
    assert!(is_kept_id(&kept_id));
    assert!(
        !store.has_ending(),
        "promoting must not kill driving Herdr 2 terminals"
    );
    let saved = store.kept_workspace(&scope, &kept_id).unwrap();
    assert_eq!(saved.label, "lucky-valley");
    assert_eq!(saved.cwd, "/work/lucky-valley");
    assert!(saved.custom);
    let moved: Vec<TabId> = store
        .in_workspace(&scope, &kept_id)
        .map(|tab| tab.id)
        .collect();
    assert_eq!(moved, [core_tab, page_tab]);
    assert_eq!(store.in_workspace(&scope, "w1").count(), 0);
    // Closed page history follows the promoted workspace; Herdr 1 closed tabs drop.
    let reopened = store.pop_closed(&scope, &kept_id);
    assert!(matches!(
        reopened,
        Some(crate::browser::closed::ClosedTab::Page(tab)) if tab.workspace_id == kept_id
    ));
    assert!(store.peek_closed(&scope, &kept_id).is_none());

    // Idempotent across multiple windows processing the same snapshot.
    assert_eq!(
        store
            .promote_workspace(&scope, "w1", "lucky-valley", "/work/lucky-valley", true)
            .as_deref(),
        Some(kept_id.as_str())
    );
    assert_eq!(ids(&store, &scope), [kept_id.as_str()]);

    // Explicit close marks round-trip and clear on unmark or forget.
    let now = std::time::Instant::now();
    store.mark_closing_herdr_workspaces(&scope, &["w_close".into(), "w_keep".into()]);
    assert!(store.is_closing_herdr_workspace(&scope, "w_close", now));
    assert!(store.is_closing_herdr_workspace(&scope, "w_keep", now));
    store.unmark_closing_herdr_workspace(&scope, "w_keep");
    assert!(!store.is_closing_herdr_workspace(&scope, "w_keep", now));
    store.forget_workspaces(&scope, &["w_close".into()]);
    assert!(!store.is_closing_herdr_workspace(&scope, "w_close", now));
}
