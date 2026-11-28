//! Scoped tab listing, authoritative lifecycle evaluation, caller protection,
//! workspace/host isolation, revalidation between list and close, partial
//! success, focus preservation, and reply bounds for `tab close-finished`.
use super::*;
use crate::{
    browser::{Location, Scope, Store, TabId},
    control::protocol::{
        tabs::{AgentStatus, CloseFinishedSummary, PaneLifecycle, Reply, SkipReason, TabKind},
        work::{WorkOp, remote::Request as RemoteRequest},
    },
    core_terminals::{Host, panes::Panes},
    remote_work::Target,
};
use sheprd_backend::{Exit, RunState, TerminalId, TerminalInfo};
use std::collections::HashMap;

fn tid(name: &str) -> TerminalId {
    TerminalId::new(name).unwrap()
}

fn info_of(
    name: &str,
    agent: AgentStatus,
    state: RunState,
    reporter: Option<&str>,
    title: Option<&str>,
) -> TerminalInfo {
    TerminalInfo {
        agent,
        cwd: None,
        foreground: None,
        id: tid(name),
        labels: Default::default(),
        name: None,
        reporter: reporter.map(str::to_owned),
        state,
        title: title.map(str::to_owned),
    }
}

fn snapshot_map(list: Vec<TerminalInfo>) -> HashMap<TerminalId, TerminalInfo> {
    list.into_iter()
        .map(|info| (info.id.clone(), info))
        .collect()
}

fn remote_window(
    cx: &mut gpui::TestAppContext,
) -> (Entity<SheprdWindow>, &mut VisualTestContext, Scope, Scope) {
    let (view, cx) = cx.add_window_view(fixture_window);
    let (scope_a, scope_b) = cx.update(|_, cx| {
        view.update(cx, |view, _| {
            let target_a = sheprd_client::ConnectTarget::Ssh {
                target: "nobody@a.invalid".into(),
                session: "a".into(),
            };
            let target_b = sheprd_client::ConnectTarget::Ssh {
                target: "nobody@b.invalid".into(),
                session: "b".into(),
            };
            view.endpoints.push(crate::endpoint::Endpoint::new(
                "ssh:a".into(),
                "Host A".into(),
                target_a.clone(),
                true,
            ));
            view.endpoints.push(crate::endpoint::Endpoint::new(
                "ssh:b".into(),
                "Host B".into(),
                target_b.clone(),
                true,
            ));
            view.selected_endpoint = 1;
            view.live.snapshot = None;
            view.config.herdr_2_terminals = true;
            let scope_a = crate::browser::scope(&view.endpoints[1]);
            let scope_b = crate::browser::scope(&view.endpoints[2]);
            view.core_terminals.set_remote_hub_for_test(
                scope_a.clone(),
                target_a,
                crate::core_terminals::Hub::with_join(|_| {
                    Err(crate::core_terminals::Error::NotBundled)
                }),
            );
            view.core_terminals.set_remote_hub_for_test(
                scope_b.clone(),
                target_b,
                crate::core_terminals::Hub::with_join(|_| {
                    Err(crate::core_terminals::Error::NotBundled)
                }),
            );
            (scope_a, scope_b)
        })
    });
    (view, cx, scope_a, scope_b)
}

fn add_core_tab(
    view: &mut SheprdWindow,
    scope: &Scope,
    workspace: &str,
    panes: Panes,
    observe: bool,
    title: &str,
    cx: &mut App,
) -> TabId {
    let id = Store::update(cx, |store| {
        let id = store
            .open(
                scope.clone(),
                workspace,
                Some(Location::core_terminal(panes.clone(), observe)),
                None,
            )
            .unwrap();
        store.visited(id, None, Some(title));
        id
    });
    let host = Host::of(scope);
    view.core_terminals
        .show_panes_on_host_for_test(id, host, panes, observe);
    view.core_terminals
        .place_for_test(id, scope.clone(), workspace);
    id
}

