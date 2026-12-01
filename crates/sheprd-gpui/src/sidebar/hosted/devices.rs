//! Every device the sidebar lists, for a host's layout: its header (name,
//! connection, load, folded or not) and the rows under it, each with what
//! the window's own row shows, in the order and with the folds it shows them.
//! Rows come from each device's sessions, as the window's own sidebar reads
//! them: Herdr 1's workspaces, then those the app keeps for herdr-core.

use super::{hex, status_name};
use crate::sidebar::{cell::Fold, repository, row::shared_mark::SharedMark};
use crate::{
    config::status_bar::Detail,
    endpoint::Endpoint,
    session_model::Sessions,
    shared_checkout::HostSharing,
    sidebar::workspaces::{
        displayed_workspace_status, visible_workspace_entries, workspace_badge_with_saved_pr,
        workspace_entries, workspace_label, workspace_note,
    },
    window::SheprdWindow,
};
use gpui::App;
use serde_json::{Value, json};
use sheprd_session::{Keeper, Session, Workspace};
use std::{
    collections::HashSet,
    hash::{DefaultHasher, Hash, Hasher},
};

/// One row's place: its device, the repository it folds when it heads a
/// group of linked worktrees, and whether it shows as focused.
struct Place<'a> {
    index: usize,
    endpoint: &'a Endpoint,
    group: Option<String>,
    collapsed: &'a HashSet<String>,
    muted: bool,
    focused: bool,
    number: usize,
    /// The status its dot shows: a folded group's most urgent, when the
    /// config shows statuses inline, as the window's own row does.
    status: sheprd_client::protocol::AgentStatus,
    /// The main checkout it shares with another workspace, if it does.
    shared: Option<SharedMark>,
}

impl SheprdWindow {
    /// The window's folds and devices, as one number: equal numbers say no
    /// header or group was folded and no device's sessions changed. Read on
    /// every notification, so it allocates nothing.
    pub(super) fn hosted_devices_stamp(&self) -> u64 {
        let mut stamp = 0u64;
        let mut mix = |value: &dyn Fn(&mut DefaultHasher)| {
            let mut hasher = DefaultHasher::new();
            value(&mut hasher);
            // A sum, so the sets' order does not count.
            stamp = stamp.wrapping_add(hasher.finish());
        };
        let host_mark = self.sidebar_host_marks();
        for (index, endpoint) in self.endpoints.iter().enumerate() {
            let live = if index == self.selected_endpoint {
                &self.live
            } else {
                &endpoint.live
            };
            let snapshot = live
                .snapshot
                .as_ref()
                .map(|snapshot| std::sync::Arc::as_ptr(snapshot) as usize);
            mix(&|hasher| {
                (
                    index,
                    &endpoint.id,
                    endpoint.collapsed,
                    endpoint.enabled,
                    host_mark(endpoint, index == self.selected_endpoint),
                    self.config.show_repository_icons,
                    snapshot,
                )
                    .hash(hasher);
                live.status.is_connected().hash(hasher);
            });
            for key in &endpoint.collapsed_repos {
                mix(&|hasher| (index, key).hash(hasher));
            }
        }
        for key in &self.collapsed_repos {
            mix(&|hasher| ("local", key).hash(hasher));
        }
        // The workspaces the app keeps for herdr-core, and the one in front.
        let core = self
            .sessions(self.selected_endpoint)
            .core
            .as_ref()
            .map(|session| std::sync::Arc::as_ptr(session) as usize);
        let front = self.kept_in_front();
        mix(&|hasher| (core, front).hash(hasher));
        stamp
    }

