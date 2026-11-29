//! Headless UI tests for the space/tab creation origin indicator:
//! - Sidebar origin line beneath a workspace row (aligned, unbroken tree trunk,
//!   and click navigates to the item inside Orchestrator).
//! - Titlebar / tab-strip origin pill for the active space or tab (wide and
//!   narrow layouts, tab-specific precedence, hides inside activity sections,
//!   and click navigates to the item inside Orchestrator).

use super::*;
use crate::{
    orchestrator::{
        Backend, HerdrSession, Item, ItemKey, Owner, Pane, Provider, PullRequest, Run, RunState,
        SourceKey, Workspace,
    },
    repo_items::{Kind, SavedContext},
    sidebar::ActivityPanel,
};
use chrono::DateTime;
use sheprd_client::ConnectTarget;

fn github_item(native_id: &str, title: &str, pr_number: Option<u64>) -> Item {
    let identifier = format!("#{}", native_id.strip_prefix("pr/").unwrap_or(native_id));
    let url = match pr_number {
        Some(n) => format!("https://github.com/penso/app/pull/{n}"),
        None => format!("https://github.com/penso/app/issues/{native_id}"),
    };
    Item {
        key: ItemKey {
            source: SourceKey {
                provider: Provider::Github,
                host: "github.com".into(),
                repository: "penso/app".into(),
            },
            native_id: native_id.into(),
        },
        identifier,
        title: title.into(),
        description: None,
        acceptance: None,
        state: "open".into(),
        url: Some(url),
        author: Some("penso".into()),
        assignee: None,
        labels: Vec::new(),
        parent_id: None,
        blocked_by: Vec::new(),
        priority: None,
        created_at: DateTime::parse_from_rfc3339("2026-10-05T00:00:00Z")
            .ok()
            .map(|dt| dt.into()),
        updated_at: DateTime::parse_from_rfc3339("2026-10-05T00:00:00Z")
            .ok()
            .map(|dt| dt.into()),
        pull_request: pr_number.map(|number| PullRequest {
            number,
            additions: None,
            deletions: None,
            base_ref: "main".into(),
            head_ref: format!("pr-{number}"),
            base_sha: String::new(),
            head_sha: String::new(),
            head_repository: None,
        }),
        activity: None,
    }
}

fn seed_orchestrator(
    view: &Entity<SheprdWindow>,
    items: Vec<Item>,
    runs: Vec<Run>,
    sessions: Vec<HerdrSession>,
    cx: &mut gpui::VisualTestContext,
) {
    cx.update(|_, cx| {
        view.update(cx, |window, cx| {
            let id = window.sections_view(cx);
            window.activity.section_view = Some(id);
            let specs = window.repo_specs();
            let orchestrator = window.section_view().unwrap();
            orchestrator.update(cx, |view, cx| {
                view.set_repos(specs, cx);
                view.seed_test_snapshot(items, runs, sessions, cx);
            });
            cx.notify();
        });
    });
}

fn connected(window: &mut Window, cx: &mut Context<SheprdWindow>) -> SheprdWindow {
    let mut view = fixture_window(window, cx);
    view.config.sidebar_style.activity_bar = true;
    view.endpoints[0].connection.target = ConnectTarget::Local;
    let mut snap = snapshot(6);
    snap.focused_workspace_id = Some("w4".into());
    view.live.snapshot = Some(Arc::new(snap));
    view.live.status = crate::state::ConnectionStatus::Connected;
    view.live.supports_surface = true;
    view.endpoints[0].live = view.live.clone();
    view
}

