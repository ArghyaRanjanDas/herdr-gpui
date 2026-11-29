//! The clickable origin pill in the title bar / tab strip, showing the issue,
//! pull request, or Beads task the active space or tab was created from.
// i18n: migrated

use crate::{
    SheprdWindow,
    config::{corners, mix},
    direction::Logical,
    fonts::StyledFont,
    i18n::fl,
};
use gpui::{prelude::*, *};

/// Minimum window width that shows the item's truncated title beside its
/// identifier; narrower windows keep the compact icon + identifier badge so
/// the Git and account controls keep their room.
const ORIGIN_TITLE_MIN_WIDTH: f32 = 720.;

/// Maximum width of the truncated title inside the origin pill.
const ORIGIN_TITLE_MAX_WIDTH: f32 = 180.;

impl SheprdWindow {
    /// Clickable pill for the active tab or workspace's creation origin, placed
    /// in `titlebar_end` (which renders inside the tab strip when tabs live in
    /// the title bar, and in the title bar otherwise).
    pub(super) fn render_origin_button(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        if self.activity_section().is_some() {
            return None;
        }
        let origin = self.active_origin(cx)?;
        let theme = &self.theme;
        let font = &self.config.ui;
        let accent = origin.kind.color(theme);
        let fill = mix(theme.surface, accent, 14);
        let hover_fill = mix(theme.surface, accent, 24);
        let foreground = theme.foreground;
        let surface = theme.surface;
        let show_title = f32::from(window.viewport_size().width) >= ORIGIN_TITLE_MIN_WIDTH;
        let tooltip_text = match &origin.title {
            Some(title) => fl!(
                "titlebar-origin-tooltip",
                identifier = origin.identifier.as_str(),
                title = title.as_str()
            ),
            None => fl!(
                "titlebar-origin-tooltip-id",
                identifier = origin.identifier.as_str()
            ),
        };
        let aria = tooltip_text.clone();
        let identifier = origin.identifier.clone();
        let title = show_title.then(|| origin.title.clone()).flatten();
        let icon = origin.kind.icon();
        let target = origin;
        Some(
            div()
                .debug_selector(|| "titlebar-origin-slot".into())
                .row()
                .items_center()
                .flex_none()
                .h_full()
                .pe(px(4.))
                .text_font(font)
                .text_size(px(font.size))
                .child(
                    div()
                        .id("titlebar-origin")
                        .debug_selector(|| "titlebar-origin".into())
                        .role(Role::Button)
                        .aria_label(aria)
                        .map(|control| {
                            self.chrome_stop(crate::window::chrome_focus::Region::TitleBar, control)
                        })
                        .row()
                        .items_center()
                        .flex_none()
                        .gap(px(4.))
                        .h(px(24.))
                        .px(px(6.))
                        .rounded(px(corners::CONTROL))
                        .bg(rgb(fill))
                        .cursor_pointer()
                        .hover(move |pill| pill.bg(rgb(hover_fill)))
                        .tooltip(move |_, cx| {
                            cx.new(|_| crate::usage::Hint {
                                text: tooltip_text.clone().into(),
                                foreground,
                                surface,
                            })
                            .into()
                        })
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            this.open_space_origin(&target, window, cx);
                        }))
                        .child(
                            svg()
                                .path(icon)
                                .size(px(13.))
                                .flex_none()
                                .debug_selector(|| "titlebar-origin-icon".into())
                                .text_color(rgb(accent)),
                        )
                        .child(
                            div()
                                .flex_none()
                                .debug_selector(|| "titlebar-origin-id".into())
                                .text_color(rgb(accent))
                                .child(identifier),
                        )
                        .when_some(title, |pill, title| {
                            pill.child(
                                div()
                                    .debug_selector(|| "titlebar-origin-title".into())
                                    .max_w(px(ORIGIN_TITLE_MAX_WIDTH))
                                    .min_w_0()
                                    .truncate()
                                    .text_color(rgb(theme.muted))
                                    .child(title),
                            )
                        }),
                ),
        )
    }
}
