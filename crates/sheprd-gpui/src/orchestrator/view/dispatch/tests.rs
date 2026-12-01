#![allow(clippy::unwrap_used)]

use super::{Dialog, OrchestratorView};
use crate::orchestrator::{Request, Timing, view::Look};
use crate::{search_input::SearchInput, teleport::AgentKind};
use gpui::{AppContext, TestAppContext};
use std::sync::Arc;

#[gpui::test]
fn destination_inventory_reconciles_selection_and_ignores_other_hosts(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let request = Request {
        target: sheprd_client::ConnectTarget::Local,
        checkout: dir.path().to_string_lossy().into_owned(),
        workspace_id: "w1".into(),
        token: None,
        data_root: Some(dir.path().join("data")),
        azure_store: Default::default(),
        gitlab_store: Default::default(),
        timing: Timing::default(),
    };
    let config = crate::config::Config::default();
    let look = Look {
        theme: crate::config::Theme::default(),
        ui: config.ui,
        mono: config.terminal,
    };
    let (view, cx) = cx.add_window_view(|_, cx| OrchestratorView::with_repo(request, look, cx));
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            let field = cx.new(SearchInput::new);
            view.dialog = Some(Dialog {
                item: "issue".into(),
                profile: None,
                kind: Some(AgentKind::Claude),
                branch: field.clone(),
                extra: field.clone(),
                model: field,
                picks: Some(Vec::new()),
                submit_on_picks: false,
                host: Some("remote".into()),
                problem: None,
                review: false,
            });
            view.select_agent_host(cx);
            assert!(view.dialog.as_ref().unwrap().kind.is_none());
            view.repo_mut().snapshot.installed_endpoint = None;
            view.repo_mut().snapshot.installed = Some(Arc::new(vec![AgentKind::Claude]));
            view.reconcile_agents();
            assert!(view.dialog.as_ref().unwrap().kind.is_none());
            view.repo_mut().snapshot.installed_endpoint = Some("remote".into());
            view.reconcile_agents();
            assert_eq!(view.dialog.as_ref().unwrap().kind, Some(AgentKind::Claude));
            view.repo_mut().snapshot.installed = Some(Arc::new(vec![]));
            view.reconcile_agents();
            assert!(view.dialog.as_ref().unwrap().kind.is_none());
        })
    });
}

#[test]
fn only_a_review_marks_a_profile_that_replaces_the_built_in_prompt() {
    use crate::orchestrator::prompt::Profile;
    let marked = Profile::parse("mine".into(), "review: replace\nBody");
    let plain = Profile::parse("other".into(), "Body");
    assert_eq!(
        super::profile_label(&marked, true),
        crate::i18n::fl!("orchestrator-profile-replaces", name = "mine")
    );
    assert_ne!(super::profile_label(&marked, true), "mine");
    assert_eq!(super::profile_label(&marked, false), "mine");
    assert_eq!(super::profile_label(&plain, true), "other");
}

#[gpui::test]
fn an_empty_model_field_starts_the_agent_with_the_model_last_picked_here(cx: &mut TestAppContext) {
    cx.update(|cx| {
        let field = cx.new(SearchInput::new);
        let mut dialog = Dialog {
            item: "issue".into(),
            profile: None,
            kind: Some(AgentKind::Pi),
            branch: field.clone(),
            extra: field.clone(),
            model: field,
            picks: Some(vec![(
                AgentKind::Pi,
                "github-copilot/claude-opus-5.5".into(),
            )]),
            submit_on_picks: false,
            host: None,
            problem: None,
            review: false,
        };
        assert_eq!(
            dialog.picked_model(true),
            Some("github-copilot/claude-opus-5.5")
        );
        // The picks are this computer's: not for a remote tab's host.
        assert_eq!(dialog.picked_model(false), None);
        dialog.kind = Some(AgentKind::Codex);
        assert_eq!(dialog.picked_model(true), None);
        // Nor for another host the dialog starts the agent on.
        dialog.kind = Some(AgentKind::Pi);
        dialog.host = Some("remote".into());
        assert_eq!(dialog.picked_model(true), None);
        assert!(!dialog.awaits_picks(true, ""));
        // Until the picks are read, an empty field waits for them here.
        dialog.host = None;
        dialog.picks = None;
        assert_eq!(dialog.picked_model(true), None);
        assert!(dialog.awaits_picks(true, ""));
        assert!(!dialog.awaits_picks(true, "opus"));
        assert!(!dialog.awaits_picks(false, ""));
    });
}
