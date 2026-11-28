//! Exhaustive lifecycle, agent-status, mirror, non-terminal, caller-protection,
//! and host/workspace isolation coverage for `tab close-finished`.
use super::*;
use crate::{
    control::protocol::{
        tabs::{PaneLifecycle, Reply, SkipReason, TabKind},
        work::{WorkOp, remote::Request as RemoteRequest},
    },
    remote_work::Target,
};
use sheprd_backend::Exit;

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