#[gpui::test]
fn remote_list_and_close_finished_respect_authoritative_states_and_protect_caller(
    cx: &mut gpui::TestAppContext,
) {
    let (view, cx, scope_a, scope_b) = remote_window(cx);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            let ws1 = "kept-1";
            let ws2 = "kept-2";
            let caller_term = tid("t1");
            // Caller's own tab reports Done — MUST still be protected!
            let caller_tab = add_core_tab(
                view,
                &scope_a,
                ws1,
                Panes::single(caller_term.clone()),
                false,
                "Caller",
                cx,
            );
            // Single-pane definitively finished tab.
            let done_tab = add_core_tab(
                view,
                &scope_a,
                ws1,
                Panes::single(tid("t2")),
                false,
                "Done Agent",
                cx,
            );
            // Split tab where both panes are Done.
            let mut both_done = Panes::single(tid("t3"));
            both_done
                .split(
                    &tid("t3"),
                    crate::core_terminals::panes::Axis::Row,
                    tid("t4"),
                )
                .unwrap();
            let split_done_tab =
                add_core_tab(view, &scope_a, ws1, both_done, false, "Split Done", cx);
            // Split tab with mixed Done + Working.
            let mut mixed = Panes::single(tid("t5"));
            mixed
                .split(
                    &tid("t5"),
                    crate::core_terminals::panes::Axis::Row,
                    tid("t6"),
                )
                .unwrap();
            let mixed_tab = add_core_tab(view, &scope_a, ws1, mixed, false, "Mixed", cx);
            // Working tab with misleading title claiming DONE.
            let working_tab = add_core_tab(
                view,
                &scope_a,
                ws1,
                Panes::single(tid("t7")),
                false,
                "DONE - finished",
                cx,
            );
            // Blocked tab.
            let blocked_tab = add_core_tab(
                view,
                &scope_a,
                ws1,
                Panes::single(tid("t8")),
                false,
                "Blocked",
                cx,
            );
            // Idle tab (not definitively Done).
            let idle_tab = add_core_tab(
                view,
                &scope_a,
                ws1,
                Panes::single(tid("t9")),
                false,
                "Idle",
                cx,
            );
            // Unknown / plain shell tab with misleading title.
            let unknown_tab = add_core_tab(
                view,
                &scope_a,
                ws1,
                Panes::single(tid("t10")),
                false,
                "DONE shell",
                cx,
            );
            // Exited terminal (even if exit code 0, not a live Done agent).
            let exited_tab = add_core_tab(
                view,
                &scope_a,
                ws1,
                Panes::single(tid("t11")),
                false,
                "Exited",
                cx,
            );
            // Mirror tab watching t2 (even though t2 is Done, mirrors are skipped).
            let mirror_tab = Store::update(cx, |store| {
                let id = store
                    .open(
                        scope_a.clone(),
                        ws1,
                        Some(Location::core_terminal(Panes::single(tid("t2")), true)),
                        None,
                    )
                    .unwrap();
                store.visited(id, None, Some("Mirror"));
                id
            });
            // Non-terminal browser tab in same workspace.
            let web_tab = Store::update(cx, |store| {
                store
                    .open(scope_a.clone(), ws1, Some(web("https://a.test/")), None)
                    .unwrap()
            });
            // Finished tabs in OTHER workspace on same host and on OTHER host (same ws ID!).
            let other_ws_tab = add_core_tab(
                view,
                &scope_a,
                ws2,
                Panes::single(tid("t20")),
                false,
                "Other Workspace Secret",
                cx,
            );
            let other_host_tab = add_core_tab(
                view,
                &scope_b,
                ws1,
                Panes::single(tid("t2")),
                false,
                "Other Host Secret",
                cx,
            );

            let fresh = snapshot_map(vec![
                info_of(
                    "t1",
                    AgentStatus::Done,
                    RunState::Running,
                    Some("claude"),
                    None,
                ),
                info_of(
                    "t2",
                    AgentStatus::Done,
                    RunState::Running,
                    Some("claude"),
                    None,
                ),
                info_of(
                    "t3",
                    AgentStatus::Done,
                    RunState::Running,
                    Some("codex"),
                    None,
                ),
                info_of(
                    "t4",
                    AgentStatus::Done,
                    RunState::Running,
                    Some("codex"),
                    None,
                ),
                info_of(
                    "t5",
                    AgentStatus::Done,
                    RunState::Running,
                    Some("claude"),
                    None,
                ),
                info_of(
                    "t6",
                    AgentStatus::Working,
                    RunState::Running,
                    Some("claude"),
                    None,
                ),
                info_of(
                    "t7",
                    AgentStatus::Working,
                    RunState::Running,
                    Some("claude"),
                    Some("DONE"),
                ),
                info_of(
                    "t8",
                    AgentStatus::Blocked,
                    RunState::Running,
                    Some("claude"),
                    None,
                ),
                info_of(
                    "t9",
                    AgentStatus::Idle,
                    RunState::Running,
                    Some("claude"),
                    None,
                ),
                info_of(
                    "t10",
                    AgentStatus::Unknown,
                    RunState::Running,
                    None,
                    Some("DONE"),
                ),
                info_of(
                    "t11",
                    AgentStatus::Done,
                    RunState::Exited(Exit { code: Some(0) }),
                    Some("claude"),
                    None,
                ),
                info_of(
                    "t20",
                    AgentStatus::Done,
                    RunState::Running,
                    Some("claude"),
                    None,
                ),
            ]);

            let caller = Target {
                scope: &scope_a,
                tab: caller_tab,
                terminal: &caller_term,
                workspace: ws1,
            };

            // 1. Read-only tab list is strictly scoped to (scope_a, ws1) and exposes eligibility.
            let Response::Tab {
                reply: Reply::Tabs { tabs, omitted },
            } = view.serve_remote_work_with_snapshot(
                caller,
                RemoteRequest {
                    version: 1,
                    window: None,
                    operation: WorkOp::Tabs {},
                },
                Some(&fresh),
                window,
                cx,
            )
            else {
                panic!("expected tabs reply");
            };
            assert_eq!(omitted, 0);
            assert!(
                tabs.iter()
                    .all(|tab| tab.host == "ssh:a" && tab.workspace == ws1)
            );
            assert!(!tabs.iter().any(|tab| tab.id == u64::from(other_ws_tab)));
            assert!(!tabs.iter().any(|tab| tab.id == u64::from(other_host_tab)));
            let by_id = |id: TabId| tabs.iter().find(|tab| tab.id == u64::from(id)).unwrap();
            assert!(by_id(caller_tab).caller);
            assert_eq!(
                by_id(caller_tab).close_finished.as_ref().unwrap().reason,
                Some(SkipReason::CallerTab)
            );
            assert!(by_id(done_tab).close_finished.as_ref().unwrap().eligible);
            assert_eq!(by_id(done_tab).panes[0].agent.as_deref(), Some("claude"));
            assert_eq!(by_id(done_tab).panes[0].agent_status, AgentStatus::Done);
            assert_eq!(by_id(done_tab).panes[0].lifecycle, PaneLifecycle::Running);
            assert!(
                by_id(split_done_tab)
                    .close_finished
                    .as_ref()
                    .unwrap()
                    .eligible
            );
            assert_eq!(
                by_id(mixed_tab).close_finished.as_ref().unwrap().reason,
                Some(SkipReason::MixedStatus)
            );
            assert_eq!(
                by_id(working_tab).close_finished.as_ref().unwrap().reason,
                Some(SkipReason::AgentWorking)
            );
            assert_eq!(
                by_id(blocked_tab).close_finished.as_ref().unwrap().reason,
                Some(SkipReason::AgentBlocked)
            );
            assert_eq!(
                by_id(idle_tab).close_finished.as_ref().unwrap().reason,
                Some(SkipReason::AgentIdle)
            );
            assert_eq!(
                by_id(unknown_tab).close_finished.as_ref().unwrap().reason,
                Some(SkipReason::AgentUnknown)
            );
            assert_eq!(
                by_id(exited_tab).close_finished.as_ref().unwrap().reason,
                Some(SkipReason::NotRunning)
            );
            assert_eq!(
                by_id(mirror_tab).close_finished.as_ref().unwrap().reason,
                Some(SkipReason::MirrorTab)
            );
            assert_eq!(
                by_id(web_tab).close_finished.as_ref().unwrap().reason,
                Some(SkipReason::NotTerminalTab)
            );
            assert_eq!(by_id(web_tab).kind, TabKind::Web);

            // 2. Dry-run previews without closing anything.
            let Response::Tab {
                reply: Reply::ClosedFinished(dry),
            } = view.serve_remote_work_with_snapshot(
                caller,
                RemoteRequest {
                    version: 1,
                    window: None,
                    operation: WorkOp::CloseFinishedTabs {
                        ids: None,
                        dry_run: true,
                    },
                },
                Some(&fresh),
                window,
                cx,
            )
            else {
                panic!("expected close-finished reply");
            };
            assert!(dry.dry_run);
            assert_eq!(
                dry.closed.iter().map(|t| t.id).collect::<Vec<_>>(),
                [u64::from(done_tab), u64::from(split_done_tab)]
            );
            assert!(cx.global::<Store>().get(done_tab).is_some());
            assert!(cx.global::<Store>().get(split_done_tab).is_some());

            // 3. Real close-finished closes ONLY done_tab and split_done_tab,
            // preserving caller, all non-done tabs, and other workspaces/hosts.
            let Response::Tab {
                reply: Reply::ClosedFinished(summary),
            } = view.serve_remote_work_with_snapshot(
                caller,
                RemoteRequest {
                    version: 1,
                    window: None,
                    operation: WorkOp::CloseFinishedTabs {
                        ids: None,
                        dry_run: false,
                    },
                },
                Some(&fresh),
                window,
                cx,
            )
            else {
                panic!("expected close-finished reply");
            };
            assert!(!summary.dry_run);
            assert_eq!(
                summary.closed.iter().map(|t| t.id).collect::<Vec<_>>(),
                [u64::from(done_tab), u64::from(split_done_tab)]
            );
            let skip_reason = |id: TabId| {
                summary
                    .skipped
                    .iter()
                    .find(|t| t.id == u64::from(id))
                    .map(|t| t.reason)
            };
            assert_eq!(skip_reason(caller_tab), Some(SkipReason::CallerTab));
            assert_eq!(skip_reason(mixed_tab), Some(SkipReason::MixedStatus));
            assert_eq!(skip_reason(working_tab), Some(SkipReason::AgentWorking));
            assert_eq!(skip_reason(blocked_tab), Some(SkipReason::AgentBlocked));
            assert_eq!(skip_reason(idle_tab), Some(SkipReason::AgentIdle));
            assert_eq!(skip_reason(unknown_tab), Some(SkipReason::AgentUnknown));
            assert_eq!(skip_reason(exited_tab), Some(SkipReason::NotRunning));
            assert_eq!(skip_reason(mirror_tab), Some(SkipReason::MirrorTab));
            assert_eq!(skip_reason(web_tab), Some(SkipReason::NotTerminalTab));

            let store = cx.global::<Store>();
            assert!(store.get(done_tab).is_none());
            assert!(store.get(split_done_tab).is_none());
            for kept in [
                caller_tab,
                mixed_tab,
                working_tab,
                blocked_tab,
                idle_tab,
                unknown_tab,
                exited_tab,
                mirror_tab,
                web_tab,
                other_ws_tab,
                other_host_tab,
            ] {
                assert!(store.get(kept).is_some(), "tab {kept} must stay open");
            }
        });
    });
}