    /// Each device the sidebar lists, in its order, with its rows.
    pub(super) fn hosted_devices(&self, cx: &App) -> Vec<Value> {
        let multi = self.endpoints.len() > 1;
        let host_mark = self.sidebar_host_marks();
        self.displayed_devices()
            .into_iter()
            .filter(|(_, endpoint)| self.device_visible(&endpoint.id))
            .map(|(index, endpoint)| {
                let selected = index == self.selected_endpoint;
                let live = if selected { &self.live } else { &endpoint.live };
                let host = crate::usage::Host::load_of(&endpoint.connection.target);
                // As the classic row: CPU and memory, and the GPU's line when
                // the sidebar shows it. `sidebar_load` chooses shares beside
                // the name, or lines under it with their graphs.
                let detail = self.config.sidebar_load;
                let (load, gpu) = (
                    self.config.show_system_load.then_some(detail),
                    self.config.show_sidebar_gpu_load.then_some(detail),
                );
                let load = host
                    .as_ref()
                    .filter(|_| load.is_some() || gpu.is_some())
                    .and_then(|host| self.system_load.get(host))
                    .map(|reading| crate::system_load::host_load(reading, &self.theme, load, gpu));
                let folded = multi && endpoint.collapsed;
                let sessions = self.sidebar_sessions(index, cx);
                let rows = if folded {
                    Vec::new()
                } else {
                    self.hosted_rows(index, endpoint, &sessions, cx)
                };
                let mark = host_mark(endpoint, selected);
                #[cfg(feature = "moonframe")]
                let groups = super::group_actions::for_endpoint(endpoint, cx).map(|groups| groups.entries().iter().map(|group| {
                    let hue = f32::from((group.id.as_u128() >> 112) as u16) / 65_536.;
                    let rgb = gpui::Rgba::from(gpui::Hsla { h: hue, s: 0.65, l: 0.55, a: 1. });
                    json!({"id":group.id, "name":group.name, "folded":group.folded,"color":hex(self.theme.ink(u32::from(rgb) >> 8))})
                }).collect::<Vec<_>>());
                #[cfg(not(feature = "moonframe"))]
                let groups: Option<Vec<Value>> = None;
                json!({
                    "wash": mark.wash.map(|wash| format!("#{:06x}{:02x}", wash.color, wash.alpha)),
                    "opacity": mark.opacity(),
                    "collapsed": folded,
                    "connected": live.status.is_connected(),
                    "enabled": endpoint.enabled,
                    "id": endpoint.id,
                    "label": endpoint.label,
                    "load": load,
                    // Whether the load takes lines of its own under the name.
                    "load_lines": detail == Detail::Detailed,
                    "removing": self.device_removing(endpoint),
                    "search": search_rows(endpoint, &sessions, cx),
                    "project_groups": groups,
                    "selected": selected,
                    "workspaces": rows,
                })
            })
            .collect()
    }

    /// Every workspace of the selected device, folded or not, in the
    /// sidebar's order, for what reads the focused one.
    pub(super) fn hosted_workspaces(&self, cx: &App) -> Vec<Value> {
        let Some(endpoint) = self.endpoints.get(self.selected_endpoint) else {
            return Vec::new();
        };
        let none = HashSet::new();
        let sessions = self.sidebar_sessions(self.selected_endpoint, cx);
        let silenced = self.silenced(endpoint, cx);
        let kept_front = self.kept_in_front();
        let mut number = 0;
        let mut rows = Vec::new();
        let sharing = HostSharing::of(&sessions);
        for (session_no, (keeper, session)) in sessions.keyed().enumerate() {
            let front = Sessions::front_of(keeper, session, kept_front);
            for (row, child) in workspace_entries(&session.workspaces) {
                let workspace = &session.workspaces[row];
                number += 1;
                let place = Place {
                    index: self.selected_endpoint,
                    endpoint,
                    group: None,
                    collapsed: &none,
                    muted: silenced.contains(&workspace.id),
                    focused: front == Some(workspace.id.as_str()),
                    number,
                    status: workspace.status,
                    shared: SharedMark::of(&sharing, session_no, row),
                };
                rows.push(self.hosted_row(workspace, child, &place, cx));
            }
        }
        rows
    }

