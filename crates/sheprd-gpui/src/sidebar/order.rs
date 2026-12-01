//! The order the sidebar lists workspaces and agents in, which the previous,
//! next, and numbered shortcuts step through, as Herdr's TUI steps through
//! its own sidebar: every listed host's rows, top to bottom.

use super::{
    Listed,
    agents::{groups::Groups, listed::listed_agents, panel_agents},
    visible_workspace_entries,
};
use crate::{SheprdWindow, controls::Command, state::LiveState};
use gpui::{App, Context, Window};
use sheprd_client::protocol::ClientShellSnapshot;
use std::sync::Arc;

/// A listed row: its host, by endpoint index, and the workspace or agent
/// pane it shows.
pub(crate) type Row<'a> = (usize, &'a str);

/// A listed workspace row: its host, by endpoint index, and the workspace.
/// Owned, as a host's sessions are built for the asking.
pub(crate) type WorkspaceRow = (usize, String);

impl SheprdWindow {
    /// The sessions the Spaces list draws, with projects whose final Herdr 1
    /// tab closed kept as selectable rows until their folder is opened again.
    pub(crate) fn sidebar_sessions(
        &self,
        index: usize,
        cx: &App,
    ) -> crate::session_model::Sessions {
        let mut sessions = self.sessions(index);
        let Some(endpoint) = self.endpoints.get(index) else {
            return sessions;
        };
        if endpoint.id != crate::endpoint::LOCAL || endpoint.connection.target.is_remote() {
            return sessions;
        }
        let scope = crate::browser::scope(endpoint);
        let Some(store) = cx.try_global::<crate::browser::Store>() else {
            return sessions;
        };
        let mut projects = store
            .closed_projects(&scope)
            .filter(|project| {
                !sessions.each().any(|session| {
                    session
                        .workspaces
                        .iter()
                        .any(|workspace| workspace.cwd == project.cwd)
                })
            })
            .peekable();
        if projects.peek().is_none() {
            return sessions;
        }
        let mut local = sessions.herdr_1.as_deref().cloned().unwrap_or_default();
        local
            .workspaces
            .extend(projects.map(|project| project.workspace()));
        sessions.herdr_1 = Some(Arc::new(local));
        sessions
    }

    pub(super) fn live_workspace_count(
        &self,
        rows: &[sheprd_session::Workspace],
        cx: &App,
    ) -> usize {
        let endpoint = &self.endpoints[self.selected_endpoint].id;
        rows.iter()
            .position(|row| self.is_closed_project_row(endpoint, &row.id, cx))
            .unwrap_or(rows.len())
    }

    pub(crate) fn sidebar_fold_key(&self, id: &str, cx: &App) -> Option<String> {
        let sessions = self.sidebar_sessions(self.selected_endpoint, cx);
        let session = sessions.each().find(|s| s.workspace(id).is_some())?;
        visible_workspace_entries(
            &session.workspaces,
            &Default::default(),
            &self.config.sidebar_style.workspace_groups,
        )
        .into_iter()
        .find(|(i, _, _)| session.workspaces[*i].id == id)?
        .2
    }

    /// The retained project record for `id`, if it is a closed folder row.
    pub(crate) fn closed_project(
        &self,
        endpoint: &str,
        id: &str,
        cx: &App,
    ) -> Option<crate::browser::ClosedProject> {
        let endpoint = self.endpoints.iter().find(|host| host.id == endpoint)?;
        let scope = crate::browser::scope(endpoint);
        cx.try_global::<crate::browser::Store>()
            .and_then(|store| store.closed_project(&scope, id))
            .cloned()
    }

    /// Whether `id` names a retained project rather than a live daemon space.
    pub(crate) fn is_closed_project_row(&self, endpoint: &str, id: &str, cx: &App) -> bool {
        self.closed_project(endpoint, id, cx).is_some()
    }

