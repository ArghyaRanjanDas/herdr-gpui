//! One row of the Overview's list: the agent's state and kind in a disc,
//! then three lines. The first is what it works on, with its pull request
//! and how long it has been so; the second is where it runs (host,
//! repository, checkout, branch); the third is what it is doing, or what it
//! asks when blocked. Hovering offers Reply, Snooze, Settle, Pin, and Open,
//! or on a closed agent Reopen and Forget. A click shows it in the
//! inspector, a double click opens it, and Shift or Cmd/Ctrl click selects
//! it for the batch bar.

use super::{
    Key, Marks, Row, State,
    place::{self, Checkout},
    presets,
    view::{Frame, muted_mark, pill, pr_chip, tag},
};
use crate::{SheprdWindow, config::corners, devices_overview::Look, i18n::fl, icons::AgentIcon};
use gpui::{prelude::*, *};
use sheprd_client::protocol::AgentStatus;
use std::time::SystemTime;

/// How wide a row's state disc is.
pub(super) const DISC: f32 = 26.;
/// The least a title keeps when the window is narrow.
const TITLE_MIN: f32 = 140.;

/// Where a row is drawn, which decides its actions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Shelf {
    Active,
    Snoozed(SystemTime),
    Settled,
    /// With the closed agent's id and when it closed.
    Closed(u64, SystemTime),
}