#[gpui::test]
fn sidebar_origin_line_renders_under_row_and_opens_orchestrator_item(
    cx: &mut gpui::TestAppContext,
) {
    let (view, cx) = cx.add_window_view(connected);
    cx.simulate_resize(size(px(1200.), px(700.)));
    cx.run_until_parked();
    cx.update(|window, cx| full_draw(window, cx).clear(cx));

    let row = cx.debug_bounds("row-sidebar-child").unwrap();
    let next = "row-sidebar-child-with-a-long-readable-branch-name";
    let below = cx.debug_bounds(next).unwrap();
    assert!(cx.debug_bounds("origin-line-local-w4").is_none());
    assert!(cx.debug_bounds("titlebar-origin").is_none());

    let issue = github_item("42", "Fix sidebar origin navigation", None);
    let issue_key = issue.key.canonical();
    let started = DateTime::parse_from_rfc3339("2026-10-05T01:00:00Z")
        .unwrap()
        .into();
    let run = Run {
        id: "run-42".into(),
        item_key: issue_key.clone(),
        workspace: Some(Workspace {
            backend: Backend::Herdr,
            id: "w4".into(),
            host: None,
            path: None,
            branch: "worktree/sidebar-child".into(),
        }),
        agent: "claude".into(),
        model: None,
        state: RunState::Running,
        message: None,
        session_id: None,
        started_at: started,
        updated_at: started,
        owner: Owner::Sheprd,
    };
    let session = HerdrSession {
        checkout_token: None,
        adopted: None,
        run_id: "run-42".into(),
        host: None,
        target: Some(ConnectTarget::Local),
        session: None,
        pane: Pane::Herdr1 {
            workspace_id: "w4".into(),
            pane_id: "p4".into(),
        },
        agent_name: "claude".into(),
        updated_at: started,
    };
    seed_orchestrator(&view, vec![issue], vec![run], vec![session], cx);
    cx.run_until_parked();
    cx.update(|window, cx| full_draw(window, cx).clear(cx));

    let line = cx.debug_bounds("origin-line-local-w4").unwrap();
    assert_eq!(cx.debug_bounds("row-sidebar-child").unwrap(), row);
    assert_eq!(line.top(), row.bottom());
    assert!(line.left() >= row.left() && line.right() <= row.right());
    assert_eq!(
        cx.debug_bounds(next).unwrap().top(),
        below.top() + line.size.height
    );
    assert!(cx.debug_bounds("origin-line-local-w5").is_none());

    // The child's tree trunk continues past the origin line to the next sibling.
    if let Some(tree) = cx.debug_bounds("tree-sidebar-child") {
        let trunk = cx.debug_bounds("trunk-local-w4").unwrap();
        assert_eq!(trunk.left(), tree.left());
        assert_eq!(trunk.top(), line.top());
        assert_eq!(trunk.bottom(), cx.debug_bounds(next).unwrap().top());
    }

    // Clicking the sidebar origin line navigates straight to the Issue in Orchestrator.
    // On Linux, the in-window menu bar can push this row below the scroll viewport.
    let viewport = cx.debug_bounds("spaces-scroll").unwrap();
    if line.bottom() > viewport.bottom() {
        view.update(cx, |view, cx| {
            let scroll = &view.sidebar_scroll[0];
            let mut offset = scroll.offset();
            offset.y -= line.bottom() - viewport.bottom();
            scroll.set_offset(offset);
            cx.notify();
        });
        cx.update(|window, cx| full_draw(window, cx).clear(cx));
    }
    let line = cx.debug_bounds("origin-line-local-w4").unwrap();
    cx.simulate_click(line.center(), Modifiers::default());
    cx.run_until_parked();
    cx.update(|_, cx| {
        let window = view.read(cx);
        assert_eq!(window.activity_panel(), ActivityPanel::Issues);
        let orch = window.section_view().unwrap();
        assert_eq!(orch.read(cx).open_detail_key(), Some(issue_key.as_str()));
    });
}

