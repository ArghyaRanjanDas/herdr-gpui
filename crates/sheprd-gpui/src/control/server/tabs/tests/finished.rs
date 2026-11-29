//! Scoped tab listing, authoritative lifecycle evaluation, caller protection,
//! workspace/host isolation, revalidation between list and close, partial
//! success, focus preservation, and reply bounds for `tab close-finished`.
use super::*;
use crate::{
    browser::{Location, Scope, Store, TabId},
    control::protocol::tabs::AgentStatus,
    core_terminals::{Host, panes::Panes},
};
use sheprd_backend::{RunState, TerminalId, TerminalInfo};
use std::collections::HashMap;

mod evaluation;
mod local;
mod safety;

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