    /// The workspaces of `endpoint` whose notifications are muted. Mutes are
    /// kept per Herdr 1 daemon; a device without one has none.
    fn silenced(&self, endpoint: &Endpoint, cx: &App) -> HashSet<String> {
        let index = self.endpoints.iter().position(|e| e.id == endpoint.id);
        let live = match index {
            Some(index) if index == self.selected_endpoint => &self.live,
            _ => &endpoint.live,
        };
        let Some(snapshot) = live.snapshot.as_deref() else {
            return HashSet::new();
        };
        let silenced = crate::notification_mutes::Mutes::silenced_in(cx, endpoint, snapshot);
        snapshot
            .workspaces
            .iter()
            .map(|workspace| &workspace.workspace_id)
            .filter(|id| silenced.workspace(id))
            .cloned()
            .collect()
    }

    /// A device's rows as its section lists them: each session's workspaces,
    /// linked worktrees under their checkout, and none of a folded group's.
    fn hosted_rows(
        &self,
        index: usize,
        endpoint: &Endpoint,
        sessions: &Sessions,
        cx: &App,
    ) -> Vec<Value> {
        let collapsed = if index == 0 {
            &self.collapsed_repos
        } else {
            &endpoint.collapsed_repos
        };
        let silenced = self.silenced(endpoint, cx);
        let selected = index == self.selected_endpoint;
        let kept_front = self.kept_in_front();
        let mut number = 0;
        let mut rows = Vec::new();
        let sharing = HostSharing::of(sessions);
        for (session_no, (keeper, session)) in sessions.keyed().enumerate() {
            let front = selected
                .then(|| Sessions::front_of(keeper, session, kept_front))
                .flatten();
            let folder_statuses = crate::sidebar::workspaces::FolderStatuses::of(
                &session.workspaces,
                collapsed,
                &self.config.sidebar_style.workspace_groups,
            );
            for (row, child, group) in visible_workspace_entries(
                &session.workspaces,
                collapsed,
                &self.config.sidebar_style.workspace_groups,
            ) {
                let workspace = &session.workspaces[row];
                number += 1;
                let place = Place {
                    index,
                    endpoint,
                    group,
                    collapsed,
                    muted: silenced.contains(&workspace.id),
                    focused: front == Some(workspace.id.as_str()),
                    number,
                    status: if self.config.usage.inline {
                        displayed_workspace_status(
                            &session.workspaces,
                            workspace,
                            collapsed,
                            &folder_statuses,
                        )
                    } else {
                        workspace.status
                    },
                    shared: SharedMark::of(&sharing, session_no, row),
                };
                rows.push(self.hosted_row(workspace, child, &place, cx));
            }
        }
        rows
    }

