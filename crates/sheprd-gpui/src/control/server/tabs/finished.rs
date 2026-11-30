//! Scoped tab inspection and narrowly scoped closing of definitively finished
//! Herdr 2 agent tabs. Shared by both the local control socket (`sheprd tab`)
//! and the remote Herdr 2 shim (`remote_work`).
use super::closed;
use crate::{
    SheprdWindow,
    browser::{Location, Scope, Store, Tab, TabId},
    control::{
        protocol::{
            Caller, ErrorCode, MAX_MESSAGE, Response,
            tabs::{
                ARRIVE_WAIT_SECONDS, AgentStatus, CloseFinishedSummary, ClosedTab,
                MAX_CLOSE_FINISHED_IDS, PaneLifecycle, Reply, SkipReason, SkippedTab,
                TabCloseEligibility, TabInfo, TabPaneInfo,
            },
            work::remote::MAX_REPLY,
        },
        server::{Watches, not_found, socket, target, window_for},
    },
    core_terminals::Host,
};
use gpui::{App, Context, Window};
use sheprd_backend::{RunState, TerminalId, TerminalInfo};
use std::{
    collections::{HashMap, HashSet},
    sync::mpsc::{TryRecvError, sync_channel},
    time::{Duration, Instant},
};

/// Room for local control socket replies, well under [`MAX_MESSAGE`].
const LOCAL_BUDGET: usize = MAX_MESSAGE - 4096;
/// Room for remote label replies, well under [`MAX_REPLY`].
pub(crate) const REMOTE_BUDGET: usize = MAX_REPLY - 1024;

/// Authoritative caller space identity derived from the window and transport,
/// never from caller-supplied JSON fields.
#[derive(Clone, Copy)]
pub(crate) struct SpaceCaller<'a> {
    pub scope: &'a Scope,
    pub workspace: &'a str,
    pub caller_tab: Option<TabId>,
    pub caller_terminal: Option<&'a TerminalId>,
}

/// Authoritative per-pane snapshot derived only from live core info.
fn pane_info(
    terminal: &TerminalId,
    info: Option<&TerminalInfo>,
    caller_terminal: Option<&TerminalId>,
) -> TabPaneInfo {
    let (lifecycle, exit_code) = match info.map(|info| info.state) {
        Some(RunState::Running) => (PaneLifecycle::Running, None),
        Some(RunState::Lost) => (PaneLifecycle::Lost, None),
        Some(RunState::Exited(exit)) => (PaneLifecycle::Exited, exit.code),
        None => (PaneLifecycle::Unknown, None),
    };
    TabPaneInfo {
        backend: Some(
            sheprd_backend::TerminalBackend::owner(terminal)
                .name()
                .into(),
        ),
        id: terminal.as_str().to_owned(),
        caller: caller_terminal == Some(terminal),
        agent: info.and_then(sheprd_core_client::agent_name),
        agent_status: info.map_or(AgentStatus::Unknown, |info| info.agent),
        lifecycle,
        exit_code,
    }
}

fn pane_status_name(status: AgentStatus) -> &'static str {
    match status {
        AgentStatus::Idle => "idle",
        AgentStatus::Working => "working",
        AgentStatus::Blocked => "blocked",
        AgentStatus::Done => "done",
        AgentStatus::Unknown => "unknown",
    }
}