#[gpui::test]
fn titlebar_origin_pill_adapts_to_width_and_opens_orchestrator_pr(cx: &mut gpui::TestAppContext) {
    let (view, cx) = cx.add_window_view(connected);
    let pr = github_item("pr/99", "Add origin chip to tab strip", Some(99));
    let pr_key = pr.key.canonical();
    let started = DateTime::parse_from_rfc3339("2026-10-05T02:00:00Z")
        .unwrap()
        .into();
    let run = Run {
        id: "run-99".into(),
        item_key: pr_key.clone(),
        workspace: Some(Workspace {
            backend: Backend::Herdr,
            id: "w4".into(),
            host: None,
            path: None,
            branch: "worktree/sidebar-child".into(),
        }),
        agent: "codex".into(),
        model: None,
        state: RunState::Running,
        message: None,
        session_id: None,
        started_at: started,
        updated_at: started,
        owner: Owner::Sheprd,
    };
    let session = HerdrSession {
        checkout_token: None,
        adopted: None,
        run_id: "run-99".into(),
        host: None,
        target: Some(ConnectTarget::Local),
        session: None,
        pane: Pane::Herdr1 {
            workspace_id: "w4".into(),
            pane_id: "p4".into(),
        },
        agent_name: "codex".into(),
        updated_at: started,
    };
    seed_orchestrator(&view, vec![pr], vec![run], vec![session], cx);

    // Wide window shows both the identifier and the truncated title.
    cx.simulate_resize(size(px(1200.), px(600.)));
    cx.run_until_parked();
    cx.update(|window, cx| full_draw(window, cx).clear(cx));
    let pill = cx.debug_bounds("titlebar-origin").unwrap();
    let avatar = cx.debug_bounds("titlebar-avatar").unwrap();
    assert!(pill.right() <= avatar.left());
    assert!(cx.debug_bounds("titlebar-origin-id").is_some());
    assert!(cx.debug_bounds("titlebar-origin-title").is_some());

    // Narrow window drops the title to keep the compact badge clear of the avatar.
    cx.simulate_resize(size(px(500.), px(600.)));
    cx.run_until_parked();
    cx.update(|window, cx| full_draw(window, cx).clear(cx));
    let narrow_pill = cx.debug_bounds("titlebar-origin").unwrap();
    let narrow_avatar = cx.debug_bounds("titlebar-avatar").unwrap();
    assert!(narrow_pill.right() <= narrow_avatar.left());
    assert!(cx.debug_bounds("titlebar-origin-id").is_some());
    assert!(cx.debug_bounds("titlebar-origin-title").is_none());

    // Clicking the titlebar origin pill opens the PR in the Pull requests section
    // and hides the origin pill while viewing that section.
    cx.simulate_click(narrow_pill.center(), Modifiers::default());
    cx.run_until_parked();
    cx.update(|window, cx| full_draw(window, cx).clear(cx));
    cx.update(|_, cx| {
        let window = view.read(cx);
        assert_eq!(window.activity_panel(), ActivityPanel::PullRequests);
        let orch = window.section_view().unwrap();
        assert_eq!(orch.read(cx).open_detail_key(), Some(pr_key.as_str()));
    });
    assert!(cx.debug_bounds("titlebar-origin").is_none());
}

#[gpui::test]
fn worktree_saved_context_falls_back_to_opening_external_url(cx: &mut gpui::TestAppContext) {
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut view = connected(window, cx);
        let cwd = view
            .live
            .snapshot
            .as_ref()
            .unwrap()
            .workspaces
            .iter()
            .find(|w| w.workspace_id == "w4")
            .unwrap()
            .new_workspace_cwd
            .clone();
        view.worktree_origins.insert(
            crate::endpoint::LOCAL.into(),
            cwd,
            Some(SavedContext {
                kind: Kind::Issue,
                forge: "github".into(),
                repository: "penso/app".into(),
                number: 512,
                title: "Created from worktree picker".into(),
                url: "https://github.com/penso/app/issues/512".into(),
            }),
        );
        view
    });
    cx.simulate_resize(size(px(1200.), px(600.)));
    cx.run_until_parked();
    cx.update(|window, cx| full_draw(window, cx).clear(cx));

    let pill = cx.debug_bounds("titlebar-origin").unwrap();
    cx.simulate_click(pill.center(), Modifiers::default());
    cx.run_until_parked();
    assert_eq!(
        cx.opened_url().as_deref(),
        Some("https://github.com/penso/app/issues/512")
    );
    let _ = view;
}

