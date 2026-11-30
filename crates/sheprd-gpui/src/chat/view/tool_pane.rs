//! Compact tool activity shared by every desktop chat layout.
use super::{ChatPane, disclosure::chevron, entries::tool_kind};
use crate::{
    SheprdWindow,
    chat::{
        prepared::tool_header,
        tool_pane::Row,
        tool_state::{ToolState, tool_state},
    },
    i18n::fl,
};
use gpui::{prelude::*, *};
use sheprd_chat_protocol::{EntryId, EntryKind, ToolKind};
use std::ops::Range;

const MAX_ROWS: usize = 5;

#[derive(Clone, Copy)]
enum Action {
    Fold(bool),
    Timeline(bool),
    Group(ToolKind, bool),
    Latest,
    Inspect(EntryId),
}

impl SheprdWindow {
    pub(super) fn render_tool_pane(
        &self,
        chat: &ChatPane,
        key: EntryId,
        live: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let pane = &chat.target.pane_id;
        let calls = &chat.tool_pane.turns[&key];
        let view = &chat.tool_pane.views[&key];
        let count = fl!("chat-activity-tools-count", count = calls.timeline.len());
        let mut bar = div().flex().items_center().gap(px(6.)).px(px(6.));
        if live {
            bar = bar.child(div().flex_1().truncate().child(count));
        } else {
            let fold = self
                .tool_pane_button(pane, key, Action::Fold(view.open), count, cx)
                .debug_selector(|| "chat-tools-fold".into())
                .child(chevron(view.open, &self.theme));
            bar = bar.child(fold).child(div().flex_1());
        }
        let mut panel = div()
            .w_full()
            .min_w_0()
            .px(px(10.))
            .text_size(self.chat_small_text())
            .text_color(rgb(self.theme.subtext()));
        if !live && !view.open {
            return panel.child(bar);
        }
        for (timeline, label) in [
            (false, fl!("chat-activity-tools-grouped")),
            (true, fl!("chat-activity-tools-timeline")),
        ] {
            bar = bar.child(
                self.tool_pane_button(pane, key, Action::Timeline(timeline), label, cx)
                    .when(view.timeline == timeline, |tab| {
                        tab.bg(rgb(self.theme.active))
                    })
                    .debug_selector(move || format!("chat-tools-mode-{timeline}")),
            );
        }
        if view.timeline && view.scroll.is_scrolled_to_end() == Some(false) {
            bar = bar.child(
                self.tool_pane_button(
                    pane,
                    key,
                    Action::Latest,
                    fl!("chat-activity-tools-latest"),
                    cx,
                )
                .debug_selector(|| "chat-tools-latest".into()),
            );
        }
        let height = self.tool_pane_line_height();
        let n = calls.len(view);
        let pane = pane.clone();
        let list = uniform_list(
            ("chat-tool-rows", key.0),
            n,
            cx.processor(move |this, range: Range<usize>, _, cx| {
                this.tool_pane_rows(&pane, key, range, cx)
            }),
        )
        .track_scroll(&view.scroll)
        .h(height * n.min(MAX_ROWS) as f32)
        .w_full();
        panel = panel.child(
            div()
                .debug_selector(|| "chat-tool-pane".into())
                .flex()
                .flex_col()
                .min_w_0()
                .border_1()
                .border_color(rgb(self.theme.active))
                .rounded(px(5.))
                .overflow_hidden()
                .child(bar)
                .child(div().child(list).when(n > MAX_ROWS, |container| {
                    container.on_scroll(|_, _, cx| cx.stop_propagation())
                })),
        );
        panel
    }

    fn tool_pane_line_height(&self) -> Pixels {
        self.chat_small_text() * 1.6 + px(4.)
    }

