//! The Overview as a board: a column each for agents that need the user,
//! finished ones ready for review, and working ones, a card per agent, with
//! idle agents counted under them. A card says what a row does (what the
//! agent works on, where, and what it is doing) and acts as one: a click
//! shows it in the inspector, a double click opens it, and Shift or
//! Cmd/Ctrl click selects it.

use super::{
    Row, Sections, State, presets,
    row::place_parts,
    view::{Frame, pr_chip},
};
use crate::{SheprdWindow, config::corners, devices_overview::Look, i18n::fl};
use gpui::{prelude::*, *};
use sheprd_client::protocol::AgentStatus;

/// What the board's columns take, by the state that lists a row in them.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Column {
    Needs,
    Ready,
    Working,
}

impl Column {
    fn of(state: State) -> Option<Self> {
        match state {
            State::Blocked | State::Failed => Some(Self::Needs),
            State::Done => Some(Self::Ready),
            State::Working => Some(Self::Working),
            State::Idle => None,
        }
    }
}

impl SheprdWindow {
    pub(super) fn overview_board(
        &self,
        frame: &Frame,
        sections: &Sections,
        cx: &mut Context<Self>,
    ) -> Div {
        let look = &frame.look;
        let theme = look.theme;
        // Pinned rows lead the column their state puts them in.
        let rows = |column: Column, listed: &[Row]| -> Vec<Row> {
            sections
                .pinned
                .iter()
                .filter(|row| Column::of(row.state) == Some(column))
                .chain(listed)
                .cloned()
                .collect()
        };
        let columns = [
            (
                "overview-board-needs",
                fl!("overview-needs-you"),
                AgentStatus::Blocked,
                rows(Column::Needs, &sections.needs),
            ),
            (
                "overview-board-ready",
                fl!("overview-ready-for-review"),
                AgentStatus::Done,
                rows(Column::Ready, &sections.ready),
            ),
            (
                "overview-board-working",
                fl!("overview-working"),
                AgentStatus::Working,
                rows(Column::Working, &sections.working),
            ),
        ];
        let idle = sections.idle.len()
            + sections.long_idle.len()
            + sections
                .pinned
                .iter()
                .filter(|row| row.state == State::Idle)
                .count();
        let mut board = div()
            .debug_selector(|| "overview-board".into())
            .px_4()
            .pt_3()
            .pb_4()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap_3()
                    .children(columns.into_iter().map(|(id, title, status, rows)| {
                        div()
                            .debug_selector(move || id.into())
                            .flex_1()
                            .min_w_0()
                            .p_2()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .rounded(px(corners::PANEL))
                            .bg(rgb(theme.surface))
                            .child(
                                div()
                                    .px_1()
                                    .pt_1()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .text_size(look.small())
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(theme.subtext()))
                                    .child(look.dot(status))
                                    .child(title)
                                    .child(
                                        div()
                                            .text_color(rgb(theme.muted))
                                            .child(rows.len().to_string()),
                                    ),
                            )
                            .children(rows.iter().map(|row| self.overview_card(frame, row, cx)))
                    })),
            );
        if idle > 0 {
            board = board.child(
                div()
                    .id("overview-board-idle")
                    .debug_selector(|| "overview-board-idle".into())
                    .h(px(30.))
                    .px_3()
                    .flex()
                    .items_center()
                    .gap_2()
                    .rounded(px(corners::CONTROL))
                    .cursor_pointer()
                    .hover(|style| style.bg(rgb(theme.active)))
                    .text_size(look.small())
                    .text_color(rgb(theme.subtext()))
                    .child(look.dot(AgentStatus::Idle))
                    .child(fl!("overview-board-idle", count = idle))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.overview.board = false;
                        cx.notify();
                    })),
            );
        }
        board
    }

    fn overview_card(&self, frame: &Frame, row: &Row, cx: &mut Context<Self>) -> Stateful<Div> {
        let look = &frame.look;
        let theme = look.theme;
        let selector = format!("overview-card-{}", row.key.selector());
        let inspected = self.overview_inspects(row);
        let selected = self.overview.selection.contains(&row.pick());
        let clicked = row.clone();
        div()
            .id(SharedString::from(selector.clone()))
            .debug_selector(move || selector.clone())
            .p_3()
            .flex()
            .flex_col()
            .gap_1()
            .rounded(px(corners::CONTROL))
            .border_1()
            .border_color(rgb(if inspected {
                theme.primary()
            } else {
                theme.active
            }))
            .bg(rgb(if selected {
                theme.active
            } else {
                theme.background
            }))
            .cursor_pointer()
            .hover(|style| style.border_color(rgb(theme.muted)))
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(row.title.clone()),
            )
            .child(place_parts(look, row, false).text_size(look.small()))
            .child(self.overview_what(look, row, true).text_size(look.small()))
            .children(self.overview_reply_notes(look, row, cx).map(|notes| {
                let selector = format!("overview-card-notes-{}", row.key.selector());
                notes.debug_selector(move || selector.clone())
            }))
            .child(card_foot(frame, row))
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                let modifiers = event.modifiers();
                if modifiers.shift || modifiers.secondary(cx) {
                    this.select_overview_row(&clicked, modifiers.shift, cx);
                } else if event.click_count() > 1 {
                    this.open_overview_row(&clicked, window, cx);
                } else {
                    this.inspect_overview_row(&clicked, cx);
                }
            }))
    }
}

/// A card's last line: its host, then its pull request and how long it has
/// been so.
fn card_foot(frame: &Frame, row: &Row) -> Div {
    let look: &Look = &frame.look;
    let theme = look.theme;
    div()
        .pt_1()
        .flex()
        .items_center()
        .gap_2()
        .text_size(look.small())
        .text_color(rgb(theme.muted))
        .child(crate::icons::icon("icons/computer.svg", 11., theme.muted))
        .child(div().min_w_0().truncate().child(row.host.clone()))
        .child(div().flex_1())
        .when_some(row.pr, |foot, pr| foot.child(pr_chip(look, pr)))
        .child(
            look.mono(
                row.since
                    .map(|since| presets::elapsed(since, frame.now))
                    .unwrap_or_default(),
            )
            .flex_none(),
        )
}
