//! Agents listed under the workspace they run in, for
//! `agents_placement = "nested"`: the same rows as the agents section, a
//! step further in than their workspace, named by the agent alone since the
//! row above names the workspace.

use crate::{
    SheprdWindow,
    sidebar::{Listed, agents::listed::listed_agents, cell::RowContext},
};
use gpui::{prelude::*, *};
use std::{cell::RefCell, rc::Rc};

/// A row's key and the bounds it was painted at.
type Painted = Option<(SharedString, Bounds<Pixels>)>;

/// Scrolls the focused nested agent into view. The spaces list reveals whole
/// items, and a nested agent sits somewhere inside its workspace's, so its
/// row records where it was painted and the next render scrolls by that.
#[derive(Default)]
pub(crate) struct NestedReveal {
    /// The focused nested agent's row key and its bounds, written in paint.
    painted: Rc<RefCell<Painted>>,
    /// The row last brought into view, so the user's own scrolling of an
    /// unchanged focus is left alone.
    revealed: RefCell<Option<SharedString>>,
    /// The row a frame was requested for because it had not painted yet. One
    /// retry is enough for a row that renders; one that never paints, being
    /// hidden or clipped away, must not keep the window drawing.
    waiting: RefCell<Option<SharedString>>,
}

impl NestedReveal {
    /// Whether a reveal still waits for its row to paint.
    #[cfg(test)]
    pub(in crate::sidebar) fn retrying(&self) -> bool {
        let waiting = self.waiting.borrow();
        waiting.is_some() && *waiting != *self.revealed.borrow()
    }
}

/// How far to scroll so `row` shows between `top` and `bottom`: down to its
/// bottom edge, but never past its top, and zero while it is in view.
fn reveal_shift(row: Bounds<Pixels>, top: Pixels, bottom: Pixels) -> Pixels {
    if row.top() < top {
        top - row.top()
    } else if row.bottom() > bottom {
        (bottom - row.bottom()).max(top - row.top())
    } else {
        px(0.)
    }
}

impl SheprdWindow {
    /// The label used by the tab strip, made safe for a sidebar row.
    pub(super) fn nested_agent_tab_name(&self, agent: &Listed<'_>, cx: &App) -> Option<String> {
        let label = match agent {
            Listed::Herdr1 { agent, snapshot } => snapshot
                .tabs
                .iter()
                .find(|tab| tab.tab_id == agent.tab_id && tab.workspace_id == agent.workspace_id)
                .map(|tab| self.strip_label(snapshot, tab).to_string()),
            Listed::Core(core) => core
                .agent
                .tab
                .parse::<u64>()
                .ok()
                .and_then(|id| cx.try_global::<crate::browser::Store>()?.get(id.into()))
                .map(crate::browser::Tab::label),
        };
        label
            .map(|label| crate::truncate::one_line(&label, 64))
            .filter(|label| !label.is_empty() && label != agent.name().trim())
    }

    /// Rows for endpoint `index`'s agents in `workspace_id`, Herdr 1's and
    /// this computer's Herdr 2 ones, in the panel's order, indented
    /// `indent` past the workspace row drawn in `row_cx`, and the key of the
    /// focused one among them.
    pub(in crate::sidebar) fn nested_agent_rows(
        &self,
        index: usize,
        workspace_id: &str,
        (row_cx, indent): (&RowContext, f32),
        cx: &mut Context<Self>,
    ) -> (Vec<AnyElement>, Option<SharedString>) {
        let row_cx = RowContext {
            nest: row_cx.nest + indent,
            host: None,
            ..*row_cx
        };
        let selected = index == self.selected_endpoint;
        let live = if selected {
            &self.live
        } else {
            &self.endpoints[index].live
        };
        let agents = listed_agents(
            vec![(index, live)],
            self.listed_core_agents(index),
            self.agent_sort,
        );
        let mut focused = None;
        let mut rows = Vec::new();
        for (_, agent) in agents
            .into_iter()
            .filter(|(_, agent)| agent.workspace() == workspace_id)
        {
            let Some(lines) = self.configured_agent_lines(&agent, None) else {
                continue;
            };
            let gap = self.agent_row_gap(rows.len());
            let pane = agent.id();
            let agent_focused = agent.focused();
            let row = self.agent_cell(index, agent, &row_cx, lines, gap, true, cx);
            if !(selected && agent_focused) {
                rows.push(row.into_any_element());
                continue;
            }
            let key = SharedString::from(format!("{index}-{pane}"));
            let painted = self.sidebar_nested_reveal.painted.clone();
            let painted_key = key.clone();
            focused = Some(key);
            rows.push(
                row.relative()
                    .child(
                        canvas(
                            |_, _, _| (),
                            move |bounds, _, _, _| {
                                painted.replace(Some((painted_key.clone(), bounds)));
                            },
                        )
                        .absolute()
                        .inset_0()
                        .size_full(),
                    )
                    .into_any_element(),
            );
        }
        (rows, focused)
    }

    /// Brings the focused nested agent `key` into the spaces list's view,
    /// below a pinned header `cover` tall, once per newly focused agent.
    /// `None` forgets the last one, so focusing it again reveals it again.
    pub(in crate::sidebar) fn reveal_nested_agent(
        &self,
        key: Option<SharedString>,
        cover: Pixels,
        window: &mut Window,
    ) {
        let reveal = &self.sidebar_nested_reveal;
        let Some(key) = key else {
            reveal.revealed.replace(None);
            reveal.waiting.replace(None);
            return;
        };
        if reveal.revealed.borrow().as_ref() == Some(&key) {
            return;
        }
        let scroll = &self.sidebar_scroll[0];
        let viewport = scroll.bounds();
        let painted = reveal
            .painted
            .borrow()
            .clone()
            .filter(|(painted, _)| *painted == key);
        // The row has not been painted where it now sits, or the list not
        // measured: look again once this frame has painted both.
        let Some((_, row)) = painted.filter(|_| viewport.size.height > px(0.)) else {
            if reveal.waiting.replace(Some(key.clone())).as_ref() == Some(&key) {
                reveal.revealed.replace(Some(key));
            } else {
                window.request_animation_frame();
            }
            return;
        };
        reveal.waiting.replace(None);
        let shift = reveal_shift(row, viewport.top() + cover, viewport.bottom());
        if shift != px(0.) {
            let offset = scroll.offset();
            scroll.set_offset(point(offset.x, offset.y + shift));
            window.request_animation_frame();
        }
        reveal.revealed.replace(Some(key));
    }
}

#[cfg(test)]
mod tests;
