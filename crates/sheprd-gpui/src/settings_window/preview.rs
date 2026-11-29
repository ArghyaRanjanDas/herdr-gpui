//! Compact live mini-preview of Sheprd's sidebar, terminal, and status bar.
//! Driven directly from `self.config` and `self.theme` so appearance, spacing,
//! indicator, and status-bar edits reflect immediately without moving Settings.
// i18n: migrated
use super::SettingsWindow;
use crate::direction::Logical;
use crate::{
    config::{Axis, Side, corners, mix},
    i18n::fl,
    sidebar::SidebarMetrics,
};
use gpui::{prelude::*, *};

impl SettingsWindow {
    pub(in crate::settings_window) fn render_mini_preview(&self) -> Div {
        let theme = &self.theme;
        let preset = SidebarMetrics::for_mode(self.config.layout.mode);
        let indent = self
            .config
            .sidebar_style
            .overrides
            .indent
            .unwrap_or(preset.child_indent);
        let row_pad = self
            .config
            .sidebar_style
            .overrides
            .row_padding
            .unwrap_or(preset.row_padding);
        let row_gap = self
            .config
            .sidebar_style
            .overrides
            .gap
            .unwrap_or(preset.gap);
        let edge_color = self
            .config
            .edge_light
            .color
            .unwrap_or_else(|| theme.primary());
        let edge_width = f32::from(self.config.edge_light.width).clamp(1., 5.);
        let pad_left =
            (self.config.terminal_padding.axis(Axis::X).side(Side::Start) * 0.6).clamp(4., 18.);
        let pad_right =
            (self.config.terminal_padding.axis(Axis::X).side(Side::End) * 0.6).clamp(4., 18.);
        let pad_top =
            (self.config.terminal_padding.axis(Axis::Y).side(Side::Start) * 0.6).clamp(4., 16.);
        let pad_bottom =
            (self.config.terminal_padding.axis(Axis::Y).side(Side::End) * 0.6).clamp(4., 16.);
        let sidebar_bg = mix(theme.surface, theme.background, 25);
        let bar_bg = mix(theme.surface, theme.background, 40);
        let mini_indent = (indent * 0.5).clamp(6., 22.);
        let mini_row_py = (row_pad * 0.35).clamp(1.5, 4.);
        let mini_gap = (row_gap * 0.3).clamp(1.5, 4.);

        let sidebar = div()
            .w(px(168.))
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(mini_gap))
            .p(px(5.))
            .bg(rgb(sidebar_bg))
            .border_e(px(1.))
            .border_color(rgb(theme.active))
            .child(
                div()
                    .row()
                    .items_center()
                    .gap(px(4.))
                    .px(px(4.))
                    .text_size(px(9.5))
                    .line_height(px(13.))
                    .text_color(rgb(theme.subtext()))
                    .when(self.config.show_device_icons, |row| {
                        row.child(
                            svg()
                                .path("icons/computer.svg")
                                .size(px(10.))
                                .flex_none()
                                .text_color(rgb(theme.subtext())),
                        )
                    })
                    .child(fl!("settings-preview-host")),
            )
            .child(
                div()
                    .row()
                    .items_center()
                    .gap(px(5.))
                    .px(px(6.))
                    .py(px(mini_row_py))
                    .rounded(px(corners::SMALL))
                    .bg(rgb(theme.primary_wash()))
                    .when(self.config.edge_rail, |row| {
                        row.border_s(px(edge_width)).border_color(rgb(edge_color))
                    })
                    .when(self.config.show_repository_icons, |row| {
                        row.child(
                            svg()
                                .path("icons/github.svg")
                                .size(px(10.))
                                .flex_none()
                                .text_color(rgb(theme.primary())),
                        )
                    })
                    .child(
                        div()
                            .text_size(px(10.5))
                            .line_height(px(14.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgb(theme.foreground))
                            .child(fl!("settings-preview-workspace")),
                    ),
            )
            .child(
                div()
                    .row()
                    .items_center()
                    .gap(px(4.))
                    .ps(px(mini_indent))
                    .pe(px(4.))
                    .py(px(mini_row_py * 0.75))
                    .text_size(px(10.))
                    .line_height(px(13.))
                    .text_color(rgb(theme.subtext()))
                    .child(
                        svg()
                            .path("icons/git-branch.svg")
                            .size(px(9.))
                            .flex_none()
                            .text_color(rgb(theme.muted)),
                    )
                    .child(fl!("settings-preview-worktree")),
            )
            .when(self.config.show_agents, |sb| {
                sb.child(
                    div()
                        .row()
                        .items_center()
                        .gap(px(5.))
                        .ps(px(mini_indent + 6.))
                        .pe(px(4.))
                        .text_size(px(9.5))
                        .line_height(px(13.))
                        .text_color(rgb(theme.primary()))
                        .child(
                            div()
                                .size(px(6.))
                                .rounded_full()
                                .bg(rgb(theme.ink(theme.palette[2]))),
                        )
                        .child(fl!("settings-preview-agent")),
                )
            });

        let terminal = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .justify_between()
            .bg(rgb(theme.background))
            .ps(px(pad_left))
            .pe(px(pad_right))
            .pt(px(pad_top))
            .pb(px(pad_bottom))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(5.))
                    .child(
                        div()
                            .row()
                            .items_center()
                            .gap(px(6.))
                            .child(
                                div()
                                    .w(px(42.))
                                    .h(px(6.))
                                    .rounded(px(3.))
                                    .bg(rgb(theme.ink(theme.palette[4]))),
                            )
                            .child(
                                div()
                                    .w(px(76.))
                                    .h(px(6.))
                                    .rounded(px(3.))
                                    .bg(rgb(theme.active)),
                            ),
                    )
                    .child(
                        div()
                            .row()
                            .items_center()
                            .gap(px(6.))
                            .child(
                                div()
                                    .w(px(18.))
                                    .h(px(6.))
                                    .rounded(px(3.))
                                    .bg(rgb(theme.ink(theme.palette[2]))),
                            )
                            .child(
                                div()
                                    .w(px(96.))
                                    .h(px(6.))
                                    .rounded(px(3.))
                                    .bg(rgb(theme.surface)),
                            ),
                    ),
            )
            .child(
                div()
                    .text_size(px(9.5))
                    .text_color(rgb(theme.muted))
                    .child(fl!("settings-preview-terminal")),
            );

        let status_bar = div()
            .h(px(20.))
            .flex_none()
            .row()
            .items_center()
            .justify_between()
            .px(px(8.))
            .bg(rgb(bar_bg))
            .border_t_1()
            .border_color(rgb(theme.active))
            .text_size(px(9.5))
            .text_color(rgb(theme.subtext()))
            .child(if self.config.show_system_load {
                fl!("settings-preview-status-load")
            } else {
                fl!("settings-preview-status-ready")
            })
            .child(
                div()
                    .row()
                    .items_center()
                    .gap(px(6.))
                    .when(self.config.status_bar.keep_awake, |icons| {
                        icons.child(
                            svg()
                                .path("icons/coffee.svg")
                                .size(px(10.))
                                .text_color(rgb(theme.subtext())),
                        )
                    })
                    .when(self.config.status_bar.theme.shown(), |icons| {
                        icons.child(
                            svg()
                                .path("icons/theme.svg")
                                .size(px(10.))
                                .text_color(rgb(theme.subtext())),
                        )
                    }),
            );

        div()
            .debug_selector(|| "settings-mini-preview".into())
            .flex()
            .flex_col()
            .gap(px(6.))
            .p(px(10.))
            .mb(px(6.))
            .rounded(px(11.))
            .border_1()
            .border_color(rgb(theme.active))
            .bg(rgb(theme.surface))
            .child(
                div()
                    .row()
                    .items_center()
                    .justify_between()
                    .text_size(px(10.5))
                    .text_color(rgb(theme.subtext()))
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(fl!("settings-preview-title").to_uppercase()),
                    )
                    .child(self.config.layout.mode.label()),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .rounded(px(8.))
                    .border_1()
                    .border_color(rgb(theme.active))
                    .overflow_hidden()
                    .child(div().min_h(px(80.)).row().child(sidebar).child(terminal))
                    .child(status_bar),
            )
    }
}