    /// One row: what the window's row shows, its device, and its fold.
    fn hosted_row(&self, workspace: &Workspace, child: bool, place: &Place<'_>, cx: &App) -> Value {
        let origin = self
            .workspace_origin(place.index, workspace, cx)
            .map(|origin| {
                json!({
                    "kind": origin.kind.as_str(),
                    "identifier": origin.identifier,
                    "title": origin.title,
                })
            });
        let closed = self.closed_project(&place.endpoint.id, &workspace.id, cx);
        let retained = closed.is_some();
        let saved_pr = closed.as_ref().and_then(|project| project.pr.as_ref());
        let note = workspace_note(
            workspace,
            crate::worktree_notes::Notes::of(cx),
            &place.endpoint.id,
        );
        let pr_view = self.endpoint_pr_view(place.index);
        let badge = workspace_badge_with_saved_pr(
            workspace,
            pr_view.as_ref().map(|view| (&self.menu.pr_cache, view)),
            saved_pr,
            // Only this computer's checkouts are probed; a remote one with
            // the same repository and branch is another checkout.
            (
                (place.index == 0).then_some(&self.git),
                self.config.sidebar_style.change_counts,
            ),
            (&self.teleport_marks, &place.endpoint.id),
            (note, place.muted),
            &self.theme,
        );
        let (ahead, behind) = workspace.ahead_behind.unwrap_or((0, 0));
        let tree = workspace.worktree.as_ref();
        let tile = repository::name(workspace)
            .filter(|_| self.config.show_repository_icons)
            .map(|name| {
                let tile = repository::Tile::new(name, &self.theme);
                json!({
                    "letters": tile.letters.as_str(),
                    "background": hex(tile.background),
                    "foreground": hex(tile.foreground),
                })
            });
        let counts = badge.as_ref().and_then(|badge| badge.counts.as_ref());
        let pr = badge.as_ref().and_then(|badge| badge.pr.as_ref());
        let collapsed = place
            .group
            .as_ref()
            .is_some_and(|key| place.collapsed.contains(key));
        #[cfg(feature = "moonframe")]
        let group = super::group_actions::for_endpoint(place.endpoint, cx);
        #[cfg(feature = "moonframe")]
        let project_key = group.and_then(|_| super::group_actions::project_key(workspace));
        #[cfg(feature = "moonframe")]
        let (membership, session) = (
            group.and_then(|g| g.group_of(project_key?)),
            group.and_then(|g| g.workspace_group(std::path::Path::new(&workspace.cwd))),
        );
        #[cfg(not(feature = "moonframe"))]
        let (membership, session): (Option<uuid::Uuid>, Option<uuid::Uuid>) = (None, None);
        #[cfg(not(feature = "moonframe"))]
        let project_key: Option<&str> = None;
        json!({
            "project_key": project_key,
            "local_folder": (place.endpoint.id == crate::endpoint::LOCAL && !place.endpoint.connection.target.is_remote() && (workspace.keeper == Keeper::App || self.local_git_endpoint(place.index)) && !retained).then_some(&workspace.cwd),
            "project_group": membership, "group_session": session,
            "added": counts.map(|counts| counts.additions.clone()),
            "agent_status": status_name(place.status),
            "ahead": ahead,
            "behind": behind,
            "branch": workspace.branch,
            "child": child,
            "collapsed": collapsed,
            "fold_glyph": place.group.as_ref().map(|_| Fold::glyph(collapsed)),
            "dirty": badge.as_ref().is_some_and(|badge| badge.dirty),
            "endpoint": place.endpoint.id,
            "focused": place.focused,
            "group": place.group,
            "id": workspace.id,
            "kept": workspace.keeper == Keeper::App,
            "label": workspace_label(workspace, child),
            "linked": tree.is_some_and(|tree| tree.linked),
            "local_counts": counts.is_some_and(|counts| counts.local),
            "muted": place.muted,
            "note": note,
            "number": place.number,
            "origin": origin,
            "pr": pr.map(|pr| pr.number.clone()),
            // The number's color says the pull request's state, as the row's
            // own badge does.
            "pr_color": pr.map(|pr| hex(pr.color)),
            "retained": retained,
            "removed": counts.map(|counts| counts.deletions.clone()),
            "repo": tree.map(|tree| tree.label.clone()),
            "repo_tile": tile,
            "repo_key": tree.map(|tree| tree.key.clone()),
            "teleported": badge.as_ref().is_some_and(|badge| badge.teleported),
            // On a main checkout another workspace shares: `checkout`, or
            // `contended` while agents work in both, with the other's name.
            "shared_checkout": place.shared.as_ref().map(|shared| shared.sharing.name()),
            "shared_with": place.shared.as_ref().map(|shared| shared.partner.as_str()),
        })
    }
}

/// Every workspace of a device, folded or not, with what the sidebar's search
/// matches: its name, its branch and the note on its checkout, as the
/// window's own search reads them.
fn search_rows(endpoint: &Endpoint, sessions: &Sessions, cx: &App) -> Vec<Value> {
    let notes = crate::worktree_notes::Notes::of(cx);
    sessions
        .each()
        .flat_map(|session: &Session| {
            workspace_entries(&session.workspaces)
                .into_iter()
                .map(move |(row, child)| (&session.workspaces[row], child))
        })
        .map(|(workspace, child)| {
            json!({
                "agent_status": status_name(workspace.status),
                "branch": workspace.branch,
                "endpoint": endpoint.id,
                "id": workspace.id,
                "label": workspace_label(workspace, child),
                "note": workspace_note(workspace, notes, &endpoint.id),
            })
        })
        .collect()
}
