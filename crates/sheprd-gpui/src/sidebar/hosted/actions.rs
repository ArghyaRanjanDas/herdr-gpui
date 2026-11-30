//! What a host's layout asks of the window, and how the window does it: each
//! goes through the code the window's own controls call, so a host's row,
//! menu, or fold behaves as the window's own.

use super::{super::ActivityPanel, panel_id};
use crate::{controls::Command, navigation::NavigationTarget, window::SheprdWindow};
use gpui::{Context, Window};

/// What a host's layout asks of the window. A device is named by its
/// endpoint id; none means the selected one.
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    /// Scrolls the chat in `pane` to the prompt `entry`, a tick of its turns.
    ChatTurn { pane: String, entry: u64 },
    /// Runs a command by its name in the catalog, as a shortcut does.
    Command(String),
    #[cfg(feature = "moonframe")]
    CreateProjectGroup(String),
    #[cfg(feature = "moonframe")]
    RemoveProjectGroup(uuid::Uuid),
    #[cfg(feature = "moonframe")]
    ToggleProjectGroup(uuid::Uuid),
    #[cfg(feature = "moonframe")]
    OpenProjectGroup(uuid::Uuid),
    #[cfg(feature = "moonframe")]
    AssignProjectGroup {
        workspace: String,
        group: Option<uuid::Uuid>,
    },

    /// Acts on a line of the device picker: its place among the lines the
    /// keys reach, and the key that says it is still the same line.
    DeviceLine {
        ordinal: usize,
        key: String,
        action: crate::menu::LineAction,
    },
    /// Opens the device picker from the footer, or closes it.
    DevicePicker,
    /// Closes the device picker, as a click outside it or Escape does.
    DevicePickerDismiss,
    /// A key the open device picker took: `up`, `down`, `left`, `right`,
    /// `enter`, `space`, `backspace`, or `escape`.
    DevicePickerKey(String),
    /// Opens the Devices overview, as the picker's activity card does.
    DevicesOverview,
    /// Opens or closes the note on a workspace's checkout, at the pointer.
    EditNote {
        endpoint: Option<String>,
        workspace: String,
    },
    /// Folds every repository's linked worktrees on every listed device, or
    /// unfolds them all.
    FoldAll(bool),
    /// Focuses the pane with this id.
    FocusPane {
        endpoint: Option<String>,
        pane: String,
    },
    /// Focuses the workspace with this id.
    FocusWorkspace {
        endpoint: Option<String>,
        workspace: String,
    },
    /// Opens the window's own menu at the pointer, as a right click on its
    /// row does.
    Menu(Menu),
    /// Opens the pull request the build's worktree is for.
    OpenBuildPullRequest,
    /// Moves a workspace of the selected device before `target`, or after it
    /// with `after`, as dropping its row there does.
    MoveWorkspace {
        workspace: String,
        target: String,
        after: bool,
    },
    /// Shows the activity panel with this id, as its button does.
    Panel(String),
    /// Selects a device, as a click on its header does.
    SelectDevice(String),
    /// Resizes the sidebar as its edge is dragged: `dx` pixels from where the
    /// press was. A double press puts back the default width.
    SidebarWidth { phase: Drag, dx: f32 },
    /// Switches the agents list between grouped and by priority.
    ToggleAgentSort,
    /// Opens the usage panel of the provider with this id, as a click on
    /// its status bar segment does.
    Usage(String),
    /// Reads usage again, as the status bar's refresh button does.
    UsageRefresh,
    /// Folds or unfolds a device's header.
    ToggleDevice(String),
    /// Folds or unfolds a repository's linked worktrees.
    ToggleRepository {
        endpoint: Option<String>,
        key: String,
    },
}

/// Where a drag of the sidebar's edge is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Drag {
    /// The press; `reset` on a double press.
    Down {
        reset: bool,
    },
    Move,
    Up,
}

thread_local! {
    /// The sidebar's width when its edge was pressed, which a drag adds to.
    static WIDTH_AT_PRESS: std::cell::Cell<Option<f32>> = const { std::cell::Cell::new(None) };
}

/// The window's menus a host's row opens.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Menu {
    /// An agent's pane menu.
    Agent {
        endpoint: Option<String>,
        pane: String,
    },
    /// A device's menu.
    Device(String),
    /// A workspace's popover: its details, actions, and pull request.
    Workspace {
        endpoint: Option<String>,
        workspace: String,
    },
}

impl SheprdWindow {
    /// The endpoint id `endpoint` names, the selected one when none.
    fn hosted_endpoint(&self, endpoint: Option<String>) -> Option<String> {
        endpoint.or_else(|| {
            self.endpoints
                .get(self.selected_endpoint)
                .map(|endpoint| endpoint.id.clone())
        })
    }

