//! Compact tool activity shared by every desktop chat layout: a card whose
//! header counts the turn's calls and where they stand and switches By tool /
//! Timeline, over up to five rows of calls.
mod marks;

use super::{ChatPane, disclosure::chevron, entries::tool_kind};
use crate::{
    SheprdWindow,
    chat::{
        prepared::tool_header,
        tool_pane::{GroupKey, Row, Tally, command},
        tool_state::{ToolState, tool_state},
    },
    config::{corners, mix},
    i18n::fl,
};
use gpui::{prelude::*, *};
use marks::{failed_color, kind_glyph, running_color, segment, segments, state_mark, summary};
use sheprd_chat_protocol::{EntryId, EntryKind, Tool, ToolKind};
use std::ops::Range;

const MAX_ROWS: usize = 5;
/// The space between the By tool / Timeline switch and the header's edges.
const SWITCH_INSET: f32 = 8.;

#[derive(Clone, Copy)]
enum Action {
    Fold(bool),
    Timeline(bool),
    Group(GroupKey, bool),
    Latest,
    Inspect(EntryId),
}

/// What a row says about a call: what ran it, the folder a command moved
/// into first, and its file, command, or title.
struct Said {
    label: String,
    folder: Option<String>,
    title: String,
}

impl Said {
    fn of(tool: &Tool) -> Self {
        let program = (tool.kind == ToolKind::Execute)
            .then(|| command::program(&tool.title))
            .flatten();
        let label = program.map_or_else(|| tool_kind(tool.kind), tool_header);
        let path = match tool.kind {
            ToolKind::Read | ToolKind::Edit | ToolKind::Delete => tool
                .locations
                .first()
                .map(|path| tool_header(super::rail::short_path(path)))
                .filter(|target| !target.is_empty()),
            _ => None,
        };
        if let Some(title) = path {
            return Self {
                label,
                folder: None,
                title,
            };
        }
        let (folder, title) = match tool.kind {
            ToolKind::Execute => command::split_cd(&tool.title),
            _ => (None, tool.title.as_str()),
        };
        Self {
            label,
            folder: folder.map(tool_header),
            title: tool_header(title),
        }
    }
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
        let theme = &self.theme;
        let count = fl!("chat-activity-tools-count", count = calls.timeline.len());
        let mut bar = div()
            .flex()
            .items_center()
            .gap(px(10.))
            .min_h(px(36.))
            .py(px(SWITCH_INSET))
            .pl(px(12.))
            .pr(px(SWITCH_INSET));
        // The count and its states wrap onto more lines in a narrow pane, so
        // the switch beside them always keeps its room.
        let mut head = div()
            .flex()
            .flex_1()
            .min_w_0()
            .flex_wrap()
            .items_center()
            .gap_x(px(10.))
            .gap_y(px(2.))
            .overflow_hidden();
        if live {
            head = head.child(
                div()
                    .flex_none()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(theme.foreground))
                    .child(count),
            );
        } else {
            let fold = self
                .tool_pane_button(pane, key, Action::Fold(view.open), count, cx)
                .debug_selector(|| "chat-tools-fold".into())
                .gap(px(4.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(theme.foreground))
                .child(chevron(view.open, theme));
            head = head.child(fold);
        }
        bar = bar
            .debug_selector(|| "chat-tools-header".into())
            .child(head.child(summary(calls.tally, theme)));
        let panel = div()
            .w_full()
            .min_w_0()
            .px(px(10.))
            .text_size(self.chat_small_text())
            .text_color(rgb(theme.subtext()));
        if !live && !view.open {
            return panel.child(bar);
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
                .text_color(rgb(theme.primary()))
                .bg(rgb(mix(theme.background, theme.primary(), 12)))
                .debug_selector(|| "chat-tools-latest".into()),
            );
        }
        let mut switch = segments(self.chat_small_text(), theme);
        for (timeline, label) in [
            (false, fl!("chat-activity-tools-grouped")),
            (true, fl!("chat-activity-tools-timeline")),
        ] {
            let option = self
                .tool_pane_control(pane, key, Action::Timeline(timeline), cx)
                .role(Role::Tab)
                .child(label)
                .debug_selector(move || format!("chat-tools-mode-{timeline}"));
            switch = switch.child(segment(option, view.timeline == timeline, theme));
        }
        bar = bar.child(switch);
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
        panel.child(
            div()
                .debug_selector(|| "chat-tool-pane".into())
                .flex()
                .flex_col()
                .min_w_0()
                .border_1()
                .border_color(rgb(theme.active))
                .rounded(px(corners::CONTROL + 2.))
                .bg(rgb(mix(theme.background, theme.surface, 45)))
                .overflow_hidden()
                .child(bar.border_b_1().border_color(rgb(theme.active)))
                .child(
                    div()
                        .py(px(2.))
                        .child(list)
                        .when(n > MAX_ROWS, |container| {
                            container.on_scroll(|_, _, cx| cx.stop_propagation())
                        }),
                ),
        )
    }

    fn tool_pane_line_height(&self) -> Pixels {
        self.chat_small_text() * 1.6 + px(8.)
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
        let now_ms = crate::chat::now_ms();
        let theme = &self.theme;
        range
            .filter_map(|row| {
                let (index, group) = match calls.row(row, view)? {
                    Row::Group(group, n, i, tally) => (i, Some((group, n, tally))),
                    Row::Call(i) => (i, None),
                };
                let entry = transcript.entries.get(index)?;
                let EntryKind::Tool(tool) = &entry.kind else {
                    return None;
                };
                let action = group.map_or(Action::Inspect(entry.id), |(group, _, _)| {
                    Action::Group(group, view.group == Some(group))
                });
                let said = Said::of(tool);
                let state = tool_state(
                    transcript.activity(&tool.call_id).map(|a| a.state),
                    tool.status,
                );
                let standing = group.map_or(state, |(_, _, tally)| tally.standing());
                let status = group.map_or_else(|| state.label(), |(_, _, tally)| words(tally));
                let elapsed = (group.is_none() && state == ToolState::Running)
                    .then_some(tool.started_ms)
                    .flatten()
                    .map(|started| now_ms.saturating_sub(started))
                    .filter(|ms| *ms >= 1000)
                    .map(crate::chat::text::duration);
                let id = entry.id.0;
                let row = self
                    .tool_pane_control(pane, key, action, cx)
                    .debug_selector(move || {
                        format!(
                            "chat-tools-{}-{id}",
                            if group.is_some() { "group" } else { "call" }
                        )
                    })
                    .aria_label(format!("{} {} {status}", said.label, said.title))
                    .w_full()
                    .min_w_0()
                    .h(self.tool_pane_line_height())
                    .gap(px(8.))
                    .pl(px(10.))
                    .pr(px(8.))
                    .when(standing == ToolState::Running && group.is_none(), |r| {
                        r.bg(rgb(mix(theme.background, running_color(theme), 9)))
                    })
                    .when_some(group, |r, (group, _, _)| {
                        r.child(chevron(view.group == Some(group), theme))
                    })
                    .when(group.is_none() && !view.timeline, |r| r.pl(px(28.)))
                    .child(kind_glyph(tool.kind, theme))
                    .child(
                        div()
                            .flex_none()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgb(theme.foreground))
                            .child(said.label),
                    )
                    .when_some(group, |r, (_, n, _)| {
                        r.child(
                            div()
                                .flex_none()
                                .px(px(6.))
                                .rounded_full()
                                .bg(rgb(theme.active))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(n.to_string()),
                        )
                    })
                    .when_some(said.folder, |r, folder| {
                        r.child(
                            div()
                                .flex_none()
                                .max_w(px(160.))
                                .truncate()
                                .px(px(5.))
                                .rounded(px(corners::SMALL))
                                .bg(rgb(theme.active))
                                .text_color(rgb(theme.muted))
                                .child(folder),
                        )
                    })
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .truncate()
                            .when(standing == ToolState::Running, |title| {
                                title.text_color(rgb(theme.foreground))
                            })
                            .child(said.title),
                    )
                    .when_some(elapsed, |r, elapsed| {
                        r.child(
                            div()
                                .flex_none()
                                .text_color(rgb(running_color(theme)))
                                .child(elapsed),
                        )
                    })
                    // A group keeps its failures in sight beside work still going.
                    .when_some(group.filter(|(_, _, t)| t.failed > 0), |r, (_, _, t)| {
                        r.child(
                            div()
                                .flex()
                                .flex_none()
                                .items_center()
                                .text_color(rgb(failed_color(theme)))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(state_mark(ToolState::Failed, theme))
                                .child(t.failed.to_string()),
                        )
                    })
                    .when(group.is_none() || standing != ToolState::Failed, |r| {
                        r.child(state_mark(standing, theme))
                    });
                Some(row)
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

/// A group's states in words, for screen readers: the ones still going or
/// gone wrong, or done when every call is.
fn words(tally: Tally) -> String {
    let states = [
        (tally.running, ToolState::Running),
        (tally.pending, ToolState::Pending),
        (tally.failed, ToolState::Failed),
        (tally.stopped, ToolState::Stopped),
    ]
    .into_iter()
    .filter(|(n, _)| *n > 0)
    .map(|(_, state)| state.label())
    .collect::<Vec<_>>();
    if states.is_empty() {
        ToolState::Done.label()
    } else {
        states.join(" · ")
    }
}
