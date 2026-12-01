//! The Overview page as drawn: a summary line with the List and Board
//! switch, the host chips, then the list (`row`) or the board (`board`)
//! beside the inspector of the row last clicked (`inspector`), or else the
//! host column. With nothing to list, the page says what it is for.

use super::{Key, Row, Sections, State, presets, row::Shelf};
use crate::{
    SheprdWindow, config::corners, devices_overview::Look, fonts::StyledFont, i18n::fl,
    pull_request::Outcome,
};
use chrono::{DateTime, Local};
use gpui::{prelude::*, *};
use sheprd_client::protocol::AgentStatus;
use std::time::SystemTime;

/// How tall a [`pill`] is.
const PILL_HEIGHT: f32 = 22.;

/// What every row of one frame draws with.
pub(super) struct Frame<'a> {
    pub(super) look: Look<'a>,
    pub(super) now: SystemTime,
    pub(super) local: DateTime<Local>,
}

impl SheprdWindow {
    /// The page across the window's body.
    pub(crate) fn render_overview(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let frame = Frame {
            look: self.overview_look(cx),
            now: SystemTime::now(),
            local: Local::now(),
        };
        let every = self.overview_sections(cx);
        let sections = self.overview_page_sections(cx);
        let theme = frame.look.theme;
        let nothing = every.is_empty()
            && self.overview.closed.is_empty()
            && self.overview_alerts().is_empty();
        let list = if nothing {
            overview_empty(&frame.look)
        } else if self.overview.board {
            self.overview_board(&frame, &sections, cx)
        } else {
            self.overview_list(&frame, &sections, cx)
        };
        let side = match self.render_overview_inspector(&frame, &sections, window, cx) {
            Some(inspector) => inspector,
            None => self.render_overview_hosts(&frame.look, cx),
        };
        div()
            .id("overview")
            .debug_selector(|| "overview".into())
            .flex()
            .flex_col()
            .flex_1()
            .size_full()
            .min_w_0()
            .min_h_0()
            .bg(rgb(theme.background))
            .text_color(rgb(theme.foreground))
            .text_font(frame.look.ui)
            .text_size(px(frame.look.ui.size))
            .child(self.overview_summary(&frame.look, &sections, cx))
            .children(self.overview_host_filter(&frame.look, &every, cx))
            .children(self.overview_batch(&frame.look, &sections, cx))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .child(
                        div()
                            .id("overview-list")
                            .debug_selector(|| "overview-list".into())
                            .flex_1()
                            .min_w_0()
                            .overflow_y_scroll()
                            .track_scroll(&self.overview.scroll)
                            .child(list),
                    )
                    .child(side),
            )
            .into_any_element()
    }

    fn overview_summary(&self, look: &Look, sections: &Sections, cx: &mut Context<Self>) -> Div {
        let theme = look.theme;
        let stat = |count: usize, text: fn(usize) -> String, status: AgentStatus| {
            // A zero says nothing the missing stat does not.
            (count > 0).then(|| {
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(look.dot(status))
                    .child(div().text_color(rgb(theme.subtext())).child(stressed_count(
                        text(count),
                        count,
                        theme.foreground,
                    )))
            })
        };
        div()
            .debug_selector(|| "overview-summary".into())
            .flex_none()
            .px_5()
            .py_3()
            .flex()
            .items_center()
            .gap_5()
            .border_b_1()
            .border_color(rgb(theme.active))
            .child(
                div()
                    // As tall as Clear all, so the line keeps its height
                    // when that comes and goes.
                    .min_h(px(PILL_HEIGHT))
                    .flex()
                    .items_center()
                    .text_size(px(look.ui.size + 3.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(fl!("overview-title")),
            )
            .children(stat(
                sections.needing(),
                |count| fl!("overview-stat-needs", count = count),
                AgentStatus::Blocked,
            ))
            .children(stat(
                sections.working.len(),
                |count| fl!("overview-stat-working", count = count),
                AgentStatus::Working,
            ))
            .children(stat(
                sections.ready.len(),
                |count| fl!("overview-stat-ready", count = count),
                AgentStatus::Done,
            ))
            .child(div().flex_1())
            .child(self.overview_mode_switch(look, cx))
            .children(self.overview_clear_all(look, cx))
    }

    /// The switch between the list and the board.
    fn overview_mode_switch(&self, look: &Look, cx: &mut Context<Self>) -> Div {
        let theme = look.theme;
        let mode = |id: &'static str, label: String, board: bool| {
            let on = self.overview.board == board;
            div()
                .id(id)
                .debug_selector(move || id.into())
                .h(px(PILL_HEIGHT))
                .px_3()
                .flex()
                .items_center()
                .cursor_pointer()
                .text_size(look.small())
                .child(label)
                .when(on, |mode| {
                    mode.bg(rgb(theme.active))
                        .text_color(rgb(theme.foreground))
                        .font_weight(FontWeight::SEMIBOLD)
                })
                .when(!on, |mode| {
                    mode.text_color(rgb(theme.subtext()))
                        .hover(|style| style.bg(rgb(theme.active)))
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.overview.board = board;
                    cx.notify();
                }))
        };
        div()
            .flex()
            .flex_none()
            .rounded(px(corners::CONTROL))
            .border_1()
            .border_color(rgb(theme.active))
            .overflow_hidden()
            .child(mode("overview-mode-list", fl!("overview-mode-list"), false))
            .child(mode(
                "overview-mode-board",
                fl!("overview-mode-board"),
                true,
            ))
    }

    fn overview_list(&self, frame: &Frame, sections: &Sections, cx: &mut Context<Self>) -> Div {
        let look = &frame.look;
        let theme = look.theme;
        let row = |row: &Row, shelf: Shelf, cx: &mut Context<Self>| {
            let drawn = self.overview_row(frame, row, shelf, cx);
            match self.overview_row_notes(look, row, cx) {
                Some(notes) => div()
                    .flex_none()
                    .flex()
                    .flex_col()
                    .child(drawn)
                    .child(notes)
                    .into_any_element(),
                None => drawn,
            }
        };
        let mut list = div().px_4().pb_4().flex().flex_col();
        if !sections.pinned.is_empty() {
            list = list.child(heading(
                look,
                fl!("overview-pinned"),
                Some(sections.pinned.len()),
            ));
            for pinned in &sections.pinned {
                list = list.child(row(pinned, Shelf::Active, cx));
            }
        }
        let mut needs = div()
            .debug_selector(|| "overview-needs".into())
            .flex()
            .flex_col()
            .child(status_heading(
                look,
                fl!("overview-needs-you"),
                sections.needs.len(),
                AgentStatus::Blocked,
            ));
        for waiting in &sections.needs {
            needs = needs.child(row(waiting, Shelf::Active, cx));
        }
        // Only what is there shows: no card when nothing needs the user, no
        // heading over an empty group.
        if !sections.needs.is_empty() {
            list = list.child(needs);
        }
        // Finished work waits on the user too; working agents do not.
        if !sections.ready.is_empty() {
            list = list.child(status_heading(
                look,
                fl!("overview-ready-for-review"),
                sections.ready.len(),
                AgentStatus::Done,
            ));
        }
        for ready in &sections.ready {
            list = list.child(row(ready, Shelf::Active, cx));
        }
        if !sections.working.is_empty() {
            list = list.child(status_heading(
                look,
                fl!("overview-working"),
                sections.working.len(),
                AgentStatus::Working,
            ));
        }
        // Each row names its host, so they are not grouped by it.
        for working in &sections.working {
            list = list.child(row(working, Shelf::Active, cx));
        }
        if !sections.idle.is_empty() || !sections.long_idle.is_empty() {
            list = list.child(status_heading(
                look,
                fl!("overview-idle"),
                sections.idle.len() + sections.long_idle.len(),
                AgentStatus::Idle,
            ));
            for idle in &sections.idle {
                list = list.child(row(idle, Shelf::Active, cx));
            }
        }
        if !sections.long_idle.is_empty() {
            list = list.child(self.overview_shelf(
                look,
                ShelfId::LongIdle,
                sections.long_idle.len(),
                cx,
            ));
        }
        if self.overview.idle_open {
            for idle in &sections.long_idle {
                list = list.child(row(idle, Shelf::Active, cx));
            }
        }
        // The shelves of rows held out of the way, each only when it holds
        // some: an empty one is a click that shows nothing.
        let closed = self.overview.closed.len();
        let alerts = self.overview_alerts();
        if sections.snoozed.is_empty()
            && sections.settled.is_empty()
            && closed == 0
            && alerts.is_empty()
        {
            return list;
        }
        list = list.child(div().mt_3().h(px(1.)).bg(rgb(theme.active)));
        if !sections.snoozed.is_empty() {
            list =
                list.child(self.overview_shelf(look, ShelfId::Snoozed, sections.snoozed.len(), cx));
        }
        if self.overview.snoozed_open {
            for (snoozed, until) in &sections.snoozed {
                list = list.child(row(snoozed, Shelf::Snoozed(*until), cx));
            }
        }
        if !sections.settled.is_empty() {
            list =
                list.child(self.overview_shelf(look, ShelfId::Settled, sections.settled.len(), cx));
        }
        if self.overview.settled_open {
            for settled in &sections.settled {
                list = list.child(row(settled, Shelf::Settled, cx));
            }
        }
        if closed > 0 {
            list = list.child(self.overview_shelf(look, ShelfId::Closed, closed, cx));
        }
        if self.overview.closed_open {
            for agent in self.overview.closed.agents() {
                list = list.child(row(&agent.row, Shelf::Closed(agent.id, agent.closed), cx));
            }
        }
        if !alerts.is_empty() {
            list = list.child(self.overview_shelf(look, ShelfId::Alerts, alerts.len(), cx));
        }
        if self.overview.alerts_open {
            for alert in alerts {
                list = list.child(self.overview_alert(frame, alert, cx));
            }
        }
        list
    }

    fn overview_shelf(
        &self,
        look: &Look,
        shelf: ShelfId,
        count: usize,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = look.theme;
        let (id, label, open) = match shelf {
            ShelfId::Snoozed => (
                "overview-snoozed",
                fl!("overview-snoozed"),
                self.overview.snoozed_open,
            ),
            ShelfId::Settled => (
                "overview-settled",
                fl!("overview-settled"),
                self.overview.settled_open,
            ),
            ShelfId::Closed => (
                "overview-closed",
                fl!("overview-closed"),
                self.overview.closed_open,
            ),
            ShelfId::Alerts => (
                "overview-alerts",
                fl!("overview-alerts"),
                self.overview.alerts_open,
            ),
            ShelfId::LongIdle => (
                "overview-long-idle",
                fl!("overview-long-idle", count = count),
                self.overview.idle_open,
            ),
        };
        div()
            .id(id)
            .debug_selector(move || id.into())
            .mt_2()
            .h(px(28.))
            .px_2()
            .flex()
            .items_center()
            .gap_2()
            .cursor_pointer()
            .rounded(px(corners::CONTROL))
            .hover(|style| style.bg(rgb(theme.active)))
            .text_size(look.small())
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(rgb(theme.muted))
            .child(
                svg()
                    .path(if open {
                        "icons/chevron-down.svg"
                    } else {
                        "icons/chevron-right.svg"
                    })
                    .size(px(11.))
                    .text_color(rgb(theme.muted)),
            )
            .child(label)
            // This one says its count in words.
            .when(!matches!(shelf, ShelfId::LongIdle), |row| {
                row.child(count.to_string())
            })
            .when(matches!(shelf, ShelfId::Alerts), |row| {
                row.child(div().flex_1())
                    .child(self.overview_alerts_clear(look, cx))
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                let open = match shelf {
                    ShelfId::Snoozed => &mut this.overview.snoozed_open,
                    ShelfId::Settled => &mut this.overview.settled_open,
                    ShelfId::Closed => &mut this.overview.closed_open,
                    ShelfId::Alerts => &mut this.overview.alerts_open,
                    ShelfId::LongIdle => &mut this.overview.idle_open,
                };
                *open = !*open;
                cx.notify();
            }))
    }

    /// The times `targets` can be snoozed until.
    pub(super) fn snooze_menu(
        &self,
        targets: Vec<(Key, State)>,
        look: &Look,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = look.theme;
        let mut menu = div()
            .debug_selector(|| "overview-snooze-menu".into())
            .occlude()
            .w(px(230.))
            .p_1()
            .flex()
            .flex_col()
            .rounded(px(corners::PANEL))
            .border_1()
            .border_color(rgb(theme.active))
            .bg(rgb(theme.surface))
            .shadow_lg()
            .child(
                div()
                    .px_2()
                    .py_1()
                    .text_size(look.small())
                    .text_color(rgb(theme.muted))
                    .child(fl!("overview-snooze-until")),
            );
        for (index, preset) in presets::presets(&Local::now()).into_iter().enumerate() {
            let (targets, until) = (targets.clone(), preset.until);
            menu = menu.child(
                div()
                    .id(("overview-snooze-preset", index))
                    .debug_selector(move || format!("overview-snooze-preset-{index}"))
                    .h(px(26.))
                    .px_2()
                    .flex()
                    .items_center()
                    .rounded(px(corners::CONTROL))
                    .cursor_pointer()
                    .hover(|style| style.bg(rgb(theme.active)))
                    .child(
                        div()
                            .flex_1()
                            .child(crate::i18n::message(preset.label, &[])),
                    )
                    .child(look.mono(preset.when))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        // One row's own menu leaves the selection alone.
                        if this.overview.batch_menu {
                            this.overview.selection.clear();
                        }
                        this.mark_overview_row(cx, |marks| {
                            targets.iter().fold(false, |changed, (key, state)| {
                                marks.snooze(key, *state, until) | changed
                            })
                        });
                    })),
            );
        }
        menu
    }
}

