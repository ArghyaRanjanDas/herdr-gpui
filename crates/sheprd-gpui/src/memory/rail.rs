//! Left navigation rail (wide layout) and top scope bar (medium/compact layouts)
//! for the Memory activity bar section.
// i18n: migrated

use super::{Page, model::Nav};
use crate::{SheprdWindow, config::corners, i18n::fl};
use gpui::{prelude::*, *};
use sheprd_memory::Kind;
use std::{collections::HashSet, path::PathBuf};

const RAIL_WIDTH: f32 = 196.;

impl SheprdWindow {
    pub(super) fn render_memory_rail(
        &self,
        page: &Page,
        hidden: &HashSet<(PathBuf, i64)>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = &self.theme;
        let pinned_total: usize = self
            .memory
            .repos
            .iter()
            .flat_map(|repo| {
                repo.entries.iter().filter(|entry| {
                    entry.pinned && !hidden.contains(&(repo.common_dir.clone(), entry.id))
                })
            })
            .count();
        let handoff_total: usize = self
            .memory
            .repos
            .iter()
            .flat_map(|repo| {
                repo.entries.iter().filter(|entry| {
                    entry.kind == Kind::Handoff
                        && !hidden.contains(&(repo.common_dir.clone(), entry.id))
                })
            })
            .count();

        let mut rail = div()
            .id("memory-rail")
            .debug_selector(|| "memory-rail".into())
            .w(px(RAIL_WIDTH))
            .min_w(px(160.))
            .flex_shrink(1.)
            .h_full()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&page.rail_scroll)
            .bg(rgb(theme.sidebar_background()))
            .border_r_1()
            .border_color(rgb(theme.active))
            .p_2()
            .flex()
            .flex_col()
            .gap_3();