#[gpui::test]
fn tab_specific_run_origin_takes_precedence_over_workspace_origin(cx: &mut gpui::TestAppContext) {
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut view = connected(window, cx);
        let snap = Arc::make_mut(view.live.snapshot.as_mut().unwrap());
        snap.focused_workspace_id = Some("w4".into());
        snap.focused_tab_id = Some("t1".into());
        snap.focused_pane_id = Some("p1".into());
        snap.tabs = vec![
            ClientShellTab {
                tab_id: "t1".into(),
                workspace_id: "w4".into(),
                number: 1,
                label: "issue-42".into(),
                custom_label: false,
                zoomed: false,
                focused: true,
                agent_status: AgentStatus::Idle,
            },
            ClientShellTab {
                tab_id: "t2".into(),
                workspace_id: "w4".into(),
                number: 2,
                label: "issue-77".into(),
                custom_label: false,
                zoomed: false,
                focused: false,
                agent_status: AgentStatus::Idle,
            },
        ];
        snap.panes = vec![
            ClientShellPane {
                pane_id: "p1".into(),
                workspace_id: "w4".into(),
                tab_id: "t1".into(),
                label: Some("p1".into()),
                cwd: None,
                foreground_cwd: None,
                focused: true,
                right_click_passthrough: false,
            },
            ClientShellPane {
                pane_id: "p2".into(),
                workspace_id: "w4".into(),
                tab_id: "t2".into(),
                label: Some("p2".into()),
                cwd: None,
                foreground_cwd: None,
                focused: false,
                right_click_passthrough: false,
            },
        ];
        view.endpoints[0].live = view.live.clone();
        view
    });

    let issue_42 = github_item("42", "First tab issue", None);
    let issue_77 = github_item("77", "Second tab issue", None);
    let t1 = DateTime::parse_from_rfc3339("2026-10-05T01:00:00Z")
        .unwrap()
        .into();
    let t2 = DateTime::parse_from_rfc3339("2026-10-05T02:00:00Z")
        .unwrap()
        .into();
    let runs = vec![
        Run {
            id: "run-42".into(),
            item_key: issue_42.key.canonical(),
            workspace: Some(Workspace {
                backend: Backend::Herdr,
                id: "w4".into(),
                host: None,
                path: None,
                branch: "worktree/sidebar-child".into(),
            }),
            agent: "claude".into(),
            model: None,
            state: RunState::Running,
            message: None,
            session_id: None,
            started_at: t1,
            updated_at: t1,
            owner: Owner::Sheprd,
        },
        Run {
            id: "run-77".into(),
            item_key: issue_77.key.canonical(),
            workspace: Some(Workspace {
                backend: Backend::Herdr,
                id: "w4".into(),
                host: None,
                path: None,
                branch: "worktree/sidebar-child".into(),
            }),
            agent: "claude".into(),
            model: None,
            state: RunState::Running,
            message: None,
            session_id: None,
            started_at: t2,
            updated_at: t2,
            owner: Owner::Sheprd,
        },
    ];
    let sessions = vec![
        HerdrSession {
            checkout_token: None,
            adopted: None,
            run_id: "run-42".into(),
            host: None,
            target: Some(ConnectTarget::Local),
            session: None,
            pane: Pane::Herdr1 {
                workspace_id: "w4".into(),
                pane_id: "p1".into(),
            },
            agent_name: "claude".into(),
            updated_at: t1,
        },
        HerdrSession {
            checkout_token: None,
            adopted: None,
            run_id: "run-77".into(),
            host: None,
            target: Some(ConnectTarget::Local),
            session: None,
            pane: Pane::Herdr1 {
                workspace_id: "w4".into(),
                pane_id: "p2".into(),
            },
            agent_name: "claude".into(),
            updated_at: t2,
        },
    ];
    seed_orchestrator(&view, vec![issue_42, issue_77], runs, sessions, cx);

    cx.update(|_, cx| {
        assert_eq!(
            view.read(cx).active_origin(cx).map(|o| o.identifier),
            Some("#42".into())
        );
    });

    // Switch active tab to t2; active_origin follows the active tab's pane.
    view.update(cx, |view, cx| {
        let snap = Arc::make_mut(view.live.snapshot.as_mut().unwrap());
        snap.focused_tab_id = Some("t2".into());
        snap.focused_pane_id = Some("p2".into());
        snap.tabs[0].focused = false;
        snap.tabs[1].focused = true;
        snap.panes[0].focused = false;
        snap.panes[1].focused = true;
        cx.notify();
    });
    cx.update(|_, cx| {
        assert_eq!(
            view.read(cx).active_origin(cx).map(|o| o.identifier),
            Some("#77".into())
        );
    });
}

