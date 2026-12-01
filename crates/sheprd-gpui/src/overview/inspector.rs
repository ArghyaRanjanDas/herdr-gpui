//! The inspector beside the Overview's list: what a clicked row stands for,
//! without opening it. It says where the agent runs (host, repository,
//! folder, checkout, branch, pull request), what it is doing, what a blocked
//! one asks, and the last lines of its pane, and offers Open, Reply, Snooze,
//! and Settle. While it shows, the host column steps aside.
//!
//! The arrow keys move it through the list, Return opens its row, and
//! Escape closes it. It slides in and out ([`crate::motion::Toggle`]).

use super::{
    Row, Sections, State, excerpt, presets,
    row::{Shelf, disc, restore_action},
    selection::Pick,
    view::{Frame, pill, pr_chip},
};
use crate::{
    SheprdWindow, config::corners, devices_overview::Look, i18n::fl, motion, pull_request::Outcome,
    sidebar::ActivityPanel,
};
use gpui::{prelude::*, *};
use sheprd_client::protocol::AgentStatus;

/// How wide the inspector is, and in a narrow window.
const WIDTH: f32 = 380.;
const NARROW_WIDTH: f32 = 320.;
/// The pane lines it shows.
const OUTPUT_LINES: usize = 8;
/// How wide the Where block's labels are.
const LABEL_WIDTH: f32 = 96.;

impl SheprdWindow {
    /// Whether the inspector shows `row`.
    pub(super) fn overview_inspects(&self, row: &Row) -> bool {
        self.overview.inspector.is_open() && self.overview.inspected.as_ref() == Some(&row.pick())
    }

    pub(super) fn inspect_overview_row(&mut self, row: &Row, cx: &mut Context<Self>) {
        self.overview.menu = None;
        self.overview.inspector_menu = false;
        self.overview.inspected = Some(row.pick());
        self.overview.inspector.set(true, motion::now(), false);
        self.refresh_overview_output(cx);
        cx.notify();
    }

    pub(super) fn close_overview_inspector(&mut self, cx: &mut Context<Self>) {
        if !self.overview.inspector.is_open() {
            return;
        }
        self.overview.inspector.set(false, motion::now(), false);
        self.overview.inspector_menu = false;
        cx.notify();
    }

    /// Moves the inspector to the row below, or above, as the list orders
    /// them; with none inspected, to the first or last.
    fn step_overview_inspector(&mut self, down: bool, cx: &mut Context<Self>) {
        let sections = self.overview_page_sections(cx);
        let order: Vec<&Row> = sections.active(self.overview.idle_open).collect();
        let Some(last) = order.len().checked_sub(1) else {
            return;
        };
        let current = self
            .overview
            .inspected
            .as_ref()
            .filter(|_| self.overview.inspector.is_open())
            .and_then(|pick| order.iter().position(|row| row.pick() == *pick));
        let next = match (current, down) {
            (None, true) => 0,
            (None, false) => last,
            (Some(at), true) => (at + 1).min(last),
            (Some(at), false) => at.saturating_sub(1),
        };
        if let Some(row) = order.get(next).map(|row| (*row).clone()) {
            self.inspect_overview_row(&row, cx);
        }
    }