impl SheprdWindow {
    pub(super) fn overview_row(
        &self,
        frame: &Frame,
        row: &Row,
        shelf: Shelf,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let look = &frame.look;
        let theme = look.theme;
        // A closed agent may share its key with others, closed or running.
        let selector = match shelf {
            Shelf::Closed(id, _) => format!("overview-closed-{id}"),
            _ => format!("overview-row-{}", row.key.selector()),
        };
        let group = SharedString::from(selector.clone());
        let mark = Marks::of(cx).and_then(|marks| marks.get(&row.key));
        let woke = mark.is_some_and(|mark| mark.woke && shelf == Shelf::Active);
        let pinned = mark.is_some_and(|mark| mark.pinned);
        let menu_open = self.overview.menu.as_ref() == Some(&row.key);
        let selected = shelf == Shelf::Active && self.overview.selection.contains(&row.pick());
        let inspected = !matches!(shelf, Shelf::Closed(..)) && self.overview_inspects(row);
        let actions = self.overview_actions(row, shelf, pinned, &group, menu_open, look, cx);
        let clicked = row.clone();
        let title_selector = match shelf {
            Shelf::Closed(id, _) => format!("overview-closed-title-{id}"),
            _ => format!("overview-title-{}", row.key.selector()),
        };
        let since = match shelf {
            Shelf::Closed(_, closed) => Some(closed),
            _ => row.since,
        };
        let what = match shelf {
            Shelf::Snoozed(until) => div().truncate().text_color(rgb(theme.muted)).child(fl!(
                "overview-wakes",
                time = presets::wakes(until, &frame.local)
            )),
            _ => self.overview_what(look, row, shelf == Shelf::Active),
        };
        div()
            .id(SharedString::from(selector.clone()))
            .debug_selector(move || selector.clone())
            .group(group)
            .relative()
            .flex_none()
            .px_2()
            .py(px(7.))
            .flex()
            .items_start()
            .gap_3()
            .rounded(px(corners::CONTROL))
            .cursor_pointer()
            .hover(|style| style.bg(rgb(theme.active)))
            .when(selected, |row| row.bg(rgb(theme.active)))
            .when(inspected, |row| row.bg(rgb(theme.primary_wash())))
            .when(shelf != Shelf::Active, |row| row.opacity(0.7))
            .child(disc(look, row))
            .child(
                div()
                    .debug_selector(move || title_selector.clone())
                    .flex_1()
                    .min_w(px(TITLE_MIN))
                    .flex()
                    .flex_col()
                    .gap(px(1.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(row.title.clone()),
                            )
                            .when(woke, |title| title.child(tag(look, fl!("overview-woke"))))
                            .when(row.muted, |title| {
                                title.child(muted_mark(row.key.selector(), theme))
                            })
                            .child(div().flex_1())
                            .when_some(row.pr, |line, pr| line.child(pr_chip(look, pr)))
                            .child(
                                look.mono(
                                    since
                                        .map(|since| presets::elapsed(since, frame.now))
                                        .unwrap_or_default(),
                                )
                                .flex_none(),
                            ),
                    )
                    .child(place_line(look, row).text_size(look.small()))
                    .child(what.text_size(look.small())),
            )
            .child(actions)
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                let modifiers = event.modifiers();
                if shelf == Shelf::Active && (modifiers.shift || modifiers.secondary(cx)) {
                    this.select_overview_row(&clicked, modifiers.shift, cx);
                } else if let Shelf::Closed(id, _) = shelf {
                    this.open_closed_agent(id, window, cx);
                } else if event.click_count() > 1 {
                    this.open_overview_row(&clicked, window, cx);
                } else {
                    this.inspect_overview_row(&clicked, cx);
                }
            }))
            .into_any_element()
    }

    /// A row's third line: what a blocked agent's pane asks, a failed run's
    /// reason, else the words its integration chose for its state.
    pub(super) fn overview_what(&self, look: &Look, row: &Row, active: bool) -> Div {
        let theme = look.theme;
        let asks = self
            .overview_excerpt(row)
            .filter(|_| active && row.state == State::Blocked)
            .and_then(|lines| lines.last());
        let selector = format!("overview-excerpt-{}", row.key.selector());
        match (asks, row.state) {
            (Some(line), _) => div()
                .debug_selector(move || selector.clone())
                .truncate()
                .text_color(rgb(look.status(AgentStatus::Blocked)))
                .child(line.clone()),
            (None, State::Failed) => div()
                .truncate()
                .text_color(rgb(look.status(AgentStatus::Blocked)))
                .child(row.detail.clone()),
            (None, _) => div()
                .truncate()
                .text_color(rgb(theme.muted))
                .child(doing(row)),
        }
    }

    /// The end of `row`'s pane, when the page holds it.
    pub(super) fn overview_excerpt(&self, row: &Row) -> Option<&Vec<String>> {
        let (endpoint, pane) = row.reply_pane()?;
        self.overview
            .excerpts
            .iter()
            .find(|excerpt| excerpt.endpoint == endpoint && excerpt.pane == pane)
            .map(|excerpt| &excerpt.lines)
    }

    #[allow(clippy::too_many_arguments)]
    fn overview_actions(
        &self,
        row: &Row,
        shelf: Shelf,
        pinned: bool,
        group: &SharedString,
        menu_open: bool,
        look: &Look,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = look.theme;
        let key = match shelf {
            Shelf::Closed(id, _) => id.to_string(),
            _ => row.key.selector(),
        };
        let action = |name: &'static str, icon: &'static str, label: String| {
            pill(format!("overview-{name}-{key}"), icon, label, look)
        };
        let (snooze, settle, pin, restore, open, reply) = (
            row.key.clone(),
            (row.key.clone(), row.state),
            row.key.clone(),
            row.key.clone(),
            row.clone(),
            row.clone(),
        );
        let mut actions = div()
            .absolute()
            .right(px(6.))
            .top(px(4.))
            .p(px(4.))
            .flex()
            .gap_1()
            .rounded(px(corners::CONTROL))
            .bg(rgb(theme.active))
            .when(!menu_open, |actions| {
                actions
                    .opacity(0.)
                    .group_hover(group.clone(), |style| style.opacity(1.))
            });
        if let Shelf::Closed(id, _) = shelf {
            let reopenable = self
                .overview
                .closed
                .get(id)
                .and_then(super::reopen::kind)
                .is_some();
            if reopenable {
                actions = actions.child(
                    action("reopen", "icons/play.svg", fl!("overview-reopen")).on_click(
                        cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            this.show_activity_panel(
                                crate::sidebar::ActivityPanel::Workspaces,
                                window,
                                cx,
                            );
                            this.activity.return_to = Some(crate::sidebar::ActivityPanel::Overview);
                            this.reopen_closed_agent(id, cx);
                            window.focus(&this.focus, cx);
                        }),
                    ),
                );
            }
            return actions.child(
                action("forget", "icons/close.svg", fl!("overview-forget")).on_click(cx.listener(
                    move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.overview.closed.forget(id);
                        cx.notify();
                    },
                )),
            );
        }
        if shelf == Shelf::Active {
            if row.reply_pane().is_some() {
                actions = actions.child(
                    action("reply", "icons/pencil.svg", fl!("overview-reply")).on_click(
                        cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            this.open_overview_reply(vec![reply.clone()], window, cx);
                        }),
                    ),
                );
            }
            actions = actions
                .child(
                    action("snooze", "icons/coffee.svg", fl!("overview-snooze")).on_click(
                        cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.overview.menu = (this.overview.menu.as_ref() != Some(&snooze))
                                .then(|| snooze.clone());
                            cx.notify();
                        }),
                    ),
                )
                .child(
                    action("settle", "icons/check.svg", fl!("overview-settle")).on_click(
                        cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            let (key, state) = &settle;
                            this.mark_overview_row(cx, |marks| marks.settle(key, *state));
                        }),
                    ),
                )
                .child(
                    action(
                        "pin",
                        "icons/lock.svg",
                        if pinned {
                            fl!("overview-unpin")
                        } else {
                            fl!("overview-pin")
                        },
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.mark_overview_row(cx, |marks| marks.toggle_pin(&pin));
                    })),
                );
        } else {
            actions = actions.child(restore_action(&key, shelf, restore, look, cx));
        }
        actions = actions.child(
            action("open", "icons/arrow-right.svg", fl!("overview-open")).on_click(cx.listener(
                move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.open_overview_row(&open, window, cx);
                },
            )),
        );
        if menu_open {
            actions = actions.child(
                deferred(
                    div()
                        .absolute()
                        .top(px(30.))
                        .right_0()
                        .child(crate::motion::pop_in(
                            self.snooze_menu(vec![(row.key.clone(), row.state)], look, cx),
                            "overview-snooze-menu",
                        )),
                )
                .with_priority(1),
            );
        }
        actions
    }
}