#[gpui::test]
fn closed_pr_stand_in_opens_derived_web_url_instead_of_empty_placeholder(
    cx: &mut gpui::TestAppContext,
) {
    let (view, cx) = cx.add_window_view(connected);
    let pr_key = ItemKey {
        source: SourceKey {
            provider: Provider::Github,
            host: "github.com".into(),
            repository: "penso/app".into(),
        },
        native_id: "pr/321".into(),
    }
    .canonical();
    let started = DateTime::parse_from_rfc3339("2026-10-05T02:00:00Z")
        .unwrap()
        .into();
    let run = Run {
        id: "run-closed-pr".into(),
        item_key: pr_key,
        workspace: Some(Workspace {
            backend: Backend::Herdr,
            id: "w4".into(),
            host: None,
            path: None,
            branch: "worktree/sidebar-child".into(),
        }),
        agent: "claude".into(),
        model: None,
        state: RunState::Completed,
        message: None,
        session_id: None,
        started_at: started,
        updated_at: started,
        owner: Owner::Sheprd,
    };
    let session = HerdrSession {
        checkout_token: None,
        adopted: None,
        run_id: "run-closed-pr".into(),
        host: None,
        target: Some(ConnectTarget::Local),
        session: None,
        pane: Pane::Herdr1 {
            workspace_id: "w4".into(),
            pane_id: "p4".into(),
        },
        agent_name: "claude".into(),
        updated_at: started,
    };
    // No listed items: Orchestrator builds an unlisted stand-in for `run-closed-pr`.
    seed_orchestrator(&view, Vec::new(), vec![run], vec![session], cx);
    cx.simulate_resize(size(px(1200.), px(600.)));
    cx.run_until_parked();
    cx.update(|window, cx| full_draw(window, cx).clear(cx));

    cx.update(|_, cx| {
        let origin = view.read(cx).active_origin(cx).unwrap();
        assert_eq!(origin.kind, crate::space_origin::OriginKind::PullRequest);
        assert_eq!(origin.identifier, "#321");
    });

    let pill = cx.debug_bounds("titlebar-origin").unwrap();
    cx.simulate_click(pill.center(), Modifiers::default());
    cx.run_until_parked();
    assert_eq!(
        cx.opened_url().as_deref(),
        Some("https://github.com/penso/app/pull/321")
    );
    cx.update(|_, cx| {
        assert_eq!(view.read(cx).activity_panel(), ActivityPanel::Workspaces);
    });
}