    fn tool_pane_rows(
        &self,
        pane: &str,
        key: EntryId,
        range: Range<usize>,
        cx: &mut Context<Self>,
    ) -> Vec<Stateful<Div>> {
        let Some(chat) = self.chats.pane(pane) else {
            return Vec::new();
        };
        let Some(calls) = chat.tool_pane.turns.get(&key) else {
            return Vec::new();
        };
        let view = &chat.tool_pane.views[&key];
        let transcript = chat.session.transcript();
        range
            .filter_map(|row| {
                let (index, group) = match calls.row(row, view)? {
                    Row::Group(kind, n, i, states) => (i, Some((kind, n, states))),
                    Row::Call(i) => (i, None),
                };
                let entry = transcript.entries.get(index)?;
                let EntryKind::Tool(tool) = &entry.kind else {
                    return None;
                };
                let action = group.map_or(Action::Inspect(entry.id), |(kind, _, _)| {
                    Action::Group(kind, view.group == Some(kind))
                });
                let title = match tool.kind {
                    ToolKind::Read | ToolKind::Edit | ToolKind::Delete => tool
                        .locations
                        .first()
                        .map(|path| tool_header(super::rail::short_path(path)))
                        .filter(|target| !target.is_empty()),
                    _ => None,
                }
                .unwrap_or_else(|| tool_header(&tool.title));
                let label = tool_kind(tool.kind);
                let state = tool_state(
                    transcript.activity(&tool.call_id).map(|a| a.state),
                    tool.status,
                );
                let states = group.map_or(std::slice::from_ref(&state), |(_, _, states)| states);
                let status = if states.is_empty() {
                    ToolState::Done.label()
                } else {
                    states
                        .iter()
                        .map(|state| state.label())
                        .collect::<Vec<_>>()
                        .join(" · ")
                };
                let status_color = if states.contains(&ToolState::Failed) {
                    self.theme.ink(self.theme.palette[1])
                } else if states.contains(&ToolState::Running) {
                    self.theme.primary()
                } else {
                    self.theme.subtext()
                };
                let id = entry.id.0;
                Some(
                    self.tool_pane_control(pane, key, action, cx)
                        .debug_selector(move || {
                            format!(
                                "chat-tools-{}-{id}",
                                if group.is_some() { "group" } else { "call" }
                            )
                        })
                        .aria_label(format!("{label} {title} {status}"))
                        .w_full()
                        .min_w_0()
                        .h(self.tool_pane_line_height())
                        .gap(px(6.))
                        .px(px(8.))
                        .when_some(group, |r, (kind, n, _)| {
                            r.child(chevron(view.group == Some(kind), &self.theme))
                                .child(n.to_string())
                        })
                        .when(group.is_none() && !view.timeline, |r| r.pl(px(24.)))
                        .child(
                            div()
                                .flex_none()
                                .text_color(rgb(self.theme.primary()))
                                .child(label),
                        )
                        .child(div().min_w_0().flex_1().truncate().child(title))
                        .child(
                            div()
                                .flex_none()
                                .text_color(rgb(status_color))
                                .child(status),
                        ),
                )
            })
            .collect()
    }

    fn tool_pane_button(
        &self,
        pane: &str,
        key: EntryId,
        action: Action,
        label: String,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        self.tool_pane_control(pane, key, action, cx)
            .px(px(5.))
            .py(px(3.))
            .rounded(px(3.))
            .child(label)
    }

    fn tool_pane_control(
        &self,
        pane: &str,
        key: EntryId,
        action: Action,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let id = match action {
            Action::Fold(_) => "fold".into(),
            Action::Latest => "latest".into(),
            Action::Timeline(mode) => format!("timeline-{mode}"),
            Action::Group(kind, _) => format!("group-{kind:?}"),
            Action::Inspect(id) => format!("call-{}", id.0),
        };
        let pane = pane.to_owned();
        let control = div()
            .id(SharedString::from(format!("tools-{pane}-{}-{id}", key.0)))
            .role(Role::Button)
            .flex()
            .items_center()
            .cursor_pointer()
            .hover(|r| r.bg(rgb(self.theme.active)))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
        let activate = move |this: &mut Self, _: &mut Window, cx: &mut Context<Self>| {
            if let Action::Inspect(id) = action {
                this.inspect_chat_tool(&pane, id, cx);
                return;
            }
            let Some(chat) = this.chats.pane_mut(&pane) else {
                return;
            };
            let Some(view) = chat.tool_pane.views.get_mut(&key) else {
                return;
            };
            match action {
                Action::Fold(open) => view.open = !open,
                Action::Timeline(timeline) => {
                    view.timeline = timeline;
                    if timeline {
                        view.scroll.scroll_to_bottom();
                    } else {
                        view.scroll.scroll_to_item_strict(0, ScrollStrategy::Top);
                    }
                }
                Action::Latest => view.scroll.scroll_to_bottom(),
                Action::Group(kind, open) => view.group = (!open).then_some(kind),
                Action::Inspect(_) => {}
            }
            if let Some((&end, _)) = chat.tool_pane.ends.iter().find(|(_, k)| **k == key) {
                chat.remeasure(end);
            }
            cx.notify();
        };
        let control = match action {
            Action::Fold(open) | Action::Group(_, open) => crate::accessibility::expandable(
                control,
                open,
                cx.entity().downgrade(),
                activate.clone(),
            ),
            _ => control,
        };
        control.on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
            cx.stop_propagation();
            activate(this, window, cx);
        }))
    }

    pub(super) fn inspect_chat_tool(&mut self, pane: &str, id: EntryId, cx: &mut Context<Self>) {
        let Some(chat) = self.chats.pane_mut(pane) else {
            return;
        };
        let Ok(index) = chat
            .session
            .transcript()
            .entries
            .binary_search_by_key(&id, |e| e.id)
        else {
            return;
        };
        if let Some(previous) = chat
            .tool_pane
            .inspected
            .replace(id)
            .filter(|previous| *previous != id)
        {
            chat.expanded.remove(&previous);
            chat.remeasure(previous);
        }
        if !chat.expanded.contains(&id) {
            chat.toggle_expanded(id);
        } else {
            chat.remeasure(id);
        }
        if let Some(fold) = chat.earlier().filter(|fold| fold.hides(index)) {
            chat.toggle_earlier(fold);
        }
        self.go_to_chat_prompt(pane, index, cx);
    }
}