/// Wake now on a snoozed row, Unsettle on a settled one. `id` names the
/// button after the row or the inspector showing it.
pub(super) fn restore_action(
    id: &str,
    shelf: Shelf,
    key: Key,
    look: &Look,
    cx: &mut Context<SheprdWindow>,
) -> Stateful<Div> {
    let label = if shelf == Shelf::Settled {
        fl!("overview-unsettle")
    } else {
        fl!("overview-wake-now")
    };
    pill(
        format!("overview-restore-{id}"),
        "icons/refresh.svg",
        label,
        look,
    )
    .on_click(cx.listener(move |this, _, _, cx| {
        cx.stop_propagation();
        this.mark_overview_row(cx, |marks| marks.release(&key));
    }))
}

/// What a row says its agent is doing: its integration's words, else its
/// name and state, as `pi · blocked`. A failed run's is why it stopped.
pub(super) fn doing(row: &Row) -> String {
    if let Some(doing) = &row.doing {
        return doing.clone();
    }
    if row.state == State::Failed {
        return row.detail.clone();
    }
    let state = crate::sidebar::status_text(row.state.status());
    if row.detail.is_empty() {
        state
    } else {
        fl!(
            "overview-row-doing",
            agent = row.detail.as_str(),
            state = state.as_str()
        )
    }
}

/// The agent's kind in a disc tinted by its state; a failed run's mark is
/// the error sign.
pub(super) fn disc(look: &Look, row: &Row) -> Div {
    let theme = look.theme;
    let color = look.status(row.state.status());
    let icon = match row.state {
        State::Failed => crate::icons::icon("icons/error.svg", 13., color),
        _ if row.identity.is_none() && matches!(row.open, super::Open::Run(_)) => {
            crate::icons::icon("icons/fan-out.svg", 13., theme.foreground)
        }
        _ => crate::icons::icon(
            AgentIcon::from_identity(row.identity.as_deref()).path(),
            13.,
            theme.foreground,
        ),
    };
    let fill = if row.state == State::Idle { 0 } else { 18 };
    div()
        .size(px(DISC))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .border_1()
        .border_color(rgb(crate::config::mix(theme.background, color, 55)))
        .bg(rgb(crate::config::mix(theme.background, color, fill)))
        .child(icon)
}

/// Where `row`'s agent runs, on one line: host › repository (else
/// workspace) › checkout › branch.
pub(super) fn place_line(look: &Look, row: &Row) -> Div {
    place_parts(look, row, true)
}

/// [`place_line`] without the host, where something else names it.
pub(super) fn place_parts(look: &Look, row: &Row, host: bool) -> Div {
    let theme = look.theme;
    let separator = || div().flex_none().text_color(rgb(theme.muted)).child("›");
    let mut line = div()
        .min_w_0()
        .overflow_hidden()
        .whitespace_nowrap()
        .flex()
        .items_center()
        .gap(px(5.))
        .text_color(rgb(theme.subtext()));
    if host && !row.host.is_empty() {
        line = line.child(
            div()
                .flex_none()
                .flex()
                .items_center()
                .gap_1()
                .child(crate::icons::icon("icons/computer.svg", 11., theme.muted))
                .child(row.host.clone()),
        );
    }
    let project = row
        .place
        .repository
        .clone()
        .unwrap_or_else(|| row.workspace.clone());
    if !project.is_empty() {
        if host {
            line = line.child(separator());
        }
        line = line.child(
            div()
                .flex_none()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(theme.foreground))
                .child(project),
        );
    }
    match &row.place.checkout {
        Some(Checkout::Linked(name)) => {
            line = line.child(separator()).child(
                look.mono(name.clone())
                    .flex_none()
                    .text_color(rgb(theme.ink(theme.palette[4]))),
            );
        }
        Some(Checkout::Main) => {
            line = line.child(separator()).child(
                div()
                    .flex_none()
                    .text_color(rgb(theme.muted))
                    .child(fl!("overview-main-checkout")),
            );
        }
        None => {}
    }
    let branch = row
        .branch
        .as_deref()
        .filter(|branch| !branch.is_empty())
        .filter(|branch| {
            row.place
                .worktree()
                .is_none_or(|worktree| !place::repeats(branch, worktree))
        });
    if let Some(branch) = branch {
        line = line
            .child(separator())
            .child(look.mono(branch.to_owned()).min_w_0().truncate());
    }
    line
}