#[gpui::test]
fn write_note_seeds_origin_cache_for_owning_endpoint(cx: &mut gpui::TestAppContext) {
    let (view, cx) = cx.add_window_view(connected);
    let note = crate::menu::Note::test(
        crate::pull_request::Origin::Ssh("devbox".into()),
        crate::repo_items::Item {
            kind: Kind::PullRequest,
            number: 88,
            title: "Herdr 2 remote PR".into(),
            url: "https://github.com/penso/app/pull/88".into(),
            author: "penso".into(),
            head: Some("feat-88".into()),
            fork_owner: None,
            remote: crate::pull_request::Remote::Origin,
            draft: false,
        },
        crate::repo_items::Origin {
            owner: "penso".into(),
            repo: "app".into(),
            ..Default::default()
        },
    );
    view.update(cx, |window, cx| {
        window.write_note(Some("ssh-devbox".into()), note, "/remote/wt-88".into(), cx);
    });
    cx.update(|_, cx| {
        let saved = view
            .read(cx)
            .worktree_origins
            .get("ssh-devbox", "/remote/wt-88")
            .unwrap();
        assert_eq!(saved.kind, Kind::PullRequest);
        assert_eq!(saved.number, 88);
        assert_eq!(saved.url, "https://github.com/penso/app/pull/88");
    });
}

#[gpui::test]
fn sidebar_origin_line_becomes_a_tab_stop_when_sidebar_region_is_focused(
    cx: &mut gpui::TestAppContext,
) {
    let (view, cx) = cx.add_window_view(connected);
    let issue = github_item("42", "Focusable sidebar origin", None);
    let issue_key = issue.key.canonical();
    let started = DateTime::parse_from_rfc3339("2026-10-05T01:00:00Z")
        .unwrap()
        .into();
    let run = Run {
        id: "run-focus".into(),
        item_key: issue_key.clone(),
        workspace: Some(Workspace {
            backend: Backend::Herdr,
            id: "w4".into(),
            host: None,
            path: None,
            branch: "worktree/sidebar-child".into(),
        }),
        agent: "claude".into(),
        model: None,
        state: RunState::Running,
        message: None,
        session_id: None,
        started_at: started,
        updated_at: started,
        owner: Owner::Sheprd,
    };
    let session = HerdrSession {
        checkout_token: None,
        adopted: None,
        run_id: "run-focus".into(),
        host: None,
        target: Some(ConnectTarget::Local),
        session: None,
        pane: Pane::Herdr1 {
            workspace_id: "w4".into(),
            pane_id: "p4".into(),
        },
        agent_name: "claude".into(),
        updated_at: started,
    };
    seed_orchestrator(&view, vec![issue], vec![run], vec![session], cx);
    cx.simulate_resize(size(px(1200.), px(700.)));
    cx.run_until_parked();

    // Activate Sidebar chrome focus region and verify Tab reaches the origin
    // button and Enter activates it (GPUI fires focused clicks on key-up).
    cx.update(|window, _| window.activate_window());
    let enter = gpui::Keystroke::parse("enter").unwrap();
    let mut activated = false;
    for steps in 1..=20 {
        cx.update(|window, cx| {
            view.update(cx, |view, cx| {
                window.focus(&view.sidebar_search.focus(cx), cx);
                view.chrome_region = Some(crate::window::chrome_focus::Region::Sidebar);
                cx.notify();
            });
            full_draw(window, cx).clear(cx);
        });
        for _ in 0..steps {
            cx.update(|window, cx| {
                window.focus_next(cx);
                full_draw(window, cx).clear(cx);
            });
        }
        cx.simulate_event(gpui::KeyDownEvent {
            keystroke: enter.clone(),
            is_held: false,
            prefer_character_input: false,
        });
        cx.simulate_event(gpui::KeyUpEvent {
            keystroke: enter.clone(),
        });
        cx.run_until_parked();
        if view.read_with(cx, |v, _| v.activity_panel() == ActivityPanel::Issues) {
            activated = true;
            break;
        }
    }
    assert!(
        activated,
        "sidebar origin line was not reachable by Tab + Enter"
    );
    cx.update(|_, cx| {
        let orch = view.read(cx).section_view().unwrap();
        assert_eq!(orch.read(cx).open_detail_key(), Some(issue_key.as_str()));
    });
}
