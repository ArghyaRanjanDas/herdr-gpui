//! The Devices layout's tree: under each device's header, that device's
//! agents rather than its workspaces, narrowed by a search field above the
//! list. The headers are the spaces list's own, so folding, menus, and the
//! pinned header work as in every other layout.

use crate::i18n::fl;
use crate::{
    SheprdWindow,
    sidebar::{agents::listed::listed_agents, cell::RowContext},
};
use gpui::{prelude::*, *};

impl SheprdWindow {
    /// What the Devices layout's search field holds.
    pub(in crate::sidebar) fn device_tree_query(&self, cx: &App) -> String {
        self.devices_overview
            .tree_search
            .as_ref()
            .map(|search| search.input.read(cx).text().to_owned())
            .unwrap_or_default()
    }

    /// Whether endpoint `index` is listed for `query`: by its name, how it is
    /// reached, or one of its agents or workspaces.
    pub(in crate::sidebar) fn device_listed(&self, index: usize, query: &str) -> bool {
        if query.trim().is_empty() {
            return true;
        }
        let Some(endpoint) = self.endpoints.get(index) else {
            return false;
        };
        let live = if index == self.selected_endpoint {
            &self.live
        } else {
            &endpoint.live
        };
        crate::devices_overview::Device::new(index, endpoint, live, &self.sessions(index))
            .matches(query)
    }

    /// Appends endpoint `index`'s agents, nested under its header, and
    /// returns the list with how many rows it added and which of them is
    /// the focused agent, for the reveal.
    pub(super) fn append_device_agents(
        &self,
        mut list: Stateful<Div>,
        index: usize,
        row_cx: RowContext,
        cx: &mut Context<Self>,
    ) -> (Stateful<Div>, usize, Option<usize>) {
        let Some(endpoint) = self.endpoints.get(index) else {
            return (list, 0, None);
        };
        if endpoint.collapsed {
            return (list, 0, None);
        }
        let selected = index == self.selected_endpoint;
        let live = if selected { &self.live } else { &endpoint.live };
        let connected = live.snapshot.is_some() && live.status.is_connected();
        // This computer's Herdr 2 agents list under it too, whether or not
        // its Herdr 1 answers.
        let core = self.listed_core_agents(index);
        if !connected && core.as_ref().is_none_or(|core| core.agents.is_empty()) {
            return (list, 0, None);
        }
        // A disconnected Herdr 1 lists no agents of its own, but its host
        // stays listed for the core's.
        let offline = crate::state::LiveState::default();
        let host = if connected { live } else { &offline };
        let agents = listed_agents(vec![(index, host)], core, self.agent_sort);
        // The device header above these agents already names their host.
        let look = row_cx.look;
        let row_cx = RowContext {
            host: None,
            nest: look.nest_indent(),
            ..row_cx
        };
        let mut count = 0;
        let mut focused = None;
        for (_, agent) in agents {
            // Configured `[sidebar_layout.agents]` rows apply here as in the
            // agents panel, gap included.
            let Some(lines) = self.configured_agent_lines(&agent, row_cx.host) else {
                continue;
            };
            if selected && agent.focused() {
                focused = Some(count);
            }
            let gap = self.agent_row_gap(count);
            list = list.child(self.agent_cell(index, agent, &row_cx, lines, gap, false, cx));
            count += 1;
        }
        if count == 0 {
            list = list.child(
                div()
                    .pl(px(look.content_x() + look.nest_indent()))
                    .text_color(rgb(self.theme.muted))
                    .child(crate::sidebar::label_text(&fl!("sidebar-no-agents"))),
            );
            count = 1;
        }
        (list, count, focused)
    }
}
