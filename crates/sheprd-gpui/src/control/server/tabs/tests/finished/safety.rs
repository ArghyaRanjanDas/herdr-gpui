//! Revalidation, partial success, reply bounds, focus preservation, and
//! multi-window split reconciliation tests for `tab close-finished`.
use super::*;
use crate::{
    control::protocol::{
        tabs::{CloseFinishedSummary, Reply, SkipReason},
        work::{WorkOp, remote::Request as RemoteRequest},
    },
    remote_work::Target,
};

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

#[gpui::test]
fn newer_store_working_split_blocks_close_before_window_refresh(cx: &mut gpui::TestAppContext) {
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
            // This window still holds stale single-pane layout [t3], while
            // another window already saved a newer working split [t3, t4] into Store!
            let tab = add_core_tab(
                view,
                &scope_a,
                ws1,
                Panes::single(tid("t3")),
                false,
                "Shared Split",
                cx,
            );
            let mut store_panes = Panes::single(tid("t3"));
            store_panes
                .split(
                    &tid("t3"),
                    crate::core_terminals::panes::Axis::Row,
                    tid("t4"),
                )
                .unwrap();
            Store::update(cx, |store| {
                store.visited(tab, Some(Location::core_terminal(store_panes, false)), None);
            });

            let fresh = snapshot_map(vec![
                info_of(
                    "t1",
                    AgentStatus::Working,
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
            assert!(summary.closed.is_empty());
            assert_eq!(
                summary
                    .skipped
                    .iter()
                    .find(|s| s.id == u64::from(tab))
                    .unwrap()
                    .reason,
                SkipReason::MixedStatus
            );
            assert!(cx.global::<Store>().get(tab).is_some());
        });
    });
}
