//! Slide-over inspector pane for a selected port: status and exposure badges,
//! primary actions, CPU/Memory/Uptime cards, process metadata, and full
//! command line with one-click copy.
// i18n: migrated

use super::{
    Category, GREEN, Listener, MAGENTA, Pending, RED, YELLOW, clean_directory,
    section::{Owned, short_uptime_text},
};
use crate::{
    SheprdWindow,
    config::{corners, mix},
    direction::Logical,
    fonts::StyledFont,
    i18n::fl,
    orchestrator::Look,
    pane_menu::{cpu_text, memory_text},
};
use gpui::{prelude::*, *};
use sheprd_control_protocol::protocol::hosts::PortAction;
use std::{path::Path, time::SystemTime};

impl SheprdWindow {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn render_local_port_inspector(
        &self,
        listener: &Listener,
        owner: Option<&Owned>,
        category: Category,
        now: SystemTime,
        home: Option<&Path>,
        look: &Look,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = &look.theme;
        let dot_color = look.hue(if listener.paused { YELLOW } else { GREEN });
        let address = listener.address();
        let copy_url = listener
            .url()
            .map(|url| url.as_str().to_owned())
            .unwrap_or_else(|| address.clone());
        let command = if listener.command.is_empty() {
            listener.process.clone()
        } else {
            listener.command.clone()
        };
        let directory = listener
            .directory
            .as_deref()
            .and_then(|path| clean_directory(path, home));

        let head = div()
            .flex_none()
            .p_4()
            .bg(rgb(theme.background))
            .border_b_1()
            .border_color(rgb(theme.active))
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .row()
                    .items_center()
                    .gap_2()
                    .min_w_0()
                    .child(look.dot(dot_color, 8.))
                    .child(
                        div()
                            .flex_none()
                            .text_font(&look.mono)
                            .text_size(px(look.ui.size + 1.))
                            .font_weight(FontWeight::BOLD)
                            .child(format!(":{}", listener.number)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(look.ui.size + 1.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(theme.subtext()))
                            .child(listener.name.clone()),
                    )
                    .child({
                        let close_label = SharedString::from(fl!("local-ports-inspector-close"));
                        let (tip_fg, tip_bg) = (theme.foreground, theme.surface);
                        look.icon_button(
                            "local-ports-inspector-close",
                            "icons/close.svg",
                            close_label.clone(),
                        )
                        .debug_selector(|| "local-ports-inspector-close".into())
                        .tooltip(move |_, cx| {
                            cx.new(|_| crate::usage::Hint {
                                text: close_label.clone(),
                                foreground: tip_fg,
                                surface: tip_bg,
                            })
                            .into()
                        })
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.close_local_port_inspector(cx);
                        }))
                    }),
            )
            .child(self.inspector_badges(listener, &address, owner, look, cx))
            .child(self.inspector_actions(listener, copy_url, look, cx));

        let uptime = listener
            .uptime(now)
            .map(short_uptime_text)
            .unwrap_or_else(|| "–".into());
        let metrics = div()
            .row()
            .gap_2()
            .child(metric_card(
                fl!("local-ports-sort-cpu"),
                cpu_text(listener.cpu),
                look,
            ))
            .child(metric_card(
                fl!("local-ports-sort-memory"),
                memory_text(listener.memory),
                look,
            ))
            .child(metric_card(fl!("local-ports-column-uptime"), uptime, look));

        let category_label = match category {
            Category::Dev => fl!("local-ports-scope-dev"),
            Category::App => fl!("local-ports-scope-apps"),
            Category::System => fl!("local-ports-scope-system"),
        };

        let mut kv = div()
            .rounded(px(corners::PANEL))
            .border_1()
            .border_color(rgb(theme.active))
            .bg(rgb(theme.background))
            .overflow_hidden()
            .flex()
            .flex_col()
            .child(kv_row(
                fl!("local-ports-field-bind"),
                address,
                true,
                true,
                look,
            ))
            .child(kv_row(
                fl!("local-ports-field-pid"),
                listener.identity.pid.to_string(),
                true,
                true,
                look,
            ))
            .child(kv_row(
                fl!("local-ports-field-process"),
                listener.process.clone(),
                true,
                true,
                look,
            ))
            .child(kv_row(
                fl!("local-ports-field-category"),
                category_label,
                false,
                directory.is_some(),
                look,
            ));
        if let Some(directory) = directory {
            kv = kv.child(kv_row(
                fl!("local-ports-field-directory"),
                directory,
                true,
                false,
                look,
            ));
        }

        let details_section = div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(section_label(fl!("local-ports-details"), look))
            .child(kv);

        let copy_cmd = command.clone();
        let command_section = div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(
                div()
                    .row()
                    .items_center()
                    .justify_between()
                    .child(section_label(fl!("local-ports-command"), look))
                    .child(
                        div()
                            .id("local-ports-inspector-copy-cmd")
                            .debug_selector(|| "local-ports-inspector-copy-cmd".into())
                            .px(px(7.))
                            .h(px(22.))
                            .rounded(px(corners::SMALL))
                            .row()
                            .items_center()
                            .gap(px(4.))
                            .cursor_pointer()
                            .hover(|style| style.bg(rgb(theme.active)))
                            .text_size(look.tiny())
                            .text_color(rgb(theme.subtext()))
                            .child(look.icon("icons/copy.svg", 11., theme.subtext()))
                            .child(fl!("local-ports-copy"))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.copy_local_port_text(copy_cmd.clone(), cx);
                            })),
                    ),
            )
            .child(
                div()
                    .p_3()
                    .rounded(px(corners::PANEL))
                    .border_1()
                    .border_color(rgb(theme.active))
                    .bg(rgb(theme.background))
                    .text_font(&look.mono)
                    .text_size(look.tiny())
                    .text_color(rgb(theme.subtext()))
                    .child(command),
            );

        let body = div()
            .id("local-ports-inspector-body")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.local_ports.inspector_scroll)
            .p_4()
            .flex()
            .flex_col()
            .gap_4()
            .child(metrics)
            .child(details_section)
            .child(command_section);

        div()
            .id("local-ports-inspector")
            .debug_selector(|| "local-ports-inspector".into())
            .flex_1()
            .min_w_0()
            .min_h_0()
            .h_full()
            .bg(rgb(theme.surface))
            .flex()
            .flex_col()
            .child(head)
            .child(body)
    }

    fn inspector_badges(
        &self,
        listener: &Listener,
        address: &str,
        owner: Option<&Owned>,
        look: &Look,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = &look.theme;
        let exposure = if listener.exposed() {
            let color = look.hue(YELLOW);
            div()
                .px(px(7.))
                .py(px(2.))
                .rounded(px(corners::SMALL))
                .bg(rgb(look.wash(YELLOW)))
                .row()
                .items_center()
                .gap(px(4.))
                .text_size(look.tiny())
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(color))
                .child(look.icon("icons/globe.svg", 11., color))
                .child(fl!("local-ports-exposed-detail", address = address))
        } else {
            div()
                .px(px(7.))
                .py(px(2.))
                .rounded(px(corners::SMALL))
                .bg(rgb(theme.surface))
                .row()
                .items_center()
                .gap(px(4.))
                .text_size(look.tiny())
                .text_color(rgb(theme.muted))
                .child(look.icon("icons/lock.svg", 11., theme.muted))
                .child(fl!("local-ports-local-only"))
        };

        let workspace_pill = owner.cloned().map(|owned| {
            let color = look.hue(MAGENTA);
            let bg = look.wash(MAGENTA);
            let hover = mix(theme.background, color, 26);
            let label = owned.label.clone();
            div()
                .id("local-ports-inspector-workspace")
                .debug_selector(|| "local-ports-inspector-workspace".into())
                .px(px(7.))
                .py(px(2.))
                .rounded(px(corners::SMALL))
                .bg(rgb(bg))
                .hover(move |style| style.bg(rgb(hover)))
                .cursor_pointer()
                .row()
                .items_center()
                .gap(px(5.))
                .text_size(look.tiny())
                .text_color(rgb(color))
                .child(look.icon("icons/terminal.svg", 11., color))
                .child(fl!("local-ports-workspace", workspace = label))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.jump_to_port_workspace(&owned, window, cx);
                }))
        });

        div()
            .row()
            .flex_wrap()
            .items_center()
            .gap(px(6.))
            .child(exposure)
            .children(workspace_pill)
            .when(listener.paused, |row| {
                row.child(look.badge(fl!("local-ports-paused"), YELLOW))
            })
    }

    fn inspector_actions(
        &self,
        listener: &Listener,
        copy_url: String,
        look: &Look,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = &look.theme;
        let mut row = div().pt_1().row().flex_wrap().items_center().gap(px(6.));

        if listener.url().is_some() {
            let opened = listener.clone();
            let fill = theme.primary();
            let fg = theme.text_on(fill);
            let hover = mix(fill, theme.foreground, 14);
            row = row.child(
                div()
                    .id("local-ports-inspector-open")
                    .debug_selector(|| "local-ports-inspector-open".into())
                    .flex_none()
                    .px(px(10.))
                    .h(px(26.))
                    .rounded(px(corners::CONTROL))
                    .bg(rgb(fill))
                    .hover(move |style| style.bg(rgb(hover)))
                    .cursor_pointer()
                    .row()
                    .items_center()
                    .gap(px(5.))
                    .text_size(look.small())
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(fg))
                    .child(look.icon("icons/external.svg", 12., fg))
                    .child(fl!("local-ports-open"))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.open_listener_page(&opened, window, cx);
                    })),
            );
        }

        row = row.child(
            self.local_ports_button(
                "local-ports-inspector-copy".into(),
                fl!("local-ports-copy-url").into(),
            )
            .child(look.icon("icons/copy.svg", 12., theme.subtext()))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.copy_local_port_text(copy_url.clone(), cx);
            })),
        );

        if self.local_ports.acting() {
            return row;
        }

        let chosen = listener.clone();
        row = row.child(if listener.paused {
            self.local_ports_button(
                "local-ports-inspector-resume".into(),
                fl!("local-ports-resume").into(),
            )
            .child(look.icon("icons/play.svg", 12., look.hue(GREEN)))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.resume_local_port(&chosen, cx);
            }))
        } else {
            self.local_ports_button(
                "local-ports-inspector-pause".into(),
                fl!("local-ports-pause").into(),
            )
            .child(look.icon("icons/pause.svg", 12., theme.subtext()))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.ask_to_signal_ports(
                    Pending {
                        action: PortAction::Pause,
                        listeners: vec![chosen.clone()],
                    },
                    window,
                    cx,
                );
            }))
        });

        let chosen = listener.clone();
        let danger = look.hue(RED);
        let danger_hover = look.wash(RED);
        row.child(
            self.local_ports_button_in(
                "local-ports-inspector-stop".into(),
                fl!("local-ports-stop").into(),
                danger_hover,
            )
            .text_color(rgb(danger))
            .child(look.icon("icons/stop.svg", 12., danger))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.ask_to_signal_ports(
                    Pending {
                        action: PortAction::Stop,
                        listeners: vec![chosen.clone()],
                    },
                    window,
                    cx,
                );
            })),
        )
    }
}

