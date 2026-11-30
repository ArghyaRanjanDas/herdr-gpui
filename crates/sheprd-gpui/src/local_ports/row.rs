//! One dense table row of the Ports section: status dot, monospace port and
//! LAN badge, process name and state, clickable Herdr workspace or cleaned
//! directory, CPU and memory with micro bars, uptime, and hover-reveal icon
//! actions.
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

pub(super) const PORT_W: f32 = 108.;
pub(super) const PORT_COMPACT_W: f32 = 82.;
pub(super) const CPU_W: f32 = 64.;
pub(super) const MEM_W: f32 = 74.;
pub(super) const CPU_COMPACT_W: f32 = 48.;
pub(super) const MEM_COMPACT_W: f32 = 60.;
pub(super) const UPTIME_W: f32 = 62.;
pub(super) const ACTIONS_W: f32 = 108.;
pub(super) const ACTIONS_COMPACT_W: f32 = 76.;

const MICRO_BAR_W: f32 = 44.;
const CPU_WARN: f32 = 5.;
const MEM_WARN: u64 = 300 << 20;
const MEM_HOT: u64 = 1 << 30;
const MEM_SCALE: f32 = (1500_u64 << 20) as f32;

impl SheprdWindow {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn local_port_row(
        &self,
        index: usize,
        listener: &Listener,
        category: Category,
        owner: Option<Owned>,
        selected: bool,
        compact: bool,
        now: SystemTime,
        home: Option<&Path>,
        look: &Look,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = &look.theme;
        let muted_row = category != Category::Dev;
        let key = listener.key();
        let group_id = SharedString::from(format!("local-port-group-{index}"));
        let selector = format!("local-port-{index}");
        let name_selector = format!("local-port-{index}-name");
        let usage_selector = format!("local-port-{index}-usage");
        let border = mix(theme.background, theme.active, 45);
        let hover_bg = if selected {
            theme.primary_wash()
        } else {
            theme.surface
        };

        let dot_color = look.hue(if listener.paused { YELLOW } else { GREEN });
        let port_col = div()
            .flex_none()
            .w(px(if compact {
                look.column(PORT_COMPACT_W)
            } else {
                look.column(PORT_W)
            }))
            .row()
            .items_center()
            .gap(px(6.))
            .min_w_0()
            .child(look.dot(dot_color, 7.))
            .child(
                div()
                    .text_font(&look.mono)
                    .text_size(look.small())
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(if muted_row {
                        theme.subtext()
                    } else {
                        theme.foreground
                    }))
                    .child(format!(":{}", listener.number)),
            )
            .when(listener.exposed() && !compact, |col| {
                col.child(look.badge(fl!("local-ports-lan"), YELLOW))
            });

        let process_col = div()
            .flex_1()
            .min_w_0()
            .row()
            .items_center()
            .gap(px(6.))
            .child(
                div()
                    .debug_selector(move || name_selector.clone())
                    .min_w_0()
                    .truncate()
                    .font_weight(if muted_row {
                        FontWeight::NORMAL
                    } else {
                        FontWeight::SEMIBOLD
                    })
                    .text_color(rgb(if muted_row {
                        theme.subtext()
                    } else {
                        theme.foreground
                    }))
                    .child(listener.name.clone()),
            )
            .when(listener.paused, |col| {
                col.child(look.badge(fl!("local-ports-paused"), YELLOW))
            })
            .when(listener.exposed() && compact, |col| {
                col.child(look.badge(fl!("local-ports-lan"), YELLOW))
            });

        let context_col = (!compact).then(|| {
            self.local_port_context_cell(index, listener, category, owner, home, look, cx)
        });

        let usage_col = div()
            .debug_selector(move || usage_selector.clone())
            .flex_none()
            .row()
            .items_center()
            .gap(px(if compact { 6. } else { 10. }))
            .child(cpu_cell(listener.cpu, compact, look))
            .child(memory_cell(listener.memory, compact, look));

        let uptime_col = (!compact).then(|| {
            let text = listener
                .uptime(now)
                .map(short_uptime_text)
                .unwrap_or_else(|| "–".into());
            div()
                .flex_none()
                .w(px(look.column(UPTIME_W)))
                .row()
                .justify_end()
                .text_font(&look.mono)
                .text_size(look.tiny())
                .text_color(rgb(theme.muted))
                .child(text)
        });