    /// The page's keys, while its section has focus and no dialog is open.
    pub(crate) fn overview_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.overview.reply_to.is_empty() || event.keystroke.modifiers.modified() {
            return;
        }
        match event.keystroke.key.as_str() {
            "escape" if self.overview.inspector.is_open() => self.close_overview_inspector(cx),
            "down" => self.step_overview_inspector(true, cx),
            "up" => self.step_overview_inspector(false, cx),
            "enter" if self.overview.inspector.is_open() => {
                let sections = self.overview_page_sections(cx);
                let Some(row) = self.inspected_row(&sections).map(|(row, _)| row.clone()) else {
                    return;
                };
                self.open_overview_row(&row, window, cx);
            }
            _ => return,
        }
        cx.stop_propagation();
    }

    /// The row the inspector shows, and where it is listed.
    pub(super) fn inspected_row<'a>(&self, sections: &'a Sections) -> Option<(&'a Row, Shelf)> {
        let pick = self.overview.inspected.as_ref()?;
        sections
            .active(true)
            .map(|row| (row, Shelf::Active))
            .chain(
                sections
                    .snoozed
                    .iter()
                    .map(|(row, until)| (row, Shelf::Snoozed(*until))),
            )
            .chain(sections.settled.iter().map(|row| (row, Shelf::Settled)))
            .find(|(row, _)| row.pick() == *pick)
    }

    /// Reads the end of the inspected agent's pane from what the window
    /// holds, as a blocked row's excerpt is read.
    pub(super) fn refresh_overview_output(&mut self, cx: &mut Context<Self>) {
        let output = self.overview_output_now();
        if output != self.overview.output {
            self.overview.output = output;
            cx.notify();
        }
    }

    fn overview_output_now(&self) -> Option<excerpt::Excerpt> {
        if self.activity_section() != Some(ActivityPanel::Overview)
            || !self.overview.inspector.is_open()
        {
            return None;
        }
        let Some(Pick::Pane { endpoint, pane }) = &self.overview.inspected else {
            return None;
        };
        let (index, host) = self
            .endpoints
            .iter()
            .enumerate()
            .find(|(_, host)| host.id == *endpoint)?;
        let live = if index == self.selected_endpoint {
            &self.live
        } else {
            &host.live
        };
        let boot = live.snapshot.as_deref()?.boot_id.as_str();
        let since = self.overview.since.get(endpoint, pane);
        let lines = excerpt::of_pane_lines(
            live.surface.as_ref(),
            &host.last_seen,
            boot,
            pane,
            since,
            OUTPUT_LINES,
        )?;
        Some(excerpt::Excerpt {
            endpoint: endpoint.clone(),
            pane: pane.clone(),
            lines,
        })
    }

    /// The inspector, while a row is inspected or it is sliding away.
    pub(super) fn render_overview_inspector(
        &self,
        frame: &Frame,
        sections: &Sections,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let toggle = self.overview.inspector;
        let now = motion::now();
        let moving = !cfg!(test) && toggle.moving(now);
        if !toggle.is_open() && !moving {
            return None;
        }
        let (row, shelf) = self.inspected_row(sections)?;
        if moving {
            window.request_animation_frame();
        }
        let shown = if cfg!(test) { 1. } else { toggle.shown(now) };
        let width = if self.viewport_width < super::NARROW {
            NARROW_WIDTH
        } else {
            WIDTH
        };
        let look = &frame.look;
        let theme = look.theme;
        let body = div()
            .id("overview-inspector-body")
            .w(px(width))
            .h_full()
            .flex()
            .flex_col()
            .overflow_y_scroll()
            .opacity(shown)
            .child(self.inspector_head(frame, row, shelf, cx))
            .children(self.inspector_asks(look, row, shelf, cx))
            .child(inspector_where(look, row))
            .child(self.inspector_doing(frame, row, shelf))
            .children(self.inspector_output(look, row));
        Some(
            div()
                .debug_selector(|| "overview-inspector".into())
                .flex_none()
                .h_full()
                .w(px(width * shown))
                .overflow_hidden()
                .flex()
                .flex_col()
                .border_l_1()
                .border_color(rgb(theme.active))
                .bg(rgb(theme.surface))
                .child(div().flex_1().min_h_0().child(body))
                .child(self.inspector_foot(look, row, shelf, width, cx))
                .into_any_element(),
        )
    }

    fn inspector_head(
        &self,
        frame: &Frame,
        row: &Row,
        shelf: Shelf,
        cx: &mut Context<Self>,
    ) -> Div {
        let look = &frame.look;
        let theme = look.theme;
        let state = match row.state {
            State::Blocked | State::Failed => fl!("overview-needs-you"),
            State::Working => fl!("overview-working"),
            State::Done => fl!("overview-ready-for-review"),
            State::Idle => fl!("overview-idle"),
        };
        let state = match shelf {
            Shelf::Snoozed(_) => fl!("overview-snoozed"),
            Shelf::Settled => fl!("overview-settled"),
            _ => state,
        };
        let since = row
            .since
            .map(|since| presets::elapsed(since, frame.now))
            .map(|since| format!(" · {since}"))
            .unwrap_or_default();
        div()
            .px_4()
            .pt_3()
            .pb_3()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .text_size(look.small())
                    .text_color(rgb(theme.subtext()))
                    .child(disc(look, row))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(format!("{state}{since}")),
                    )
                    .child(
                        div()
                            .id("overview-inspector-close")
                            .debug_selector(|| "overview-inspector-close".into())
                            .size(px(24.))
                            .flex_none()
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(corners::CONTROL))
                            .cursor_pointer()
                            .hover(|style| style.bg(rgb(theme.active)))
                            .child(crate::icons::icon("icons/close.svg", 12., theme.muted))
                            .on_click(cx.listener(|this, _, _, cx| {
                                cx.stop_propagation();
                                this.close_overview_inspector(cx);
                            })),
                    ),
            )
            .child(
                div()
                    .debug_selector(|| "overview-inspector-title".into())
                    .text_size(px(look.ui.size + 3.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(row.title.clone()),
            )
    }

    /// What a blocked agent asks, or why a run failed, with a way to answer.
    fn inspector_asks(
        &self,
        look: &Look,
        row: &Row,
        shelf: Shelf,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let theme = look.theme;
        let lines: Vec<String> = match row.state {
            State::Blocked => self.overview_excerpt(row)?.clone(),
            State::Failed => vec![row.detail.clone()],
            _ => return None,
        };
        let blocked = look.status(AgentStatus::Blocked);
        let reply = row.clone();
        let replies = shelf == Shelf::Active && row.reply_pane().is_some();
        Some(
            div().px_4().pb_3().child(
                div()
                    .debug_selector(|| "overview-inspector-asks".into())
                    .p_3()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .rounded(px(corners::PANEL))
                    .border_1()
                    .border_color(rgb(crate::config::mix(theme.background, blocked, 35)))
                    .bg(rgb(crate::config::mix(theme.background, blocked, 8)))
                    .children(lines.into_iter().map(|line| {
                        look.mono(line)
                            .whitespace_normal()
                            .text_color(rgb(theme.foreground))
                    }))
                    .when(replies, |asks| {
                        asks.child(
                            div().flex().child(
                                pill(
                                    "overview-inspector-reply".into(),
                                    "icons/pencil.svg",
                                    fl!("overview-reply"),
                                    look,
                                )
                                .on_click(cx.listener(
                                    move |this, _, window, cx| {
                                        cx.stop_propagation();
                                        this.open_overview_reply(vec![reply.clone()], window, cx);
                                    },
                                )),
                            ),
                        )
                    }),
            ),
        )
    }

    fn inspector_doing(&self, frame: &Frame, row: &Row, shelf: Shelf) -> Div {
        let look = &frame.look;
        let text = match shelf {
            Shelf::Snoozed(until) => {
                fl!("overview-wakes", time = presets::wakes(until, &frame.local))
            }
            _ => super::row::doing(row),
        };
        block(look, fl!("overview-inspector-doing")).child(
            div()
                .debug_selector(|| "overview-inspector-doing".into())
                .child(text),
        )
    }

    fn inspector_output(&self, look: &Look, row: &Row) -> Option<Div> {
        let theme = look.theme;
        // A blocked agent's pane is what it asks, shown above already.
        if row.state == State::Blocked && self.overview_excerpt(row).is_some() {
            return None;
        }
        let (endpoint, pane) = row.reply_pane()?;
        let output = self
            .overview
            .output
            .as_ref()
            .filter(|output| output.endpoint == endpoint && output.pane == pane)?;
        Some(
            block(look, fl!("overview-inspector-output")).child(
                div()
                    .debug_selector(|| "overview-inspector-output".into())
                    .p_2()
                    .flex()
                    .flex_col()
                    .rounded(px(corners::SMALL))
                    .bg(rgb(theme.active))
                    .children(output.lines.iter().map(|line| {
                        look.mono(line.clone())
                            .text_color(rgb(theme.subtext()))
                            .truncate()
                    })),
            ),
        )
    }

    fn inspector_foot(
        &self,
        look: &Look,
        row: &Row,
        shelf: Shelf,
        width: f32,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = look.theme;
        let (open, snooze, settle) = (row.clone(), row.clone(), (row.key.clone(), row.state));
        let mut foot = div()
            .w(px(width))
            .flex_none()
            .px_4()
            .py_3()
            .flex()
            .items_center()
            .gap_2()
            .border_t_1()
            .border_color(rgb(theme.active))
            .child(
                div()
                    .id("overview-inspector-open")
                    .debug_selector(|| "overview-inspector-open".into())
                    .flex_1()
                    .h(px(28.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(corners::CONTROL))
                    .cursor_pointer()
                    .bg(rgb(theme.primary()))
                    .text_color(rgb(theme.text_on(theme.primary())))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(fl!("overview-open"))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.open_overview_row(&open, window, cx);
                    })),
            );
        if shelf != Shelf::Active {
            return foot.child(restore_action(
                "inspector",
                shelf,
                row.key.clone(),
                look,
                cx,
            ));
        }
        foot = foot
            .child(
                div()
                    .relative()
                    .child(
                        pill(
                            "overview-inspector-snooze".into(),
                            "icons/coffee.svg",
                            fl!("overview-snooze"),
                            look,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            cx.stop_propagation();
                            this.overview.inspector_menu = !this.overview.inspector_menu;
                            cx.notify();
                        })),
                    )
                    .when(self.overview.inspector_menu, |button| {
                        button.child(
                            deferred(div().absolute().bottom(px(28.)).right_0().child(
                                motion::pop_in(
                                    self.snooze_menu(
                                        vec![(snooze.key.clone(), snooze.state)],
                                        look,
                                        cx,
                                    ),
                                    "overview-inspector-snooze-menu",
                                ),
                            ))
                            .with_priority(1),
                        )
                    }),
            )
            .child(
                pill(
                    "overview-inspector-settle".into(),
                    "icons/check.svg",
                    fl!("overview-settle"),
                    look,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    let (key, state) = &settle;
                    this.mark_overview_row(cx, |marks| marks.settle(key, *state));
                })),
            );
        foot
    }
}

