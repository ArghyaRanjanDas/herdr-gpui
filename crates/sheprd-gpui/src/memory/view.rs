//! Drawing the Memory activity section (M2 three-column browser):
//! Column 1: Views (`All pinned`, `Branch handoffs`) and Repositories/branches.
//! Column 2: Search, `+ New`, kind pills, merged-handoff prune banner, and entry list.
//! Column 3: Always-open editor and Agent index preview (`editor.rs`), plus a
//! floating 5-second Undo toast whenever a delete is staged.
// i18n: migrated

use super::{
    Page,
    io::now_unix,
    model::{EntryRef, ListedEntry, PendingDelete, RepoMemory, filter_entries},
};
use crate::{SheprdWindow, config::corners, fonts::StyledFont, i18n::fl};
use gpui::{prelude::*, *};
use sheprd_memory::{KINDS, Kind, MAX_ENTRIES, MAX_PINNED};
use std::{collections::HashSet, path::PathBuf};

/// Minimum section body width for the three-column layout (rail + list + editor).
const WIDE_BODY: f32 = 820.;
/// Minimum section body width for the two-column layout (list + editor, rail folded
/// into a top scope bar); covers 640px main windows cleanly.
const MEDIUM_BODY: f32 = 540.;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Layout {
    Wide,
    Medium,
    Compact,
}

impl SheprdWindow {
    pub(crate) fn render_memory_section(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = &self.theme;
        let font = &self.config.ui;
        let Some(page) = &self.memory.page else {
            return div()
                .id("memory-section")
                .debug_selector(|| "memory-section".into())
                .size_full()
                .bg(rgb(theme.background))
                .text_color(rgb(theme.muted))
                .p_5()
                .child(fl!("memory-reading"))
                .into_any_element();
        };
        let viewport = window.viewport_size();
        let body_width = f32::from(viewport.width) - crate::sidebar::BAR_WIDTH;
        let compact_nav_max_h = px((f32::from(viewport.height) * 0.30).clamp(56., 128.));
        let layout = if body_width >= WIDE_BODY {
            Layout::Wide
        } else if body_width >= MEDIUM_BODY {
            Layout::Medium
        } else {
            Layout::Compact
        };
        let hidden = self.memory.hidden_set();
        let body = if self.memory.repos.is_empty() && !self.memory.loading {
            div()
                .debug_selector(|| "memory-empty-repos".into())
                .flex_1()
                .p_5()
                .text_color(rgb(theme.muted))
                .child(fl!("memory-empty-repos"))
                .into_any_element()
        } else {
            match layout {
                Layout::Wide => div()
                    .flex_1()
                    .min_h_0()
                    .min_w_0()
                    .flex()
                    .child(self.render_memory_rail(page, &hidden, cx))
                    .child(self.render_memory_list(page, &hidden, layout, cx))
                    .child(self.render_memory_editor(page, layout, cx))
                    .into_any_element(),
                Layout::Medium => div()
                    .flex_1()
                    .min_h_0()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(self.render_memory_compact_nav(page, &hidden, compact_nav_max_h, cx))
                    .child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .min_w_0()
                            .flex()
                            .child(self.render_memory_list(page, &hidden, layout, cx))
                            .child(self.render_memory_editor(page, layout, cx)),
                    )
                    .into_any_element(),
                Layout::Compact => {
                    let show_editor = page.compact_editor || page.creating;
                    div()
                        .flex_1()
                        .min_h_0()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .when(!show_editor, |col| {
                            col.child(self.render_memory_compact_nav(
                                page,
                                &hidden,
                                compact_nav_max_h,
                                cx,
                            ))
                            .child(self.render_memory_list(page, &hidden, layout, cx))
                        })
                        .when(show_editor, |col| {
                            col.child(self.render_memory_editor(page, layout, cx))
                        })
                        .into_any_element()
                }
            }
        };