    /// Does what a host's layout asked. An id no longer shown is ignored: it
    /// came from a state a moment old.
    pub(crate) fn hosted_action(
        &mut self,
        action: Action,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let pointer = window.mouse_position();
        match action {
            Action::ChatTurn { pane, entry } => self.go_to_chat_turn(&pane, entry, cx),
            Action::Command(name) => {
                let found = sheprd_commands::COMMANDS
                    .iter()
                    .find(|info| info.name == name);
                if let Some(info) = found {
                    let command: Command = info.command;
                    self.command(command, window, cx);
                }
            }
            Action::DeviceLine {
                ordinal,
                key,
                action,
            } => self.hosted_picker_line(ordinal, &key, action, window, cx),
            Action::DevicePicker => self.hosted_picker_toggle(window, cx),
            Action::DevicePickerDismiss => self.hosted_picker_dismiss(window, cx),
            Action::DevicePickerKey(key) => self.hosted_picker_key(&key, window, cx),
            Action::DevicesOverview => self.open_devices_overview(window, cx),
            #[cfg(feature = "moonframe")]
            Action::CreateProjectGroup(name) => self.create_project_group(&name, cx),
            #[cfg(feature = "moonframe")]
            Action::RemoveProjectGroup(id) => self.remove_project_group(id, cx),
            #[cfg(feature = "moonframe")]
            Action::ToggleProjectGroup(id) => self.toggle_project_group(id, cx),
            #[cfg(feature = "moonframe")]
            Action::OpenProjectGroup(id) => self.open_project_group(id, window, cx),
            #[cfg(feature = "moonframe")]
            Action::AssignProjectGroup { workspace, group } => {
                self.assign_project_group(&workspace, group, cx);
            }
            Action::EditNote {
                endpoint,
                workspace,
            } => {
                if let Some(endpoint) = self.hosted_endpoint(endpoint) {
                    self.edit_worktree_note(&endpoint, &workspace, pointer, window, cx);
                }
            }
            Action::FoldAll(fold) => self.fold_all_repositories(fold, cx),
            Action::FocusPane { endpoint, pane } => {
                if let Some(endpoint) = self.hosted_endpoint(endpoint) {
                    self.focus_listed_agent(&endpoint, &pane, window, cx);
                }
            }
            Action::FocusWorkspace {
                endpoint,
                workspace,
            } => {
                if let Some(endpoint) = self.hosted_endpoint(endpoint) {
                    self.activate_sidebar_workspace(&endpoint, &workspace, window, cx);
                }
                // As a click on the window's own row does: typing goes to the
                // terminals shown, not to the layout's row that was clicked.
                window.focus(&self.focus, cx);
            }
            Action::Menu(menu) => self.hosted_menu(menu, pointer, window, cx),
            Action::MoveWorkspace {
                workspace,
                target,
                after,
            } => {
                if !self.is_closed_project_row(crate::endpoint::LOCAL, &workspace, cx)
                    && !self.is_closed_project_row(crate::endpoint::LOCAL, &target, cx)
                {
                    self.move_workspace_to(&workspace, &target, after, cx);
                }
            }
            Action::OpenBuildPullRequest => {
                let pr = env!("HERDR_BUILD_PR");
                if !pr.is_empty() {
                    cx.open_url(&crate::worktree_banner::pull_request_url(pr));
                }
            }
            Action::Panel(id) => {
                let panel = ActivityPanel::ALL
                    .iter()
                    .copied()
                    .find(|panel| panel_id(*panel) == id);
                if let Some(panel) = panel {
                    self.select_activity_panel(panel, window, cx);
                }
            }
            Action::SelectDevice(id) => {
                self.select_endpoint(&id, cx);
                window.focus(&self.focus, cx);
            }
            Action::SidebarWidth { phase, dx } => self.drag_sidebar_edge(phase, dx, window, cx),
            Action::ToggleAgentSort => {
                self.agent_sort = self.agent_sort.toggled();
                self.agent_sort_modified = true;
                self.save_chrome();
                cx.notify();
            }
            Action::ToggleDevice(id) => self.toggle_device(&id, cx),
            Action::Usage(id) => self.open_hosted_usage(&id, pointer.x, window, cx),
            Action::UsageRefresh => self.refresh_hosted_usage(cx),
            Action::ToggleRepository { endpoint, key } => {
                if let Some(endpoint) = self.hosted_endpoint(endpoint) {
                    self.toggle_repository(&endpoint, &key, cx);
                }
            }
        }
    }