fn describe_panes(panes: &[TabPaneInfo]) -> String {
    panes
        .iter()
        .map(|pane| {
            format!(
                "{}={}/{}",
                pane.id,
                pane_status_name(pane.agent_status),
                pane.lifecycle.name()
            )
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn pane_non_done_reason(pane: &TabPaneInfo) -> Option<SkipReason> {
    if pane.lifecycle == PaneLifecycle::Running && pane.agent_status == AgentStatus::Done {
        return None;
    }
    Some(match pane.lifecycle {
        PaneLifecycle::Unknown => SkipReason::StatusUnknown,
        PaneLifecycle::Lost | PaneLifecycle::Exited => SkipReason::NotRunning,
        PaneLifecycle::Running => match pane.agent_status {
            AgentStatus::Blocked => SkipReason::AgentBlocked,
            AgentStatus::Working => SkipReason::AgentWorking,
            AgentStatus::Idle => SkipReason::AgentIdle,
            AgentStatus::Unknown => SkipReason::AgentUnknown,
            AgentStatus::Done => return None,
        },
    })
}

fn reason_priority(reason: SkipReason) -> u8 {
    match reason {
        SkipReason::AgentBlocked => 6,
        SkipReason::AgentWorking => 5,
        SkipReason::AgentIdle => 4,
        SkipReason::NotRunning => 3,
        SkipReason::StatusUnknown => 2,
        SkipReason::AgentUnknown => 1,
        _ => 0,
    }
}

/// Evaluates whether `tab` may be closed by `tab close-finished`, using only
/// authoritative lifecycle and agent status — never title text or elapsed time.
pub(crate) fn evaluate_close_finished(
    tab: &Tab,
    mirror: bool,
    panes: &[TabPaneInfo],
    caller_tab: Option<TabId>,
    caller_terminal: Option<&TerminalId>,
) -> Result<(), (SkipReason, String)> {
    let is_caller = caller_tab == Some(tab.id)
        || panes.iter().any(|pane| pane.caller)
        || caller_terminal.is_some_and(|id| panes.iter().any(|pane| pane.id == id.as_str()));
    if is_caller {
        return Err((
            SkipReason::CallerTab,
            SkipReason::CallerTab.message().to_owned(),
        ));
    }
    if !matches!(tab.location, Some(Location::CoreTerminal { .. })) {
        return Err((
            SkipReason::NotTerminalTab,
            SkipReason::NotTerminalTab.message().to_owned(),
        ));
    }
    if mirror {
        return Err((
            SkipReason::MirrorTab,
            SkipReason::MirrorTab.message().to_owned(),
        ));
    }
    if panes.is_empty() {
        return Err((
            SkipReason::NoPanes,
            SkipReason::NoPanes.message().to_owned(),
        ));
    }
    let mut done_count = 0usize;
    let mut blocking_reason: Option<SkipReason> = None;
    for pane in panes {
        match pane_non_done_reason(pane) {
            None => done_count += 1,
            Some(reason) => {
                if blocking_reason
                    .is_none_or(|best| reason_priority(reason) > reason_priority(best))
                {
                    blocking_reason = Some(reason);
                }
            }
        }
    }
    if done_count == panes.len() {
        return Ok(());
    }
    let summary = describe_panes(panes);
    if done_count > 0 {
        return Err((
            SkipReason::MixedStatus,
            format!("{} ({summary})", SkipReason::MixedStatus.message()),
        ));
    }
    let reason = blocking_reason.unwrap_or(SkipReason::AgentUnknown);
    Err((reason, format!("{} ({summary})", reason.message())))
}

/// Live terminal info for `terminal` on `host`, preferring a freshly fetched
/// authoritative snapshot when available, and returning `None` whenever the
/// host's core does not answer.
fn lookup_info<'a>(
    view: &'a SheprdWindow,
    host: &Host,
    terminal: &TerminalId,
    fresh: Option<&'a HashMap<TerminalId, TerminalInfo>>,
) -> Option<&'a TerminalInfo> {
    if let Some(fresh) = fresh {
        return fresh.get(terminal);
    }
    if !terminal.is_tmux()
        && view
            .core_terminals
            .host_backend(host)
            .is_some_and(|backend| backend.core().is_lost())
    {
        return None;
    }
    view.core_terminals.reported(host, terminal)
}

/// Collects the authoritative pane set and mirror flag of `tab` across both
/// this window's live layout and `Store`'s saved `tab.location`. Merging both
/// guarantees that neither an unsaved local split nor a newer split saved into
/// `Store` by another window before this window refreshes can be hidden.
fn tab_core_pane_ids(view: &SheprdWindow, tab: &Tab) -> (bool, Vec<TerminalId>) {
    let live = view.core_terminals.tab_layout(tab.id);
    let saved = match &tab.location {
        Some(Location::CoreTerminal { panes, observe, .. }) => Some((panes, *observe)),
        _ => None,
    };
    let mirror =
        live.is_some_and(|(_, observe)| observe) || saved.is_some_and(|(_, observe)| observe);
    let mut ids = Vec::new();
    let mut seen = HashSet::new();
    for (panes, _) in live.into_iter().chain(saved) {
        for terminal in panes.terminals() {
            if seen.insert(terminal.clone()) {
                ids.push(terminal.clone());
            }
        }
    }
    (mirror, ids)
}

/// Reads the live panes and observer flag of `tab` across both this window's
/// in-memory layout and `Store`'s saved layout.
fn tab_core_panes(
    view: &SheprdWindow,
    tab: &Tab,
    fresh: Option<&HashMap<TerminalId, TerminalInfo>>,
    caller_terminal: Option<&TerminalId>,
) -> (bool, Vec<TabPaneInfo>) {
    let host = Host::of(&tab.scope);
    let (mirror, ids) = tab_core_pane_ids(view, tab);
    let list = ids
        .iter()
        .map(|terminal| {
            pane_info(
                terminal,
                lookup_info(view, &host, terminal, fresh),
                caller_terminal,
            )
        })
        .collect();
    (mirror, list)
}

/// Builds an enriched [`TabInfo`] for `tab` within a caller's space.
pub(super) fn tab_info_in_space(
    view: &SheprdWindow,
    tab: &Tab,
    caller_tab: Option<TabId>,
    caller_terminal: Option<&TerminalId>,
    fresh: Option<&HashMap<TerminalId, TerminalInfo>>,
) -> TabInfo {
    let mut info = super::info(tab);
    let (mirror, panes) = tab_core_panes(view, tab, fresh, caller_terminal);
    if !panes.is_empty() {
        info.location = Some(
            panes
                .iter()
                .map(|pane| pane.id.as_str())
                .collect::<Vec<_>>()
                .join(","),
        );
    }
    let eligibility = evaluate_close_finished(tab, mirror, &panes, caller_tab, caller_terminal);
    let is_caller = caller_tab == Some(tab.id) || panes.iter().any(|pane| pane.caller);
    info.caller = is_caller;
    info.mirror = mirror;
    info.panes = panes;
    info.close_finished = Some(match eligibility {
        Ok(()) => TabCloseEligibility {
            eligible: true,
            reason: None,
        },
        Err((reason, _)) => TabCloseEligibility {
            eligible: false,
            reason: Some(reason),
        },
    });
    info
}

/// Read-only tab listing strictly scoped to `space`, bounded to `budget` bytes.
pub(crate) fn list_in_space(
    view: &SheprdWindow,
    space: SpaceCaller<'_>,
    pages_only: bool,
    budget: usize,
    fresh: Option<&HashMap<TerminalId, TerminalInfo>>,
    cx: &App,
) -> Response {
    let all: Vec<TabInfo> = cx
        .try_global::<Store>()
        .map(|store| {
            store
                .in_workspace(space.scope, space.workspace)
                .map(|tab| {
                    tab_info_in_space(view, tab, space.caller_tab, space.caller_terminal, fresh)
                })
                .filter(|tab| !pages_only || tab.kind.is_page())
                .collect()
        })
        .unwrap_or_default();
    let total = all.len();
    let mut used = 0usize;
    let tabs: Vec<TabInfo> = all
        .into_iter()
        .take_while(|tab| {
            used += serde_json::to_vec(tab).map_or(budget, |json| json.len() + 1);
            used <= budget
        })
        .collect();
    let omitted = total - tabs.len();
    Response::Tab {
        reply: Reply::Tabs { tabs, omitted },
    }
}

/// Closes a tab without stealing keyboard focus or changing the user's active
/// group when another tab or control holds focus.
fn close_preserving_focus(
    view: &mut SheprdWindow,
    id: TabId,
    window: &mut Window,
    cx: &mut Context<SheprdWindow>,
) {
    let previous_focus = window.focused(cx);
    let previous_group = view.active_group();
    let previous_focus_wanted = view.core_terminals.focus_wanted();
    let closed_held_focus = view.core_terminals.tab_holds_focus(id, window, cx);
    view.close_browser_tab(id, window, cx);
    if !closed_held_focus {
        if let Some(group) = previous_group
            && let Some(layout) = view.ensure_layout()
            && layout.slots().any(|slot| slot.id == group)
        {
            layout.activate(group);
        }
        view.core_terminals.set_focus_wanted(previous_focus_wanted);
        if let Some(focus) = previous_focus {
            window.focus(&focus, cx);
        }
    }
}

/// Fits a [`CloseFinishedSummary`] within `budget` bytes, preserving every
/// closed entry where possible and counting any dropped entries in `omitted`.
fn bound_summary(mut summary: CloseFinishedSummary, budget: usize) -> CloseFinishedSummary {
    let fits = |summary: &CloseFinishedSummary| {
        serde_json::to_vec(summary).is_ok_and(|json| json.len() <= budget)
    };
    while !fits(&summary) {
        if summary.skipped.pop().is_some() || summary.closed.pop().is_some() {
            summary.omitted += 1;
        } else {
            break;
        }
    }
    summary
}

/// Revalidates every candidate tab immediately before closing against a freshly
/// fetched `fresh` snapshot — never cached core or tmux status — and closes
/// only tabs in `space` proven definitively finished by authoritative lifecycle
/// state.
#[allow(clippy::too_many_arguments)]
pub(crate) fn close_finished_in_space(
    view: &mut SheprdWindow,
    space: SpaceCaller<'_>,
    ids: Option<Vec<u64>>,
    dry_run: bool,
    budget: usize,
    fresh: &HashMap<TerminalId, TerminalInfo>,
    window: &mut Window,
    cx: &mut Context<SheprdWindow>,
) -> Response {
    let candidates: Vec<u64> = match ids {
        Some(raw) => {
            if raw.is_empty() {
                return Response::error(
                    ErrorCode::InvalidRequest,
                    "Give at least one tab ID, or omit IDs to check all tabs in this workspace",
                );
            }
            if raw.len() > MAX_CLOSE_FINISHED_IDS {
                return Response::error(
                    ErrorCode::InvalidRequest,
                    format!("At most {MAX_CLOSE_FINISHED_IDS} tab IDs may be given at once"),
                );
            }
            let mut seen = HashSet::with_capacity(raw.len());
            raw.into_iter().filter(|id| seen.insert(*id)).collect()
        }
        None => cx
            .try_global::<Store>()
            .map(|store| {
                store
                    .in_workspace(space.scope, space.workspace)
                    .map(|tab| u64::from(tab.id))
                    .collect()
            })
            .unwrap_or_default(),
    };

    let mut closed = Vec::new();
    let mut skipped = Vec::new();

    for id in candidates {
        // Re-read from the store immediately before deciding on this tab.
        let tab = cx
            .try_global::<Store>()
            .and_then(|store| store.get(TabId::from(id)).cloned())
            .filter(|tab| tab.scope == *space.scope && tab.workspace_id == space.workspace);
        let Some(tab) = tab else {
            // Never reveal titles or metadata for tabs outside the caller's space.
            skipped.push(SkippedTab {
                id,
                title: None,
                reason: SkipReason::NotInWorkspace,
                detail: SkipReason::NotInWorkspace.message().to_owned(),
            });
            continue;
        };
        let (mirror, panes) = tab_core_panes(view, &tab, Some(fresh), space.caller_terminal);
        match evaluate_close_finished(
            &tab,
            mirror,
            &panes,
            space.caller_tab,
            space.caller_terminal,
        ) {
            Ok(()) => {
                let pane_ids: Vec<String> = panes.into_iter().map(|pane| pane.id).collect();
                if !dry_run {
                    close_preserving_focus(view, tab.id, window, cx);
                }
                closed.push(ClosedTab {
                    id,
                    title: tab.title,
                    panes: pane_ids,
                });
            }
            Err((reason, detail)) => {
                skipped.push(SkippedTab {
                    id,
                    title: Some(tab.title),
                    reason,
                    detail,
                });
            }
        }
    }

    if !dry_run && !closed.is_empty() {
        view.sync_core_views(cx);
        view.end_closed_core_terminals(cx);
    }

    let summary = bound_summary(
        CloseFinishedSummary {
            workspace: space.workspace.to_owned(),
            host: space.scope.as_str().to_owned(),
            dry_run,
            closed,
            skipped,
            omitted: 0,
        },
        budget,
    );
    Response::Tab {
        reply: Reply::ClosedFinished(summary),
    }
}

/// Resolves a local control socket caller's authoritative `(scope, workspace,
/// caller_tab, caller_terminal)` inside `view`.
pub(super) fn resolve_local_space(
    view: &SheprdWindow,
    caller: &Caller,
    cx: &App,
) -> Result<(Scope, String, Option<TabId>, Option<TerminalId>), Response> {
    let target = target(caller);
    let focused_kept = (target.workspace.is_none()
        && target.terminal.is_none()
        && target.pane.is_none()
        && target.daemon.is_none())
    .then(|| {
        view.kept_in_front()
            .map(|id| (view.selected_endpoint, id.to_owned()))
    })
    .flatten();
    let (index, workspace) = focused_kept
        .or_else(|| {
            target
                .strictness()
                .iter()
                .find_map(|strict| view.control_target(&target, *strict))
        })
        .ok_or_else(|| match &caller.workspace_id {
            Some(id) => Response::error(
                ErrorCode::WorkspaceNotFound,
                format!("No Sheprd window shows workspace {id}"),
            ),
            None => not_found("The window shows no workspace"),
        })?;
    let scope = crate::browser::scope(&view.endpoints[index]);
    let caller_terminal = caller
        .terminal_id
        .as_deref()
        .and_then(|id| TerminalId::new(id).ok());
    let caller_tab = caller_terminal.as_ref().and_then(|terminal| {
        cx.try_global::<Store>()?
            .in_workspace(&scope, &workspace)
            .find_map(|tab| {
                let (mirror, panes) = tab_core_pane_ids(view, tab);
                (!mirror && panes.iter().any(|id| id == terminal)).then_some(tab.id)
            })
    });
    Ok((scope, workspace, caller_tab, caller_terminal))
}

/// Local control socket handler for `tab list --workspace`.
pub(in crate::control::server) fn list_local_workspace(
    caller: &Caller,
    pages: bool,
    cx: &mut App,
) -> Response {
    let handle = match window_for(caller, cx) {
        Ok(handle) => handle,
        Err(response) => return response,
    };
    handle
        .read_with(cx, |view, cx| {
            let (scope, workspace, caller_tab, caller_terminal) =
                match resolve_local_space(view, caller, cx) {
                    Ok(resolved) => resolved,
                    Err(response) => return response,
                };
            list_in_space(
                view,
                SpaceCaller {
                    scope: &scope,
                    workspace: &workspace,
                    caller_tab,
                    caller_terminal: caller_terminal.as_ref(),
                },
                pages,
                LOCAL_BUDGET,
                None,
                cx,
            )
        })
        .unwrap_or_else(|_| closed())
}

/// Local control socket handler for `tab close-finished`. When the caller's
/// host core is connected, refreshes its terminal inventory on a worker thread
/// before revalidating and closing so state changes since the last poll are caught.
pub(in crate::control::server) fn close_finished_local(
    caller: Caller,
    ids: Option<Vec<u64>>,
    dry_run: bool,
    incoming: socket::Incoming,
    watches: &mut Watches,
    cx: &mut App,
) {
    let handle = match window_for(&caller, cx) {
        Ok(handle) => handle,
        Err(response) => {
            incoming.respond(response);
            return;
        }
    };
    let resolved = handle.read_with(cx, |view, cx| {
        let (scope, workspace, caller_tab, caller_terminal) =
            resolve_local_space(view, &caller, cx)?;
        let host = Host::of(&scope);
        let backend = view
            .core_terminals
            .host_backend(&host)
            .filter(|backend| !backend.core().is_lost())
            .cloned();
        Ok((scope, workspace, caller_tab, caller_terminal, host, backend))
    });
    let (scope, workspace, caller_tab, caller_terminal, host, backend) = match resolved {
        Ok(Ok(value)) => value,
        Ok(Err(response)) => {
            incoming.respond(response);
            return;
        }
        Err(_) => {
            incoming.respond(closed());
            return;
        }
    };
    let Some(backend) = backend else {
        // Core is not connected: pass an empty live snapshot so neither cached
        // core nor cached tmux status can ever permit closing any terminal tab.
        let empty = HashMap::new();
        let response = handle
            .update(cx, |view, window, cx| {
                close_finished_in_space(
                    view,
                    SpaceCaller {
                        scope: &scope,
                        workspace: &workspace,
                        caller_tab,
                        caller_terminal: caller_terminal.as_ref(),
                    },
                    ids,
                    dry_run,
                    LOCAL_BUDGET,
                    &empty,
                    window,
                    cx,
                )
            })
            .unwrap_or_else(|_| closed());
        incoming.respond(response);
        return;
    };

    let (send, receive) = sync_channel(1);
    let spawned = std::thread::Builder::new()
        .name("close-finished-refresh".into())
        .spawn(move || {
            let result = (|| {
                let listed = backend.core().list(false)?;
                listed
                    .terminals
                    .iter()
                    .map(sheprd_core_client::terminal_info)
                    .collect::<sheprd_core_client::Result<Vec<_>>>()
            })();
            let _ = send.send(result);
        });
    if let Err(error) = spawned {
        tracing::warn!(%error, "Could not start close-finished refresh worker");
        incoming.respond(Response::error(
            ErrorCode::Failed,
            "Could not refresh terminal status before closing tabs",
        ));
        return;
    }

    let mut ids = Some(ids);
    let wait = Duration::from_secs(ARRIVE_WAIT_SECONDS);
    let expired = Response::error(
        ErrorCode::Timeout,
        "Timed out refreshing terminal status from host core",
    );
    watches.add(
        incoming,
        wait,
        move |cx| match receive.try_recv() {
            Ok(Ok(fresh)) => {
                let ids = ids.take().flatten();
                let response = handle
                    .update(cx, |view, window, cx| {
                        // Re-resolve the caller after the async refresh in case
                        // the workspace or caller tab changed in the meantime.
                        let (now_scope, now_workspace, now_tab, now_terminal) =
                            match resolve_local_space(view, &caller, cx) {
                                Ok(resolved) => resolved,
                                Err(response) => return response,
                            };
                        if now_scope != scope || now_workspace != workspace {
                            return Response::error(
                                ErrorCode::WorkspaceNotFound,
                                "The caller's workspace changed before closing finished tabs",
                            );
                        }
                        view.core_terminals
                            .apply_core_list(&host, fresh.clone(), Instant::now());
                        let map: HashMap<TerminalId, TerminalInfo> = fresh
                            .into_iter()
                            .map(|info| (info.id.clone(), info))
                            .collect();
                        close_finished_in_space(
                            view,
                            SpaceCaller {
                                scope: &now_scope,
                                workspace: &now_workspace,
                                caller_tab: now_tab.or(caller_tab),
                                caller_terminal: now_terminal.as_ref().or(caller_terminal.as_ref()),
                            },
                            ids,
                            dry_run,
                            LOCAL_BUDGET,
                            &map,
                            window,
                            cx,
                        )
                    })
                    .unwrap_or_else(|_| closed());
                Some(response)
            }
            Ok(Err(_)) | Err(TryRecvError::Disconnected) => Some(Response::error(
                ErrorCode::Busy,
                "Could not read live terminal status from host core",
            )),
            Err(TryRecvError::Empty) => None,
        },
        expired,
        cx,
    );
}