#[gpui::test]
fn state_change_between_list_and_close_and_foreign_ids_produce_safe_partial_success(
    cx: &mut gpui::TestAppContext,
) {
    let (view, cx, scope_a, scope_b) = remote_window(cx);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            let ws1 = "kept-1";
            let caller_term = tid("t1");
            let caller_tab = add_core_tab(
                view,
                &scope_a,
                ws1,
                Panes::single(caller_term.clone()),
                false,
                "Caller",
                cx,
            );
            let stays_done = add_core_tab(
                view,
                &scope_a,
                ws1,
                Panes::single(tid("t2")),
                false,
                "Stays Done",
                cx,
            );
            let resumes_work = add_core_tab(
                view,
                &scope_a,
                ws1,
                Panes::single(tid("t3")),
                false,
                "Resumes Work",
                cx,
            );
            let foreign_ws = add_core_tab(
                view,
                &scope_a,
                "kept-other",
                Panes::single(tid("t9")),
                false,
                "Secret Other Workspace",
                cx,
            );
            let foreign_host = add_core_tab(
                view,
                &scope_b,
                ws1,
                Panes::single(tid("t2")),
                false,
                "Secret Other Host",
                cx,
            );

            let caller = Target {
                scope: &scope_a,
                tab: caller_tab,
                terminal: &caller_term,
                workspace: ws1,
            };

            // At list time, both stays_done and resumes_work are Done.
            let initial = snapshot_map(vec![
                info_of(
                    "t1",
                    AgentStatus::Working,
                    RunState::Running,
                    Some("claude"),
                    None,
                ),
                info_of(
                    "t2",
                    AgentStatus::Done,
                    RunState::Running,
                    Some("claude"),
                    None,
                ),
                info_of(
                    "t3",
                    AgentStatus::Done,
                    RunState::Running,
                    Some("claude"),
                    None,
                ),
                info_of(
                    "t9",
                    AgentStatus::Done,
                    RunState::Running,
                    Some("claude"),
                    None,
                ),
            ]);
            let Response::Tab {
                reply: Reply::Tabs { tabs, .. },
            } = view.serve_remote_work_with_snapshot(
                caller,
                RemoteRequest {
                    version: 1,
                    window: None,
                    operation: WorkOp::Tabs {},
                },
                Some(&initial),
                window,
                cx,
            )
            else {
                panic!("expected tabs");
            };
            assert!(
                tabs.iter()
                    .find(|t| t.id == u64::from(resumes_work))
                    .unwrap()
                    .close_finished
                    .as_ref()
                    .unwrap()
                    .eligible
            );

            // Before close runs, t3 transitions back to Working!
            let updated = snapshot_map(vec![
                info_of(
                    "t1",
                    AgentStatus::Working,
                    RunState::Running,
                    Some("claude"),
                    None,
                ),
                info_of(
                    "t2",
                    AgentStatus::Done,
                    RunState::Running,
                    Some("claude"),
                    None,
                ),
                info_of(
                    "t3",
                    AgentStatus::Working,
                    RunState::Running,
                    Some("claude"),
                    None,
                ),
                info_of(
                    "t9",
                    AgentStatus::Done,
                    RunState::Running,
                    Some("claude"),
                    None,
                ),
            ]);
            // Caller passes explicit IDs including duplicate, changed tab, caller tab,
            // foreign workspace ID, foreign host ID, and nonexistent ID.
            let Response::Tab {
                reply:
                    Reply::ClosedFinished(CloseFinishedSummary {
                        closed, skipped, ..
                    }),
            } = view.serve_remote_work_with_snapshot(
                caller,
                RemoteRequest {
                    version: 1,
                    window: None,
                    operation: WorkOp::CloseFinishedTabs {
                        ids: Some(vec![
                            u64::from(stays_done),
                            u64::from(stays_done),
                            u64::from(resumes_work),
                            u64::from(caller_tab),
                            u64::from(foreign_ws),
                            u64::from(foreign_host),
                            999_999,
                        ]),
                        dry_run: false,
                    },
                },
                Some(&updated),
                window,
                cx,
            )
            else {
                panic!("expected summary");
            };

            // Partial success: only stays_done closed once; all others skipped safely.
            assert_eq!(closed.len(), 1);
            assert_eq!(closed[0].id, u64::from(stays_done));
            assert_eq!(skipped.len(), 5);
            let skip = |id: u64| skipped.iter().find(|s| s.id == id).unwrap();
            assert_eq!(
                skip(u64::from(resumes_work)).reason,
                SkipReason::AgentWorking
            );
            assert_eq!(skip(u64::from(caller_tab)).reason, SkipReason::CallerTab);
            // Foreign workspace/host IDs are refused without leaking titles.
            for foreign in [u64::from(foreign_ws), u64::from(foreign_host), 999_999] {
                let entry = skip(foreign);
                assert_eq!(entry.reason, SkipReason::NotInWorkspace);
                assert_eq!(entry.title, None, "must not disclose foreign tab titles");
            }
            let store = cx.global::<Store>();
            assert!(store.get(stays_done).is_none());
            assert!(store.get(resumes_work).is_some());
            assert!(store.get(caller_tab).is_some());
            assert!(store.get(foreign_ws).is_some());
            assert!(store.get(foreign_host).is_some());
        });
    });
}