    /// Shows the agent the agents list lists as `id` on `endpoint`, as a click
    /// on its row does: a Herdr 1 pane, or a herdr-core terminal in its tab.
    /// An id no longer listed is still tried as a Herdr 1 pane.
    fn focus_listed_agent(
        &mut self,
        endpoint: &str,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let target = self
            .panel_agents()
            .into_iter()
            .find(|(index, agent)| {
                agent.id() == id
                    && self
                        .endpoints
                        .get(*index)
                        .is_some_and(|listed| listed.id == endpoint)
            })
            .map(|(_, agent)| agent.target());
        match target {
            Some(target) => self.open_listed_agent(endpoint, &target, window, cx),
            None => {
                self.navigate_endpoint(endpoint, NavigationTarget::Pane(id), cx);
                window.focus(&self.focus, cx);
            }
        }
    }

    /// Opens `menu` at `anchor`, after showing what it is for, as a right
    /// click on the window's own row does.
    fn hosted_menu(
        &mut self,
        menu: Menu,
        anchor: gpui::Point<gpui::Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match menu {
            Menu::Agent { endpoint, pane } => {
                if let Some(endpoint) = self.hosted_endpoint(endpoint) {
                    self.open_agent_menu(&endpoint, &pane, anchor, window, cx);
                }
            }
            Menu::Device(id) => self.open_host_menu(&id, anchor, window, cx),
            Menu::Workspace {
                endpoint,
                workspace,
            } => {
                let Some(endpoint) = self.hosted_endpoint(endpoint) else {
                    return;
                };
                if self.is_closed_project_row(&endpoint, &workspace, cx) {
                    self.open_closed_project_menu(&endpoint, &workspace, anchor, window, cx);
                    return;
                }
                // The sheet opens over the row without selecting it; a row on
                // another device only switches the device first, as the sheet
                // acts on the selected one.
                let on_selected = self
                    .endpoints
                    .get(self.selected_endpoint)
                    .is_some_and(|selected| selected.id == endpoint);
                if !on_selected && !self.select_endpoint(&endpoint, cx) {
                    return;
                }
                self.open_workspace_menu(&workspace, anchor, window, cx);
                self.menu.opening_right_click =
                    self.menu.page == Some(crate::menu::Page::Workspace);
            }
        }
    }

    /// Resizes the sidebar from a host's drag of its edge, as dragging the
    /// window's own edge does, and keeps the width when the drag ends. From
    /// the rail, or with the sidebar hidden, dragging it out past the least
    /// width opens the sidebar there.
    fn drag_sidebar_edge(&mut self, phase: Drag, dx: f32, window: &Window, cx: &mut Context<Self>) {
        let viewport = f32::from(window.viewport_size().width);
        match phase {
            Drag::Down { reset: true } => {
                WIDTH_AT_PRESS.set(None);
                self.sidebar_modified = true;
                self.sidebar_width = None;
                self.save_sidebar_width();
            }
            Drag::Down { reset: false } => {
                let width = self.sidebar_mode().width(self.sidebar_width, viewport);
                WIDTH_AT_PRESS.set(Some(width.unwrap_or(0.)));
                self.sidebar_modified = true;
            }
            Drag::Move => {
                let Some(start) = WIDTH_AT_PRESS.get() else {
                    return;
                };
                let wanted = start + crate::direction::toward_end(dx);
                if !self.sidebar_visible {
                    if wanted < super::super::metrics::SIDEBAR_LEAST {
                        return;
                    }
                    self.toggle_sidebar();
                }
                self.sidebar_width =
                    Some(super::super::metrics::sidebar_width(Some(wanted), viewport));
            }
            Drag::Up => {
                if WIDTH_AT_PRESS.take().is_some() {
                    self.save_sidebar_width();
                }
            }
        }
        cx.notify();
    }

    /// Folds every grouped repository on every device, or unfolds them all.
    fn fold_all_repositories(&mut self, fold: bool, cx: &mut Context<Self>) {
        let groups: Vec<(usize, Vec<String>)> = (0..self.endpoints.len())
            .map(|index| {
                let sessions = self.sidebar_sessions(index, cx);
                let keys = sessions
                    .each()
                    .flat_map(|session| {
                        super::super::visible_workspace_entries(
                            &session.workspaces,
                            &Default::default(),
                            &self.config.sidebar_style.workspace_groups,
                        )
                        .into_iter()
                        .filter_map(|(_, _, group)| group)
                        .collect::<Vec<_>>()
                    })
                    .collect();
                (index, keys)
            })
            .collect();
        for (index, keys) in groups {
            let collapsed = if index == 0 {
                &mut self.collapsed_repos
            } else {
                &mut self.endpoints[index].collapsed_repos
            };
            if fold {
                collapsed.extend(keys);
            } else {
                collapsed.clear();
            }
        }
        #[cfg(feature = "moonframe")]
        if cx.try_global::<super::project_groups::Groups>().is_some() {
            cx.global_mut::<super::project_groups::Groups>()
                .fold_all(fold);
        }
        cx.notify();
    }
}
