//! Local control socket regression tests for caller protection when both
//! `workspace_id` and `terminal_id` are present, and refusal of cached tmux
//! status when no live refresh occurred.
use super::*;
use crate::control::{
    protocol::{
        Caller,
        tabs::{Reply, SkipReason, TabOp},
    },
    server::{
        Watches,
        tabs::finished::{
            SpaceCaller, close_finished_in_space, list_local_workspace, resolve_local_space,
        },
    },
};

#[gpui::test]
fn local_caller_tab_stays_protected_when_workspace_id_is_also_set(cx: &mut gpui::TestAppContext) {
    let (view, cx) = window(cx);
    let (scope, caller_tab, done_tab) = cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            let scope = crate::browser::scope(&view.endpoints[0]);
            let caller_tab = add_core_tab(
                view,
                &scope,
                "w0",
                Panes::single(tid("t1")),
                false,
                "Local Caller",
                cx,
            );
            let done_tab = add_core_tab(
                view,
                &scope,
                "w0",
                Panes::single(tid("t2")),
                false,
                "Local Done",
                cx,
            );
            (scope, caller_tab, done_tab)
        })
    });
    // Local Herdr 2 terminals opened inside a Herdr workspace carry BOTH
    // workspace_id and terminal_id in Caller.
    let caller = Caller {
        workspace_id: Some("w0".into()),
        terminal_id: Some("t1".into()),
        ..Caller::default()
    };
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
    ]);
    cx.cx.update(|cx| {
        let Response::Tab {
            reply: Reply::Tabs { tabs, .. },
        } = list_local_workspace(&caller, false, cx)
        else {
            panic!("expected tabs");
        };
        let listed_caller = tabs
            .iter()
            .find(|tab| tab.id == u64::from(caller_tab))
            .unwrap();
        assert!(listed_caller.caller);
        assert_eq!(
            listed_caller.close_finished.as_ref().unwrap().reason,
            Some(SkipReason::CallerTab)
        );
    });
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            let (resolved_scope, resolved_ws, resolved_tab, resolved_terminal) =
                resolve_local_space(view, &caller, cx).unwrap();
            assert_eq!(resolved_scope, scope);
            assert_eq!(resolved_ws, "w0");
            assert_eq!(resolved_tab, Some(caller_tab));
            assert_eq!(resolved_terminal, Some(tid("t1")));
            let Response::Tab {
                reply: Reply::ClosedFinished(summary),
            } = close_finished_in_space(
                view,
                SpaceCaller {
                    scope: &resolved_scope,
                    workspace: &resolved_ws,
                    caller_tab: resolved_tab,
                    caller_terminal: resolved_terminal.as_ref(),
                },
                None,
                false,
                60_000,
                &fresh,
                window,
                cx,
            )
            else {
                panic!("expected summary");
            };
            assert_eq!(
                summary.closed.iter().map(|t| t.id).collect::<Vec<_>>(),
                [u64::from(done_tab)]
            );
            assert_eq!(
                summary
                    .skipped
                    .iter()
                    .find(|s| s.id == u64::from(caller_tab))
                    .unwrap()
                    .reason,
                SkipReason::CallerTab
            );
            assert!(cx.global::<Store>().get(caller_tab).is_some());
            assert!(cx.global::<Store>().get(done_tab).is_none());
        });
    });
}

#[gpui::test]
fn cached_tmux_done_status_never_permits_closing_without_fresh_refresh(
    cx: &mut gpui::TestAppContext,
) {
    let (view, cx) = window(cx);
    let tmux_id = "tmux-00000000-0000-0000-0000-000000000001";
    let tmux_tid = tid(tmux_id);
    assert!(tmux_tid.is_tmux());
    let tmux_tab = cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            let scope = crate::browser::scope(&view.endpoints[0]);
            let tab = add_core_tab(
                view,
                &scope,
                "w0",
                Panes::single(tmux_tid.clone()),
                false,
                "Cached Tmux Done",
                cx,
            );
            // Populate cached tmux status with Done + tmux_available = true,
            // with no connected core backend.
            view.core_terminals.show_for_test(
                tab,
                Panes::single(tmux_tid.clone()),
                false,
                vec![info_of(
                    tmux_id,
                    AgentStatus::Done,
                    RunState::Running,
                    Some("claude"),
                    None,
                )],
            );
            view.core_terminals
                .set_tmux_available_for_test(&Host::Local, true);
            assert_eq!(
                view.core_terminals
                    .reported(&Host::Local, &tmux_tid)
                    .map(|info| info.agent),
                Some(AgentStatus::Done)
            );
            tab
        })
    });

    let address = socket::test_address();
    let server = socket::Server::bind(&address.path).unwrap();
    let (call, incoming, waiting) = queued(
        &server,
        TabOp::CloseFinished {
            ids: None,
            dry_run: false,
        },
        Caller {
            workspace_id: Some("w0".into()),
            ..Caller::default()
        },
    );
    let mut watches = Watches::default();
    cx.cx.update(|cx| serve(call, incoming, &mut watches, cx));
    let Response::Tab {
        reply: Reply::ClosedFinished(summary),
    } = waiting.join().unwrap().unwrap()
    else {
        panic!("expected close-finished summary");
    };
    assert!(
        summary.closed.is_empty(),
        "stale cached tmux status must never close a tab"
    );
    assert_eq!(
        summary
            .skipped
            .iter()
            .find(|s| s.id == u64::from(tmux_tab))
            .unwrap()
            .reason,
        SkipReason::StatusUnknown
    );
    cx.cx
        .update(|cx| assert!(cx.global::<Store>().get(tmux_tab).is_some()));
}