/// The shelves under the list, which fold.
#[derive(Clone, Copy)]
enum ShelfId {
    Snoozed,
    Settled,
    Closed,
    /// Recent alerts, newest first.
    Alerts,
    /// Agents idle long enough to fold, as the one "+N idle" row.
    LongIdle,
}

/// What the page is for, while it has nothing to list.
fn overview_empty(look: &Look) -> Div {
    let theme = look.theme;
    div()
        .debug_selector(|| "overview-empty".into())
        .size_full()
        .min_h(px(320.))
        .px_6()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap_2()
        .child(
            svg()
                .path("icons/computer.svg")
                .size(px(22.))
                .text_color(rgb(theme.muted)),
        )
        .child(
            div()
                .font_weight(FontWeight::SEMIBOLD)
                .child(fl!("overview-empty-title")),
        )
        .child(
            div()
                .max_w(px(460.))
                .text_center()
                .text_color(rgb(theme.muted))
                .child(fl!("overview-empty")),
        )
}

/// A small labelled button, as rows and the batch bar offer their actions.
pub(super) fn pill(id: String, icon: &'static str, label: String, look: &Look) -> Stateful<Div> {
    let theme = look.theme;
    let selector = id.clone();
    div()
        .id(SharedString::from(id))
        .debug_selector(move || selector.clone())
        .h(px(PILL_HEIGHT))
        .px(px(6.))
        .flex()
        .items_center()
        .gap_1()
        .rounded(px(corners::SMALL))
        .border_1()
        .border_color(rgb(theme.active))
        .bg(rgb(theme.background))
        .cursor_pointer()
        .text_size(look.small())
        .child(
            svg()
                .path(icon)
                .size(px(11.))
                .flex_none()
                .text_color(rgb(theme.subtext())),
        )
        .child(label)
}