#[gpui::test]
fn disconnected_core_never_closes_any_terminal_tab(cx: &mut gpui::TestAppContext) {
    let (view, cx, scope_a, _) = remote_window(cx);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            let ws1 = "kept-1";
            let caller_term = tid("t1");
            let caller_tab = add_core_tab(
                view,
                &scope_a,
                ws1,
                Panes::single(caller_term.clone()),
                false,
                "Caller",
                cx,
            );
            let stale_done = add_core_tab(
                view,
                &scope_a,
                ws1,
                Panes::single(tid("t2")),
                false,
                "Stale Done",
                cx,
            );
            // Even if remote.infos still caches an old Done record, without a
            // live connected core backend (or fresh snapshot), nothing closes.
            view.core_terminals.list_for_test(
                &scope_a,
                vec![info_of(
                    "t2",
                    AgentStatus::Done,
                    RunState::Running,
                    Some("claude"),
                    None,
                )],
            );
            let caller = Target {
                scope: &scope_a,
                tab: caller_tab,
                terminal: &caller_term,
                workspace: ws1,
            };
            let Response::Tab {
                reply: Reply::ClosedFinished(summary),
            } = view.serve_remote_work(
                caller,
                RemoteRequest {
                    version: 1,
                    window: None,
                    operation: WorkOp::CloseFinishedTabs {
                        ids: None,
                        dry_run: false,
                    },
                },
                window,
                cx,
            )
            else {
                panic!("expected summary");
            };
            assert!(summary.closed.is_empty());
            assert_eq!(
                summary
                    .skipped
                    .iter()
                    .find(|s| s.id == u64::from(stale_done))
                    .unwrap()
                    .reason,
                SkipReason::StatusUnknown
            );
            assert!(cx.global::<Store>().get(stale_done).is_some());
        });
    });
}