fn section_label(text: String, look: &Look) -> Div {
    div()
        .text_size(look.tiny())
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(look.theme.muted))
        .child(text)
}

fn metric_card(label: String, value: impl Into<SharedString>, look: &Look) -> Div {
    let theme = &look.theme;
    div()
        .flex_1()
        .min_w_0()
        .px(px(10.))
        .py(px(8.))
        .rounded(px(corners::PANEL))
        .border_1()
        .border_color(rgb(theme.active))
        .bg(rgb(theme.background))
        .flex()
        .flex_col()
        .gap(px(2.))
        .child(
            div()
                .text_size(look.tiny())
                .text_color(rgb(theme.muted))
                .child(label),
        )
        .child(
            div()
                .text_font(&look.mono)
                .text_size(look.size())
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(theme.foreground))
                .whitespace_nowrap()
                .child(value.into()),
        )
}

fn kv_row(label: String, value: String, mono: bool, divider: bool, look: &Look) -> Div {
    let theme = &look.theme;
    let border = mix(theme.background, theme.active, 45);
    div()
        .px(px(10.))
        .py(px(7.))
        .when(divider, |row| row.border_b_1().border_color(rgb(border)))
        .row()
        .items_center()
        .justify_between()
        .gap_3()
        .min_w_0()
        .text_size(look.small())
        .child(div().flex_none().text_color(rgb(theme.muted)).child(label))
        .child(
            div()
                .min_w_0()
                .truncate()
                .when(mono, |el| el.text_font(&look.mono).text_size(look.tiny()))
                .text_color(rgb(theme.foreground))
                .child(value),
        )
}