/// A section's heading, after the dot of the state its rows share.
fn status_heading(look: &Look, label: String, count: usize, status: AgentStatus) -> Div {
    let theme = look.theme;
    div()
        .pt_4()
        .pb_1()
        .px_2()
        .flex()
        .items_center()
        .gap_2()
        .text_size(look.small())
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(theme.subtext()))
        .child(look.dot(status))
        .child(label)
        .child(div().text_color(rgb(theme.muted)).child(count.to_string()))
}

fn heading(look: &Look, label: String, count: Option<usize>) -> Div {
    let theme = look.theme;
    div()
        .pt_4()
        .pb_1()
        .px_2()
        .flex()
        .items_center()
        .gap_2()
        .text_size(look.small())
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(theme.subtext()))
        .child(label)
        .when_some(count, |heading, count| {
            heading.child(div().text_color(rgb(theme.muted)).child(count.to_string()))
        })
}

/// The struck-through bell after a muted agent's title. The rows carry no
/// accessible name of their own, so the mark names itself.
pub(super) fn muted_mark(key: String, theme: &crate::config::Theme) -> Stateful<Div> {
    let selector = format!("overview-muted-{key}");
    crate::icons::spoken_muted(
        SharedString::from(selector.clone()),
        crate::icons::icon(crate::icons::MUTED, 12., theme.subtext()),
    )
    .debug_selector(move || selector.clone())
}