#[gpui::test]
fn remote_tab_listing_and_close_summary_stay_within_reply_budget(cx: &mut gpui::TestAppContext) {
    let (view, cx, scope_a, _) = remote_window(cx);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            let ws1 = "kept-1";
            let caller_term = tid("t0");
            let caller_tab = add_core_tab(
                view,
                &scope_a,
                ws1,
                Panes::single(caller_term.clone()),
                false,
                "Caller",
                cx,
            );
            let mut infos = vec![info_of(
                "t0",
                AgentStatus::Working,
                RunState::Running,
                Some("claude"),
                None,
            )];
            for index in 1..=90 {
                let term = format!("t{index}");
                let title = format!("Long Tab Title {index:02} {}", "x".repeat(120));
                add_core_tab(
                    view,
                    &scope_a,
                    ws1,
                    Panes::single(tid(&term)),
                    false,
                    &title,
                    cx,
                );
                infos.push(info_of(
                    &term,
                    AgentStatus::Working,
                    RunState::Running,
                    Some("claude"),
                    None,
                ));
            }
            let fresh = snapshot_map(infos);
            let caller = Target {
                scope: &scope_a,
                tab: caller_tab,
                terminal: &caller_term,
                workspace: ws1,
            };
            let list_response = view.serve_remote_work_with_snapshot(
                caller,
                RemoteRequest {
                    version: 1,
                    window: None,
                    operation: WorkOp::Tabs {},
                },
                Some(&fresh),
                window,
                cx,
            );
            assert!(crate::control::protocol::work::remote::encode_reply(&list_response).is_ok());
            let Response::Tab {
                reply: Reply::Tabs { tabs, omitted },
            } = list_response
            else {
                panic!("expected tabs");
            };
            assert!(!tabs.is_empty());
            assert!(omitted > 0);
            assert_eq!(tabs.len() + omitted, 91);

            let close_response = view.serve_remote_work_with_snapshot(
                caller,
                RemoteRequest {
                    version: 1,
                    window: None,
                    operation: WorkOp::CloseFinishedTabs {
                        ids: None,
                        dry_run: true,
                    },
                },
                Some(&fresh),
                window,
                cx,
            );
            assert!(crate::control::protocol::work::remote::encode_reply(&close_response).is_ok());
            let Response::Tab {
                reply: Reply::ClosedFinished(summary),
            } = close_response
            else {
                panic!("expected summary");
            };
            assert!(summary.omitted > 0);
        });
    });
}