        div()
            .id("memory-section")
            .debug_selector(|| "memory-section".into())
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .size_full()
            .min_w_0()
            .min_h_0()
            .bg(rgb(theme.background))
            .text_color(rgb(theme.foreground))
            .text_font(font)
            .text_size(px(font.size))
            .child(body)
            .when_some(self.memory.pending_delete.as_ref(), |section, pending| {
                section.child(self.render_memory_undo_toast(pending, cx))
            })
            .into_any_element()
    }

    fn render_memory_list(
        &self,
        page: &Page,
        hidden: &HashSet<(PathBuf, i64)>,
        layout: Layout,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = &self.theme;
        let small = px(self.config.ui.size - 1.);
        let hover = theme.active;
        let active_repo = page.nav.repo().and_then(|dir| self.memory.repo(dir));
        let listed = filter_entries(
            &self.memory.repos,
            &page.nav,
            page.kind_filter,
            &page.query,
            hidden,
        );

        let top_bar = div()
            .flex()
            .items_center()
            .gap_2()
            .child(div().flex_1().min_w_0().child(page.search.clone()))
            .child(
                div()
                    .id("memory-new-button")
                    .debug_selector(|| "memory-new-button".into())
                    .flex_none()
                    .px(px(10.))
                    .h(px(26.))
                    .flex()
                    .items_center()
                    .gap_1()
                    .rounded(px(corners::CONTROL))
                    .bg(rgb(theme.primary()))
                    .text_color(rgb(theme.text_on(theme.primary())))
                    .text_size(small)
                    .font_weight(FontWeight::SEMIBOLD)
                    .cursor_pointer()
                    .child(
                        svg()
                            .path("icons/plus.svg")
                            .size(px(12.))
                            .text_color(rgb(theme.text_on(theme.primary()))),
                    )
                    .child(fl!("memory-new-button"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.start_new_memory(cx);
                    })),
            )
            .child(
                div()
                    .id("memory-refresh-button")
                    .debug_selector(|| "memory-refresh-button".into())
                    .aria_label(fl!("memory-refresh"))
                    .flex_none()
                    .size(px(26.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(corners::CONTROL))
                    .border_1()
                    .border_color(rgb(theme.active))
                    .cursor_pointer()
                    .hover(move |style| style.bg(rgb(hover)))
                    .child(
                        svg()
                            .path("icons/refresh.svg")
                            .size(px(12.))
                            .text_color(rgb(theme.subtext())),
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.refresh_memory(cx);
                    })),
            );

        let kind_pills = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_1()
            .child(self.memory_kind_pill(None, page.kind_filter.is_none(), cx))
            .children(KINDS.iter().map(|&kind| {
                self.memory_kind_pill(Some(kind), page.kind_filter == Some(kind), cx)
            }));

        let stats_row = active_repo.map(|repo| {
            div()
                .text_size(px((self.config.ui.size - 1.5).max(10.)))
                .text_color(rgb(theme.muted))
                .child(fl!(
                    "memory-repo-stats",
                    total = repo.total,
                    max = MAX_ENTRIES,
                    pinned = repo.pinned,
                    maxPinned = MAX_PINNED
                ))
        });

        let header = div()
            .flex_none()
            .p_3()
            .border_b_1()
            .border_color(rgb(theme.active))
            .flex()
            .flex_col()
            .gap_2()
            .child(top_bar)
            .child(kind_pills)
            .children(stats_row);

        let stale_banner = self.render_memory_prune_banner(active_repo, hidden, cx);
        let read_error = active_repo
            .and_then(|repo| repo.error.as_deref())
            .map(|error| {
                let warn = theme.ink(theme.palette[3]);
                div()
                    .px_3()
                    .py_2()
                    .border_b_1()
                    .border_color(rgb(theme.active))
                    .text_size(small)
                    .text_color(rgb(warn))
                    .child(fl!("memory-error-read", error = error))
            });

        let now = now_unix();
        let show_repo = page.nav.repo().is_none();
        let list_body = if listed.is_empty() {
            div()
                .debug_selector(|| "memory-empty-entries".into())
                .p_5()
                .text_size(small)
                .text_color(rgb(theme.muted))
                .child(fl!("memory-empty-entries"))
        } else {
            div().flex().flex_col().children(
                listed
                    .iter()
                    .map(|item| self.render_memory_row(page, item, show_repo, now, cx)),
            )
        };

        div()
            .debug_selector(|| "memory-list".into())
            .flex_1()
            .min_w(match layout {
                Layout::Wide => px(240.),
                Layout::Medium => px(200.),
                Layout::Compact => px(0.),
            })
            .h_full()
            .min_h_0()
            .when(layout != Layout::Compact, |el| {
                el.border_r_1().border_color(rgb(theme.active))
            })
            .flex()
            .flex_col()
            .child(header)
            .children(read_error)
            .children(stale_banner)
            .child(
                div()
                    .id("memory-list-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&page.list_scroll)
                    .child(list_body),
            )
    }

    fn render_memory_prune_banner(
        &self,
        active_repo: Option<&RepoMemory>,
        hidden: &HashSet<(PathBuf, i64)>,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let repo = active_repo.or_else(|| {
            self.memory
                .repos
                .iter()
                .find(|repo| !repo.stale_handoffs(hidden).is_empty())
        })?;
        let stale = repo.stale_handoffs(hidden);
        if stale.is_empty() {
            return None;
        }
        let theme = &self.theme;
        let warn = theme.ink(theme.palette[3]);
        let small = px(self.config.ui.size - 1.);
        let repo_dir = repo.common_dir.clone();
        Some(
            div()
                .debug_selector(|| "memory-prune-banner".into())
                .flex_none()
                .px_3()
                .py_2()
                .bg(rgba((warn << 8) | 0x1a))
                .border_b_1()
                .border_color(rgba((warn << 8) | 0x55))
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap_2()
                .child(
                    div()
                        .flex_1()
                        .min_w(px(180.))
                        .text_size(small)
                        .child(fl!("memory-prune-banner", count = stale.len())),
                )
                .child(
                    div()
                        .id("memory-prune-action")
                        .debug_selector(|| "memory-prune-action".into())
                        .flex_none()
                        .px(px(8.))
                        .h(px(22.))
                        .flex()
                        .items_center()
                        .rounded(px(corners::SMALL))
                        .border_1()
                        .border_color(rgba((warn << 8) | 0x80))
                        .text_size(small)
                        .font_weight(FontWeight::SEMIBOLD)
                        .cursor_pointer()
                        .hover(move |style| style.bg(rgba((warn << 8) | 0x26)))
                        .child(fl!("memory-prune-action"))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.prune_merged_memory_handoffs(repo_dir.clone(), cx);
                        })),
                ),
        )
    }

    fn render_memory_row(
        &self,
        page: &Page,
        item: &ListedEntry<'_>,
        show_repo: bool,
        now: i64,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = &self.theme;
        let entry = item.entry;
        let target = EntryRef {
            repo: item.repo.common_dir.clone(),
            id: entry.id,
        };
        let selected = !page.creating && page.selected.as_ref() == Some(&target);
        let hue = kind_color(theme, entry.kind);
        let small = px(self.config.ui.size - 1.);
        let hover = theme.active;
        let pin_target = target.clone();
        let select_target = target.clone();

        let top = div()
            .flex()
            .items_center()
            .flex_wrap()
            .gap(px(6.))
            .when(entry.pinned, |row| {
                row.child(
                    svg()
                        .path("icons/star-full.svg")
                        .size(px(11.))
                        .flex_none()
                        .text_color(rgb(theme.ink(theme.palette[3]))),
                )
            })
            .child(
                div()
                    .px(px(6.))
                    .py(px(1.))
                    .rounded(px(corners::SMALL))
                    .bg(rgba((hue << 8) | 0x24))
                    .text_color(rgb(hue))
                    .text_size(px((self.config.ui.size - 2.).max(10.)))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(kind_label(entry.kind)),
            )
            .when_some(entry.name.as_ref(), |row, name| {
                row.child(
                    div()
                        .text_font(&self.config.terminal)
                        .text_size(px((self.config.ui.size - 1.5).max(10.)))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(name.clone()),
                )
            })
            .when_some(entry.branch.as_ref(), |row, branch| {
                row.child(
                    div()
                        .px(px(5.))
                        .py(px(1.))
                        .rounded(px(corners::SMALL))
                        .bg(rgb(theme.active))
                        .text_color(rgb(theme.subtext()))
                        .text_font(&self.config.terminal)
                        .text_size(px((self.config.ui.size - 2.).max(10.)))
                        .child(branch.clone()),
                )
            })
            .when(show_repo, |row| {
                row.child(
                    div()
                        .px(px(5.))
                        .py(px(1.))
                        .rounded(px(corners::SMALL))
                        .bg(rgb(theme.active))
                        .text_color(rgb(theme.subtext()))
                        .text_size(px((self.config.ui.size - 2.).max(10.)))
                        .child(item.repo.label.clone()),
                )
            })
            .when(entry.details.is_some(), |row| {
                row.child(
                    div()
                        .px(px(4.))
                        .rounded(px(corners::SMALL))
                        .border_1()
                        .border_color(rgb(theme.active))
                        .text_size(px((self.config.ui.size - 2.5).max(9.)))
                        .text_color(rgb(theme.muted))
                        .child(fl!("memory-entry-details-badge")),
                )
            })
            .child(div().flex_1())
            .child(
                div()
                    .id(SharedString::from(format!("memory-row-pin-{}", entry.id)))
                    .px(px(5.))
                    .h(px(20.))
                    .flex()
                    .items_center()
                    .rounded(px(corners::SMALL))
                    .text_size(px((self.config.ui.size - 2.).max(10.)))
                    .text_color(rgb(theme.muted))
                    .hover(move |style| style.bg(rgb(hover)))
                    .child(if entry.pinned {
                        fl!("memory-unpin")
                    } else {
                        fl!("memory-pin")
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.toggle_memory_pin(pin_target.clone(), cx);
                    })),
            );

        let ago = crate::ago::text(crate::ago::since(entry.used, now));
        div()
            .id(SharedString::from(format!("memory-row-{}", entry.id)))
            .debug_selector(move || format!("memory-row-{}", entry.id))
            .px_3()
            .py(px(9.))
            .border_b_1()
            .border_color(rgb(theme.active))
            .flex()
            .flex_col()
            .gap(px(4.))
            .cursor_pointer()
            .when(selected, |row| row.bg(rgb(theme.primary_wash())))
            .when(!selected, |row| {
                row.hover(move |style| style.bg(rgb(hover)))
            })
            .child(top)
            .child(
                div()
                    .text_size(small)
                    .text_color(rgb(theme.foreground))
                    .truncate()
                    .child(entry.text.clone()),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .text_size(px((self.config.ui.size - 2.).max(10.)))
                    .text_color(rgb(theme.muted))
                    .child(fl!("memory-entry-id", id = entry.id))
                    .child("·")
                    .child(fl!("memory-entry-uses", count = entry.uses))
                    .child("·")
                    .child(fl!("memory-entry-used", ago = ago)),
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                this.select_memory_entry(select_target.clone(), cx);
            }))
    }

    fn memory_kind_pill(
        &self,
        kind: Option<Kind>,
        active: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = &self.theme;
        let hover = theme.active;
        let id = match kind {
            Some(kind) => format!("memory-filter-kind-{}", kind.as_str()),
            None => "memory-filter-kind-all".to_owned(),
        };
        let label = match kind {
            Some(kind) => kind_label(kind),
            None => fl!("memory-kind-all"),
        };
        div()
            .id(SharedString::from(id.clone()))
            .debug_selector(move || id.clone())
            .px(px(8.))
            .h(px(21.))
            .flex()
            .items_center()
            .gap(px(5.))
            .rounded_full()
            .border_1()
            .text_size(px((self.config.ui.size - 1.5).max(10.)))
            .cursor_pointer()
            .when(active, |el| {
                el.bg(rgb(theme.primary_wash()))
                    .border_color(rgb(theme.primary()))
                    .text_color(rgb(theme.foreground))
                    .font_weight(FontWeight::SEMIBOLD)
            })
            .when(!active, |el| {
                el.border_color(rgb(theme.active))
                    .text_color(rgb(theme.subtext()))
                    .hover(move |style| style.bg(rgb(hover)))
            })
            .when_some(kind, |pill, kind| {
                pill.child(
                    div()
                        .size(px(6.))
                        .rounded_full()
                        .bg(rgb(kind_color(theme, kind))),
                )
            })
            .child(label)
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some(page) = &mut this.memory.page {
                    page.kind_filter = kind;
                    cx.notify();
                }
            }))
    }

    fn render_memory_undo_toast(&self, pending: &PendingDelete, cx: &mut Context<Self>) -> Div {
        let theme = &self.theme;
        let small = px(self.config.ui.size - 1.);
        let message = if pending.from_prune || pending.entries.len() > 1 {
            fl!("memory-undo-forgot-many", count = pending.entries.len())
        } else {
            let id = pending.entries.first().map_or(0, |entry| entry.id);
            fl!("memory-undo-forgot-one", id = id)
        };
        div()
            .debug_selector(|| "memory-undo-toast".into())
            .absolute()
            .bottom(px(16.))
            .left(px(0.))
            .right(px(0.))
            .flex()
            .justify_center()
            .child(
                div()
                    .px_3()
                    .py_2()
                    .rounded(px(corners::PANEL))
                    .bg(rgb(theme.surface))
                    .border_1()
                    .border_color(rgb(theme.primary()))
                    .flex()
                    .items_center()
                    .gap_3()
                    .text_size(small)
                    .child(message)
                    .child(
                        div()
                            .id("memory-undo-button")
                            .debug_selector(|| "memory-undo-button".into())
                            .px(px(10.))
                            .h(px(22.))
                            .flex()
                            .items_center()
                            .rounded(px(corners::SMALL))
                            .bg(rgb(theme.primary()))
                            .text_color(rgb(theme.text_on(theme.primary())))
                            .font_weight(FontWeight::SEMIBOLD)
                            .cursor_pointer()
                            .child(fl!("memory-undo"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.undo_memory_delete(cx);
                            })),
                    ),
            )
    }
}

pub(super) fn kind_label(kind: Kind) -> String {
    match kind {
        Kind::Fact => fl!("memory-kind-fact"),
        Kind::Gotcha => fl!("memory-kind-gotcha"),
        Kind::Command => fl!("memory-kind-command"),
        Kind::Decision => fl!("memory-kind-decision"),
        Kind::Preference => fl!("memory-kind-preference"),
        Kind::Handoff => fl!("memory-kind-handoff"),
    }
}

pub(super) fn kind_color(theme: &crate::config::Theme, kind: Kind) -> u32 {
    let slot = match kind {
        Kind::Gotcha => 1,
        Kind::Preference => 2,
        Kind::Handoff => 3,
        Kind::Fact => 4,
        Kind::Decision => 5,
        Kind::Command => 6,
    };
    theme.ink(theme.palette[slot])
}