pub(super) fn tag(look: &Look, text: String) -> Div {
    let theme = look.theme;
    let color = look.status(AgentStatus::Done);
    div()
        .flex_none()
        .px(px(6.))
        .rounded_full()
        .bg(rgb(crate::config::mix(theme.background, color, 18)))
        .text_color(rgb(color))
        .text_size(look.small())
        .child(text)
}

/// `text` with `count` in it set in `color` and semibold, as the summary
/// stresses its numbers. Fluent isolates the number, which finds it in any
/// word order.
fn stressed_count(text: String, count: usize, color: u32) -> StyledText {
    let number = format!("\u{2068}{count}\u{2069}");
    let highlights = text
        .find(&number)
        .map(|start| {
            let style = HighlightStyle {
                color: Some(rgb(color).into()),
                font_weight: Some(FontWeight::SEMIBOLD),
                ..HighlightStyle::default()
            };
            (start..start + number.len(), style)
        })
        .into_iter()
        .collect::<Vec<_>>();
    StyledText::new(text).with_highlights(highlights)
}

pub(super) fn pr_chip(look: &Look, pr: super::model::Pr) -> Div {
    let theme = look.theme;
    let color = match pr.checks {
        Some(Outcome::Failed) => Some(look.status(AgentStatus::Blocked)),
        Some(Outcome::Pending) => Some(look.status(AgentStatus::Working)),
        Some(Outcome::Passed) => Some(theme.ink(theme.palette[2])),
        Some(Outcome::Skipped) | None => None,
    };
    div()
        .flex_none()
        .flex()
        .items_center()
        .gap(px(4.))
        .px(px(5.))
        .rounded(px(corners::SMALL))
        .border_1()
        .border_color(rgb(theme.active))
        .child(
            svg()
                .path("icons/pull-request.svg")
                .size(px(11.))
                .flex_none()
                .text_color(rgb(theme.muted)),
        )
        .child(look.mono(format!("#{}", pr.number)))
        .when_some(color, |chip, color| {
            chip.child(div().flex_none().size(px(6.)).rounded_full().bg(rgb(color)))
        })
}