    /// Opens a retained project from its Spaces row, or focuses a live space.
    pub(crate) fn activate_sidebar_workspace(
        &mut self,
        endpoint: &str,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let project = self
            .endpoints
            .iter()
            .find(|host| host.id == endpoint)
            .and_then(|host| {
                let scope = crate::browser::scope(host);
                cx.try_global::<crate::browser::Store>()
                    .and_then(|store| store.closed_project(&scope, id))
                    .cloned()
            });
        if let Some(project) = project {
            if !self.select_endpoint(endpoint, cx) {
                return false;
            }
            if let Err(error) = self.open_named_project_at(
                std::path::PathBuf::from(project.cwd),
                project.label,
                window,
                cx,
            ) {
                self.show_flash(crate::window::Flash::warning(error.to_string()), cx);
            }
            return true;
        }
        self.navigate_endpoint(endpoint, crate::NavigationTarget::Workspace(id), cx)
    }

    /// Each host the sidebar lists, with the live state it draws from.
    pub(super) fn listed_lives(&self) -> impl Iterator<Item = (usize, &LiveState)> {
        self.displayed_devices()
            .into_iter()
            .filter(|(_, endpoint)| endpoint.enabled && self.device_visible(&endpoint.id))
            .map(|(index, endpoint)| {
                let live = if index == self.selected_endpoint {
                    &self.live
                } else {
                    &endpoint.live
                };
                (index, live)
            })
    }

    /// Each host the sidebar lists, with the snapshot it draws from.
    fn listed_hosts(&self) -> impl Iterator<Item = (usize, &ClientShellSnapshot)> {
        self.listed_lives()
            .filter_map(|(index, live)| live.snapshot.as_deref().map(|snapshot| (index, snapshot)))
    }

    /// The workspace rows the sidebar shows: a folded group or host hides
    /// its rows here too.
    pub(crate) fn sidebar_workspaces(&self, cx: &App) -> Vec<WorkspaceRow> {
        let multi = self.endpoints.len() > 1;
        self.listed_lives()
            .map(|(index, _)| index)
            .filter(|index| {
                let endpoint = &self.endpoints[*index];
                !(multi && (endpoint.collapsed || self.device_tag_folded(&endpoint.id)))
            })
            .flat_map(|index| {
                let collapsed = if index == 0 {
                    &self.collapsed_repos
                } else {
                    &self.endpoints[index].collapsed_repos
                };
                let sessions = self.sidebar_sessions(index, cx);
                sessions
                    .each()
                    .flat_map(|session| {
                        visible_workspace_entries(
                            &session.workspaces,
                            collapsed,
                            &self.config.sidebar_style.workspace_groups,
                        )
                        .into_iter()
                        .map(|(row, _, _)| (index, session.workspaces[row].id.clone()))
                        .collect::<Vec<_>>()
                    })
                    .collect::<Vec<_>>()
            })
            .collect()
    }

    /// The agents the panel paints, by host index, in its order: every
    /// listed host's Herdr 1 and Herdr 2 agents.
    /// Painting and stepping both read it, so a shortcut lands on the row
    /// below. A picked coordinator group narrows it for both to its Herdr 1
    /// agents, which alone name coordinators.
    pub(crate) fn panel_agents(&self) -> Vec<(usize, Listed<'_>)> {
        let lives: Vec<_> = self.listed_lives().collect();
        let (Some(groups), Some(group)) = (self.agent_groups(), self.agent_group_filter()) else {
            // Every listed host's Herdr 2 agents: this computer's, and those
            // of saved hosts whose workspaces the app keeps.
            let cores: Vec<_> = lives
                .iter()
                .filter_map(|(index, _)| self.listed_core_agents(*index))
                .collect();
            // Favorites go first whatever the sort; a picked group keeps its
            // coordinator first instead.
            return self.favorites_first(listed_agents(lives, cores, self.agent_sort));
        };
        let rows = panel_agents(lives, self.agent_sort);
        let hosts: Vec<_> = self.listed_hosts().collect();
        groups
            .narrow(
                group,
                rows.into_iter().filter_map(|(index, agent)| {
                    let (_, snapshot) = hosts.iter().find(|(host, _)| *host == index)?;
                    Some((index, agent, *snapshot))
                }),
            )
            .into_iter()
            .filter_map(|(index, agent)| {
                let (_, snapshot) = hosts.iter().find(|(host, _)| *host == index)?;
                Some((index, Listed::Herdr1 { agent, snapshot }))
            })
            .collect()
    }

    /// The suffix that names coordinators, while the agents panel is there to
    /// show groups: the other placements have no header to say a filter is on.
    fn panel_coordinator_suffix(&self) -> Option<&str> {
        let panel = self.config.show_agents
            && self.config.agents_placement == crate::config::AgentsPlacement::Panel
            && self.config.layout.mode.lists_workspaces();
        panel
            .then_some(self.config.sidebar_style.coordinator_suffix.as_deref())
            .flatten()
    }