        let actions_col =
            self.local_port_row_actions(index, listener, &group_id, selected, compact, look, cx);

        div()
            .id(("local-port", index))
            .group(group_id)
            .debug_selector(move || selector.clone())
            .h(px(look.row(40.)))
            .px(px(if compact { 12. } else { 20. }))
            .row()
            .items_center()
            .gap(px(if compact { 6. } else { 10. }))
            .border_b_1()
            .border_color(rgb(border))
            .cursor_pointer()
            .when(selected, |row| row.bg(rgb(theme.primary_wash())))
            .hover(move |style| style.bg(rgb(hover_bg)))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.toggle_local_port_inspector(key, cx);
            }))
            .child(port_col)
            .child(process_col)
            .children(context_col)
            .child(usage_col)
            .children(uptime_col)
            .child(actions_col)
    }

    #[allow(clippy::too_many_arguments)]
    fn local_port_context_cell(
        &self,
        index: usize,
        listener: &Listener,
        category: Category,
        owner: Option<Owned>,
        home: Option<&Path>,
        look: &Look,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = &look.theme;
        let dir = listener
            .directory
            .as_deref()
            .and_then(|path| clean_directory(path, home));
        let content = if let Some(owned) = owner {
            let label = owned.label.clone();
            let color = look.hue(MAGENTA);
            let bg = look.wash(MAGENTA);
            let hover = mix(theme.background, color, 26);
            div()
                .id(SharedString::from(format!("local-port-{index}-workspace")))
                .debug_selector(move || format!("local-port-{index}-workspace"))
                .min_w_0()
                .max_w_full()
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
                .child(div().min_w_0().truncate().child(label))
                .on_click(cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.jump_to_port_workspace(&owned, window, cx);
                }))
                .into_any_element()
        } else if let Some(dir) = dir {
            div()
                .min_w_0()
                .truncate()
                .text_font(&look.mono)
                .text_size(look.tiny())
                .text_color(rgb(theme.muted))
                .child(dir)
                .into_any_element()
        } else {
            let hint = match category {
                Category::Dev => fl!("local-ports-kind-dev"),
                Category::App => fl!("local-ports-kind-app"),
                Category::System => fl!("local-ports-kind-system"),
            };
            div()
                .min_w_0()
                .truncate()
                .text_size(look.tiny())
                .text_color(rgb(mix(theme.background, theme.muted, 70)))
                .child(hint)
                .into_any_element()
        };
        div().flex_1().min_w_0().row().items_center().child(content)
    }

    #[allow(clippy::too_many_arguments)]
    fn local_port_row_actions(
        &self,
        index: usize,
        listener: &Listener,
        group: &SharedString,
        selected: bool,
        compact: bool,
        look: &Look,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = &look.theme;
        let (tip_fg, tip_bg) = (theme.foreground, theme.surface);
        let icon_btn =
            |id: &str, icon_path: &'static str, label: String, color: u32, danger: bool| {
                let selector = format!("local-port-{index}-{id}");
                let hover_bg = if danger { look.wash(RED) } else { theme.active };
                let label = SharedString::from(label);
                let tooltip_text = label.clone();
                div()
                    .id(SharedString::from(selector.clone()))
                    .debug_selector(move || selector.clone())
                    .role(Role::Button)
                    .aria_label(label)
                    .flex_none()
                    .size(px(24.))
                    .rounded(px(corners::SMALL))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .hover(move |style| style.bg(rgb(hover_bg)))
                    .tooltip(move |_, cx| {
                        cx.new(|_| crate::usage::Hint {
                            text: tooltip_text.clone(),
                            foreground: tip_fg,
                            surface: tip_bg,
                        })
                        .into()
                    })
                    .child(look.icon(icon_path, 12., color))
            };

        let mut actions = div()
            .flex_none()
            .w(px(if compact {
                ACTIONS_COMPACT_W
            } else {
                ACTIONS_W
            }))
            .row()
            .justify_end()
            .items_center()
            .gap(px(2.))
            .when(!selected && !compact, |bar| {
                bar.opacity(0.)
                    .group_hover(group.clone(), |bar| bar.opacity(1.))
            });

        if listener.url().is_some() {
            let opened = listener.clone();
            actions = actions.child(
                icon_btn(
                    "open",
                    "icons/external.svg",
                    fl!("local-ports-open"),
                    theme.subtext(),
                    false,
                )
                .on_click(cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.open_listener_page(&opened, window, cx);
                })),
            );
        }

        if !compact {
            let copy_target = listener
                .url()
                .map(|url| url.as_str().to_owned())
                .unwrap_or_else(|| listener.address());
            actions = actions.child(
                icon_btn(
                    "copy",
                    "icons/copy.svg",
                    fl!("local-ports-copy-url"),
                    theme.subtext(),
                    false,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.copy_local_port_text(copy_target.clone(), cx);
                })),
            );
        }

        if self.local_ports.acting() {
            return actions;
        }

        let chosen = listener.clone();
        actions = actions.child(if listener.paused {
            icon_btn(
                "resume",
                "icons/play.svg",
                fl!("local-ports-resume"),
                look.hue(GREEN),
                false,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.resume_local_port(&chosen, cx);
            }))
        } else {
            icon_btn(
                "pause",
                "icons/pause.svg",
                fl!("local-ports-pause"),
                theme.subtext(),
                false,
            )
            .on_click(cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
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
        actions.child(
            icon_btn(
                "stop",
                "icons/stop.svg",
                fl!("local-ports-stop"),
                danger,
                true,
            )
            .on_click(cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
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

fn cpu_cell(cpu: Option<f32>, compact: bool, look: &Look) -> Div {
    let theme = &look.theme;
    let value = cpu.unwrap_or(0.);
    let hot = value >= CPU_WARN;
    let zero = cpu.is_none() || value < 0.05;
    let text_color = if hot {
        look.hue(YELLOW)
    } else if zero {
        mix(theme.background, theme.muted, 72)
    } else {
        theme.subtext()
    };
    let bar_color = if hot {
        look.hue(YELLOW)
    } else {
        theme.primary()
    };
    let share = (value * 0.12).clamp(0., 1.);
    resource_cell(
        cpu_text(cpu),
        text_color,
        bar_color,
        share,
        hot,
        if compact {
            look.column(CPU_COMPACT_W)
        } else {
            look.column(CPU_W)
        },
        compact,
        look,
    )
}

fn memory_cell(bytes: u64, compact: bool, look: &Look) -> Div {
    let theme = &look.theme;
    let hot = bytes >= MEM_HOT;
    let warm = !hot && bytes >= MEM_WARN;
    let text_color = if hot {
        look.hue(RED)
    } else if warm {
        look.hue(YELLOW)
    } else if bytes == 0 {
        mix(theme.background, theme.muted, 72)
    } else {
        theme.subtext()
    };
    let bar_color = if hot {
        look.hue(RED)
    } else if warm {
        look.hue(YELLOW)
    } else {
        theme.primary()
    };
    let share = (bytes as f32 / MEM_SCALE).clamp(0., 1.);
    resource_cell(
        memory_text(bytes),
        text_color,
        bar_color,
        share,
        hot || warm,
        if compact {
            look.column(MEM_COMPACT_W)
        } else {
            look.column(MEM_W)
        },
        compact,
        look,
    )
}

#[allow(clippy::too_many_arguments)]
fn resource_cell(
    label: impl Into<SharedString>,
    text_color: u32,
    bar_color: u32,
    share: f32,
    bold: bool,
    width: f32,
    compact: bool,
    look: &Look,
) -> Div {
    let track = mix(look.theme.background, look.theme.active, 70);
    div()
        .flex_none()
        .w(px(width))
        .flex()
        .flex_col()
        .items_end()
        .gap(px(3.))
        .child(
            div()
                .text_font(&look.mono)
                .text_size(look.tiny())
                .when(bold, |el| el.font_weight(FontWeight::SEMIBOLD))
                .text_color(rgb(text_color))
                .whitespace_nowrap()
                .child(label.into()),
        )
        .when(!compact, |cell| {
            cell.child(
                div()
                    .w(px(MICRO_BAR_W))
                    .h(px(3.))
                    .rounded_full()
                    .bg(rgb(track))
                    .overflow_hidden()
                    .child(
                        div()
                            .h_full()
                            .w(px(MICRO_BAR_W * share))
                            .rounded_full()
                            .bg(rgb(bar_color)),
                    ),
            )
        })
}