#[gpui::test]
fn close_finished_preserves_focus_and_catches_unsaved_working_split(cx: &mut gpui::TestAppContext) {
    let (view, cx, scope_a, _) = remote_window(cx);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            let ws1 = "kept-1";
            let caller_term = tid("t1");
            let caller_tab = add_core_tab(
                view,
                &scope_a,
                ws1,
                Panes::single(caller_term.clone()),
                false,
                "Caller",
                cx,
            );
            let done_tab = add_core_tab(
                view,
                &scope_a,
                ws1,
                Panes::single(tid("t2")),
                false,
                "Done",
                cx,
            );
            // Store still has only single pane t3, while live layout gained
            // an unsaved split pane t4 that is Working!
            let unsaved_split_tab = Store::update(cx, |store| {
                let id = store
                    .open(
                        scope_a.clone(),
                        ws1,
                        Some(Location::core_terminal(Panes::single(tid("t3")), false)),
                        None,
                    )
                    .unwrap();
                store.visited(id, None, Some("Unsaved Split"));
                id
            });
            let mut live_panes = Panes::single(tid("t3"));
            live_panes
                .split(
                    &tid("t3"),
                    crate::core_terminals::panes::Axis::Row,
                    tid("t4"),
                )
                .unwrap();
            view.core_terminals.show_panes_on_host_for_test(
                unsaved_split_tab,
                Host::Remote(scope_a.clone()),
                live_panes,
                false,
            );
            view.core_terminals
                .place_for_test(unsaved_split_tab, scope_a.clone(), ws1);

            // Show caller_tab as active and focus the window's focus handle.
            view.show_browser_tab(caller_tab, window, cx);
            window.focus(&view.focus, cx);
            let focus_before = window.focused(cx);
            let selected_before = view.selected_endpoint;

            let fresh = snapshot_map(vec![
                info_of(
                    "t1",
                    AgentStatus::Working,
                    RunState::Running,
                    Some("claude"),
                    None,
                ),
                info_of(
                    "t2",
                    AgentStatus::Done,
                    RunState::Running,
                    Some("claude"),
                    None,
                ),
                info_of(
                    "t3",
                    AgentStatus::Done,
                    RunState::Running,
                    Some("claude"),
                    None,
                ),
                info_of(
                    "t4",
                    AgentStatus::Working,
                    RunState::Running,
                    Some("claude"),
                    None,
                ),
            ]);
            let caller = Target {
                scope: &scope_a,
                tab: caller_tab,
                terminal: &caller_term,
                workspace: ws1,
            };
            let Response::Tab {
                reply: Reply::ClosedFinished(summary),
            } = view.serve_remote_work_with_snapshot(
                caller,
                RemoteRequest {
                    version: 1,
                    window: None,
                    operation: WorkOp::CloseFinishedTabs {
                        ids: None,
                        dry_run: false,
                    },
                },
                Some(&fresh),
                window,
                cx,
            )
            else {
                panic!("expected summary");
            };
            assert_eq!(summary.closed.len(), 1);
            assert_eq!(summary.closed[0].id, u64::from(done_tab));
            assert_eq!(
                summary
                    .skipped
                    .iter()
                    .find(|s| s.id == u64::from(unsaved_split_tab))
                    .unwrap()
                    .reason,
                SkipReason::MixedStatus
            );
            assert!(cx.global::<Store>().get(unsaved_split_tab).is_some());
            assert_eq!(window.focused(cx), focus_before);
            assert_eq!(view.selected_endpoint, selected_before);
            assert!(view.menu.page.is_none());
        });
    });
}
