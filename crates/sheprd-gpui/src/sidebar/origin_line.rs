//! The clickable line under a workspace row that shows the issue, pull request,
//! or Beads task the space was created from. Clicking it brings the user to
//! that item in Sheprd's Orchestrator.
// i18n: migrated

use super::{label_text, line_height};
use crate::{
    config::{FontConfig, Theme, corners},
    direction::Logical,
    i18n::fl,
    space_origin::SpaceOrigin,
};
use gpui::{prelude::*, *};

/// One truncated, clickable line showing where a space came from, starting at
/// `padding.0` and ending `padding.1` before the row's edge.
pub(super) fn element(
    key: &str,
    origin: &SpaceOrigin,
    padding: (f32, f32),
    font: &FontConfig,
    theme: &Theme,
) -> Stateful<Div> {
    let selector = format!("origin-line-{key}");
    let size = (font.size * 0.85).round();
    let accent = origin.kind.color(theme);
    let foreground = theme.foreground;
    let surface = theme.surface;
    let accessible = match &origin.title {
        Some(title) => fl!(
            "sidebar-origin-created-from",
            identifier = origin.identifier.as_str(),
            title = title.as_str()
        ),
        None => fl!(
            "sidebar-origin-created-from-id",
            identifier = origin.identifier.as_str()
        ),
    };
    let tooltip_text = accessible.clone();
    div()
        .id(SharedString::from(selector.clone()))
        .debug_selector(move || selector)
        .role(Role::Button)
        .aria_label(accessible)
        .h(px(line_height(font)))
        .flex_none()
        .row()
        .items_center()
        .gap(px(4.))
        .w_full()
        .min_w_0()
        .ps(px(padding.0))
        .pe(px(padding.1))
        .rounded(px(corners::SMALL))
        .hover(|row| row.bg(rgb(theme.active)))
        .text_size(px(size))
        .cursor_pointer()
        .tooltip(move |_, cx| {
            cx.new(|_| crate::usage::Hint {
                text: tooltip_text.clone().into(),
                foreground,
                surface,
            })
            .into()
        })
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(
            svg()
                .path(origin.kind.icon())
                .size(px(size))
                .flex_none()
                .text_color(rgb(accent)),
        )
        .child(
            div()
                .flex_none()
                .text_color(rgb(accent))
                .child(label_text(&origin.identifier)),
        )
        .when_some(origin.title.as_deref(), |row, title| {
            row.child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(rgb(theme.muted))
                    .child(label_text(title)),
            )
        })
}