    /// The coordinator groups of every listed host, or None while the agents
    /// panel offers none.
    pub(crate) fn agent_groups(&self) -> Option<Groups<'_>> {
        let suffix = self.panel_coordinator_suffix()?;
        let sessions = self
            .listed_hosts()
            .flat_map(|(_, snapshot)| snapshot.agents.iter().map(move |agent| (agent, snapshot)));
        Some(Groups::new(suffix, sessions, self.agent_group.as_deref()))
    }

    /// The group the agents panel is narrowed to.
    pub(super) fn agent_group_filter(&self) -> Option<&str> {
        self.panel_coordinator_suffix()?;
        self.agent_group.as_deref()
    }

    /// The agent panel's rows, whether or not the panel is shown, as Herdr
    /// steps through its agents either way.
    #[cfg(test)]
    pub(crate) fn sidebar_agents(&self) -> Vec<Row<'_>> {
        self.panel_agents()
            .into_iter()
            .map(|(index, agent)| (index, agent.id()))
            .collect()
    }
}

/// Which row a sidebar step lands on. `current` is the focused row, if the
/// sidebar lists it; `selected` is the selected host. Previous and next wrap
/// around, and start from an end when nothing listed is focused. A numbered
/// workspace counts only the selected host's rows and a numbered agent every
/// host's, as Herdr numbers them.
pub(crate) fn step(
    rows: &[Row<'_>],
    current: Option<usize>,
    selected: usize,
    command: Command,
) -> Option<usize> {
    let len = rows.len();
    if len == 0 {
        return None;
    }
    match command {
        Command::PreviousWorkspace | Command::PreviousAgent => {
            Some(current.map_or(len - 1, |index| (index + len - 1) % len))
        }
        Command::NextWorkspace | Command::NextAgent => {
            Some(current.map_or(0, |index| (index + 1) % len))
        }
        Command::WorkspaceNumber(number) => rows
            .iter()
            .enumerate()
            .filter(|(_, (host, _))| *host == selected)
            .nth(usize::from(number).checked_sub(1)?)
            .map(|(index, _)| index),
        Command::AgentNumber(number) => {
            let index = usize::from(number).checked_sub(1)?;
            (index < len).then_some(index)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_wrap_and_start_from_an_end() {
        let rows = [(0, "a"), (0, "b"), (1, "c")];
        for (command, current, expected) in [
            (Command::NextWorkspace, Some(0), Some(1)),
            (Command::NextWorkspace, Some(2), Some(0)),
            (Command::NextWorkspace, None, Some(0)),
            (Command::PreviousWorkspace, Some(0), Some(2)),
            (Command::PreviousWorkspace, Some(2), Some(1)),
            (Command::PreviousWorkspace, None, Some(2)),
            (Command::NextAgent, Some(1), Some(2)),
            (Command::PreviousAgent, None, Some(2)),
        ] {
            assert_eq!(step(&rows, current, 0, command), expected, "{command:?}");
        }
        for command in [Command::NextWorkspace, Command::PreviousAgent] {
            assert_eq!(step(&[], None, 0, command), None);
        }
        assert_eq!(step(&rows, Some(0), 0, Command::Tab), None);
    }

    #[test]
    fn numbers_count_from_one() {
        let rows = [(0, "a"), (1, "b"), (0, "c"), (1, "d")];
        // A numbered workspace counts the selected host's rows only.
        assert_eq!(step(&rows, None, 0, Command::WorkspaceNumber(2)), Some(2));
        assert_eq!(step(&rows, None, 1, Command::WorkspaceNumber(1)), Some(1));
        assert_eq!(step(&rows, None, 1, Command::WorkspaceNumber(3)), None);
        assert_eq!(step(&rows, None, 0, Command::WorkspaceNumber(0)), None);
        // A numbered agent counts every host's.
        assert_eq!(step(&rows, None, 0, Command::AgentNumber(4)), Some(3));
        assert_eq!(step(&rows, None, 0, Command::AgentNumber(5)), None);
        assert_eq!(step(&rows, None, 0, Command::AgentNumber(0)), None);
    }
}