        rail = rail.child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(self.memory_rail_heading(fl!("memory-rail-views")))
                .child(self.memory_rail_row(
                    "memory-nav-pinned",
                    fl!("memory-rail-pinned"),
                    Some("icons/star-full.svg"),
                    pinned_total,
                    page.nav == Nav::AllPinned,
                    false,
                    Nav::AllPinned,
                    cx,
                ))
                .child(self.memory_rail_row(
                    "memory-nav-handoffs",
                    fl!("memory-rail-handoffs"),
                    Some("icons/git-branch.svg"),
                    handoff_total,
                    page.nav == Nav::BranchHandoffs,
                    false,
                    Nav::BranchHandoffs,
                    cx,
                )),
        );

        let mut repos_col = div()
            .flex()
            .flex_col()
            .gap(px(2.))
            .child(self.memory_rail_heading(fl!("memory-rail-repositories")));

        for (index, repo) in self.memory.repos.iter().enumerate() {
            let repo_dir = repo.common_dir.clone();
            let expanded = page.nav.repo() == Some(repo.common_dir.as_path());
            let label = if repo.focused {
                format!("{} ({})", repo.label, fl!("memory-rail-focused"))
            } else {
                repo.label.clone()
            };
            repos_col = repos_col.child(self.memory_rail_row(
                format!("memory-nav-repo-{index}"),
                label,
                Some(if expanded {
                    "icons/chevron-down.svg"
                } else {
                    "icons/chevron-right.svg"
                }),
                repo.visible_count(hidden),
                page.nav == Nav::RepoAll(repo_dir.clone()),
                false,
                Nav::RepoAll(repo_dir.clone()),
                cx,
            ));
            if expanded {
                repos_col = repos_col.child(self.memory_rail_row(
                    format!("memory-nav-repo-{index}-wide"),
                    fl!("memory-rail-repo-wide"),
                    None,
                    repo.repo_wide_count(hidden),
                    page.nav == Nav::RepoWide(repo_dir.clone()),
                    true,
                    Nav::RepoWide(repo_dir.clone()),
                    cx,
                ));
                for (branch_index, branch) in repo.entry_branches(hidden).into_iter().enumerate() {
                    let count = repo.branch_count(&branch, hidden);
                    let nav = Nav::RepoBranch {
                        repo: repo_dir.clone(),
                        branch: branch.clone(),
                    };
                    let active = page.nav == nav;
                    repos_col = repos_col.child(self.memory_rail_row(
                        format!("memory-nav-repo-{index}-branch-{branch_index}"),
                        branch,
                        Some("icons/git-branch.svg"),
                        count,
                        active,
                        true,
                        nav,
                        cx,
                    ));
                }
            }
        }
        rail.child(repos_col)
    }

    /// Top scope switcher shown when the window is too narrow for the left rail,
    /// preserving access to smart views, repositories, Repo-wide, and branch scopes
    /// inside a height-limited scrollable bar so many branches never hide entries.
    pub(super) fn render_memory_compact_nav(
        &self,
        page: &Page,
        hidden: &HashSet<(PathBuf, i64)>,
        max_height: Pixels,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = &self.theme;
        let mut primary = div()
            .flex_none()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_1()
            .child(self.memory_nav_chip(
                "memory-compact-pinned",
                fl!("memory-rail-pinned"),
                page.nav == Nav::AllPinned,
                Nav::AllPinned,
                cx,
            ))
            .child(self.memory_nav_chip(
                "memory-compact-handoffs",
                fl!("memory-rail-handoffs"),
                page.nav == Nav::BranchHandoffs,
                Nav::BranchHandoffs,
                cx,
            ));
        for (index, repo) in self.memory.repos.iter().enumerate() {
            let repo_dir = repo.common_dir.clone();
            let active = page.nav.repo() == Some(repo.common_dir.as_path());
            let label = format!("{} ({})", repo.label, repo.visible_count(hidden));
            primary = primary.child(self.memory_nav_chip(
                format!("memory-compact-repo-{index}"),
                label,
                active,
                Nav::RepoAll(repo_dir),
                cx,
            ));
        }

        let scope_row = page
            .nav
            .repo()
            .and_then(|dir| self.memory.repo(dir))
            .map(|repo| {
                let repo_dir = repo.common_dir.clone();
                let mut row = div()
                    .debug_selector(|| "memory-compact-scopes".into())
                    .flex_none()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_1()
                    .child(self.memory_nav_chip(
                        "memory-compact-repo-all",
                        fl!("memory-kind-all"),
                        page.nav == Nav::RepoAll(repo_dir.clone()),
                        Nav::RepoAll(repo_dir.clone()),
                        cx,
                    ))
                    .child(self.memory_nav_chip(
                        "memory-compact-repo-wide",
                        format!(
                            "{} ({})",
                            fl!("memory-rail-repo-wide"),
                            repo.repo_wide_count(hidden)
                        ),
                        page.nav == Nav::RepoWide(repo_dir.clone()),
                        Nav::RepoWide(repo_dir.clone()),
                        cx,
                    ));
                for (branch_index, branch) in repo.entry_branches(hidden).into_iter().enumerate() {
                    let count = repo.branch_count(&branch, hidden);
                    let nav = Nav::RepoBranch {
                        repo: repo_dir.clone(),
                        branch: branch.clone(),
                    };
                    let active = page.nav == nav;
                    row = row.child(self.memory_nav_chip(
                        format!("memory-compact-branch-{branch_index}"),
                        format!("{branch} ({count})"),
                        active,
                        nav,
                        cx,
                    ));
                }
                row
            });

        div()
            .id("memory-compact-nav")
            .debug_selector(|| "memory-compact-nav".into())
            .flex_none()
            .max_h(max_height)
            .overflow_y_scroll()
            .track_scroll(&page.compact_nav_scroll)
            .border_b_1()
            .border_color(rgb(theme.active))
            .bg(rgb(theme.sidebar_background()))
            .child(
                div()
                    .px_3()
                    .py_2()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(primary)
                    .children(scope_row),
            )
    }

    fn memory_rail_heading(&self, title: String) -> Div {
        div()
            .px_2()
            .pb(px(2.))
            .text_size(px((self.config.ui.size - 2.5).max(10.)))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(rgb(self.theme.muted))
            .child(title.to_uppercase())
    }

    #[allow(clippy::too_many_arguments)]
    fn memory_rail_row(
        &self,
        id: impl Into<SharedString>,
        label: String,
        icon: Option<&'static str>,
        count: usize,
        active: bool,
        indent: bool,
        nav: Nav,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = &self.theme;
        let id = id.into();
        let selector = id.clone();
        let hover = theme.active;
        let small = px(self.config.ui.size - 1.);
        div()
            .id(id)
            .debug_selector(move || selector.to_string())
            .px_2()
            .when(indent, |el| el.pl(px(20.)))
            .py(px(5.))
            .rounded(px(corners::SMALL))
            .flex()
            .items_center()
            .gap(px(6.))
            .text_size(small)
            .cursor_pointer()
            .when(active, |el| {
                el.bg(rgb(theme.primary_wash()))
                    .text_color(rgb(theme.foreground))
                    .font_weight(FontWeight::SEMIBOLD)
            })
            .when(!active, |el| {
                el.text_color(rgb(theme.subtext()))
                    .hover(move |style| style.bg(rgb(hover)))
            })
            .when_some(icon, |row, path| {
                row.child(
                    svg()
                        .path(path)
                        .size(px(12.))
                        .flex_none()
                        .text_color(rgb(if active {
                            theme.foreground
                        } else {
                            theme.muted
                        })),
                )
            })
            .child(div().flex_1().min_w_0().truncate().child(label))
            .child(
                div()
                    .flex_none()
                    .text_size(px((self.config.ui.size - 2.).max(10.)))
                    .text_color(rgb(theme.muted))
                    .child(count.to_string()),
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                this.select_memory_nav(nav.clone(), cx);
            }))
    }

    fn memory_nav_chip(
        &self,
        id: impl Into<SharedString>,
        label: String,
        active: bool,
        nav: Nav,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = &self.theme;
        let hover = theme.active;
        let id = id.into();
        let selector = id.clone();
        div()
            .id(id)
            .debug_selector(move || selector.to_string())
            .max_w_full()
            .px(px(8.))
            .h(px(22.))
            .flex()
            .items_center()
            .rounded(px(corners::SMALL))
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
            .child(div().min_w_0().truncate().child(label))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.select_memory_nav(nav.clone(), cx);
            }))
    }
}