/// A titled block of the inspector.
fn block(look: &Look, title: String) -> Div {
    let theme = look.theme;
    div()
        .px_4()
        .py_3()
        .flex()
        .flex_col()
        .gap_2()
        .border_t_1()
        .border_color(rgb(theme.active))
        .child(
            div()
                .text_size(look.small())
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(theme.muted))
                .child(title),
        )
}

/// Where the agent runs, a line per fact it has.
fn inspector_where(look: &Look, row: &Row) -> Div {
    let theme = look.theme;
    let line = |label: String, value: AnyElement| {
        div()
            .flex()
            .items_center()
            .gap_2()
            .child(
                div()
                    .w(px(LABEL_WIDTH))
                    .flex_none()
                    .text_color(rgb(theme.muted))
                    .child(label),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(value),
            )
    };
    let text = |text: String| div().min_w_0().truncate().child(text).into_any_element();
    let mono = |text: String| look.mono(text).min_w_0().truncate().into_any_element();
    let place = &row.place;
    let mut block = block(look, fl!("overview-inspector-where"))
        .debug_selector(|| "overview-inspector-where".into());
    if !row.host.is_empty() {
        block = block.child(line(fl!("overview-inspector-host"), text(row.host.clone())));
    }
    match &place.repository {
        Some(repository) => {
            block = block.child(line(
                fl!("overview-inspector-repository"),
                text(repository.clone()),
            ));
        }
        None if !row.workspace.is_empty() => {
            block = block.child(line(
                fl!("overview-inspector-workspace"),
                text(row.workspace.clone()),
            ));
        }
        None => {}
    }
    if let Some(folder) = &place.folder {
        block = block.child(line(fl!("overview-inspector-folder"), mono(folder.clone())));
    }
    if let Some(checkout) = &place.checkout {
        let value = match checkout {
            super::place::Checkout::Main => text(fl!("overview-main-checkout")),
            super::place::Checkout::Linked(name) => mono(name.clone()),
        };
        block = block.child(line(fl!("overview-inspector-checkout"), value));
    }
    if let Some(branch) = row.branch.as_deref().filter(|branch| !branch.is_empty()) {
        let drift = place
            .ahead_behind
            .filter(|(ahead, behind)| *ahead > 0 || *behind > 0)
            .map(|(ahead, behind)| fl!("overview-inspector-drift", ahead = ahead, behind = behind));
        block = block.child(line(
            fl!("overview-inspector-branch"),
            div()
                .min_w_0()
                .flex()
                .items_center()
                .gap_2()
                .child(look.mono(branch.to_owned()).min_w_0().truncate())
                .when_some(drift, |value, drift| {
                    value.child(look.mono(drift).flex_none())
                })
                .into_any_element(),
        ));
    }
    if let Some(pr) = row.pr {
        let checks = match pr.checks {
            Some(Outcome::Passed) => Some(fl!("overview-checks-passed")),
            Some(Outcome::Failed) => Some(fl!("overview-checks-failed")),
            Some(Outcome::Pending) => Some(fl!("overview-checks-pending")),
            Some(Outcome::Skipped) | None => None,
        };
        block = block.child(line(
            fl!("overview-inspector-pull-request"),
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(pr_chip(look, pr))
                .when_some(checks, |value, checks| {
                    value.child(div().text_color(rgb(theme.subtext())).child(checks))
                })
                .into_any_element(),
        ));
    }
    block
}
