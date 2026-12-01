//! The small marks the tool pane draws: each kind of call as a tinted glyph,
//! where a call stands as one mark, the turn's counts in the header, and the
//! By tool / Timeline switch.
use super::super::Hues;
use crate::{
    chat::{tool_pane::Tally, tool_state::ToolState},
    config::{Theme, corners, mix},
    i18n::fl,
};
use gpui::{prelude::*, *};
use sheprd_chat_protocol::ToolKind;

/// The side of a kind's glyph and of the slot a state's mark sits in.
const GLYPH: f32 = 18.;
const MARK: f32 = 14.;

fn kind_icon(kind: ToolKind) -> &'static str {
    match kind {
        ToolKind::Read => "icons/file.svg",
        ToolKind::Edit => "icons/pencil.svg",
        ToolKind::Delete => "icons/trash.svg",
        ToolKind::Move => "icons/arrow-right.svg",
        ToolKind::Search => "icons/search.svg",
        ToolKind::Execute => "icons/terminal.svg",
        ToolKind::Think => "icons/brain.svg",
        ToolKind::Fetch => "icons/globe.svg",
        ToolKind::SwitchMode => "icons/settings.svg",
        ToolKind::Subagent => "icons/fan-out.svg",
        ToolKind::Other => "icons/code.svg",
    }
}

/// The color a kind's glyph is tinted: commands, reads, and changes apart
/// at a glance, from the theme's own palette.
fn kind_color(kind: ToolKind, theme: &Theme) -> u32 {
    let slot = match kind {
        ToolKind::Execute => 5,
        ToolKind::Read | ToolKind::Search | ToolKind::Fetch => 6,
        ToolKind::Edit | ToolKind::Delete | ToolKind::Move => 3,
        ToolKind::Think | ToolKind::Subagent => 4,
        ToolKind::SwitchMode | ToolKind::Other => return theme.subtext(),
    };
    theme.ink(theme.palette[slot])
}

/// A kind's icon on a wash of its color.
pub(super) fn kind_glyph(kind: ToolKind, theme: &Theme) -> Div {
    let color = kind_color(kind, theme);
    div()
        .flex_none()
        .size(px(GLYPH))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(corners::SMALL + 1.))
        .bg(rgb(mix(theme.background, color, 14)))
        .child(
            svg()
                .path(kind_icon(kind))
                .size(px(11.))
                .text_color(rgb(color)),
        )
}

/// A failed call's mark and count, in the chat's red.
pub(super) fn failed_color(theme: &Theme) -> u32 {
    Hues::of(theme).red
}

/// A running call's mark, time, and row, in the blue the working row's dot
/// takes while a step runs.
pub(super) fn running_color(theme: &Theme) -> u32 {
    Hues::of(theme).blue
}

/// Where a call stands, as one mark in a slot of fixed width so the column
/// lines up: a dot while it runs, a ring while it waits, a cross when it
/// failed, a square when it stopped, and a quiet check when it is done.
pub(super) fn state_mark(state: ToolState, theme: &Theme) -> Div {
    let slot = div()
        .flex_none()
        .size(px(MARK))
        .flex()
        .items_center()
        .justify_center();
    let icon = |path: &'static str, size: f32, color: u32| {
        svg().path(path).size(px(size)).text_color(rgb(color))
    };
    match state {
        ToolState::Done => slot.child(icon("icons/check.svg", 11., theme.muted)),
        ToolState::Failed => slot.child(icon("icons/close.svg", 10., failed_color(theme))),
        ToolState::Stopped => slot.child(icon("icons/stop.svg", 10., theme.subtext())),
        ToolState::Running => slot.child(
            div()
                .size(px(7.))
                .rounded_full()
                .bg(rgb(running_color(theme))),
        ),
        ToolState::Pending => slot.child(
            div()
                .size(px(7.))
                .rounded_full()
                .border_1()
                .border_color(rgb(Hues::of(theme).yellow)),
        ),
    }
}

/// The header's counts: what is running and what failed in words, done as
/// a bare number beside its check.
pub(super) fn summary(tally: Tally, theme: &Theme) -> Div {
    let item = |state, text: String, color: u32| {
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(2.))
            .text_color(rgb(color))
            .child(state_mark(state, theme))
            .child(text)
    };
    div()
        .flex()
        .flex_wrap()
        .min_w_0()
        .items_center()
        .gap_x(px(10.))
        .gap_y(px(2.))
        .when(tally.running > 0, |row| {
            row.child(item(
                ToolState::Running,
                fl!("chat-activity-tools-running", count = tally.running),
                running_color(theme),
            ))
        })
        .when(tally.pending > 0, |row| {
            row.child(item(
                ToolState::Pending,
                fl!("chat-activity-tools-pending", count = tally.pending),
                theme.subtext(),
            ))
        })
        .when(tally.failed > 0, |row| {
            row.child(item(
                ToolState::Failed,
                fl!("chat-activity-tools-failed", count = tally.failed),
                failed_color(theme),
            ))
        })
        .when(tally.done > 0, |row| {
            row.child(item(
                ToolState::Done,
                tally.done.to_string(),
                theme.subtext(),
            ))
        })
}

/// The By tool / Timeline switch's track: a small pill a step smaller than
/// the pane's text, inset from the header's edges. Its two options go inside.
pub(super) fn segments(text: Pixels, theme: &Theme) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .p(px(2.))
        .rounded_full()
        .text_size(px((f32::from(text) - 1.).max(10.)))
        .bg(rgb(mix(theme.background, theme.active, 70)))
}

/// One option of the switch, raised on the track when it is the one shown.
pub(super) fn segment(option: Stateful<Div>, selected: bool, theme: &Theme) -> Stateful<Div> {
    let option = option.px(px(10.)).py(px(1.)).rounded_full();
    if selected {
        option
            .bg(rgb(theme.background))
            .text_color(rgb(theme.foreground))
            .border_1()
            .border_color(rgb(theme.active))
    } else {
        option.border_1().border_color(transparent_black())
    }
}
