//! Searching and filtering Settings: typing in the sidebar box or picking a
//! scope filter (`Modified`, `Herdr`, `Sheprd`) swaps the body for a grouped
//! card of matches with inline toggles and click-to-jump navigation.
// i18n: migrated
use super::{SettingsWindow, catalog, ui};
use crate::direction::Logical;
use crate::{
    config::ThemeName,
    i18n::{self, fl},
};
use gpui::{prelude::*, *};
use std::collections::HashMap;

/// Scope filter pills under the sidebar search box.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Filter {
    #[default]
    All,
    Modified,
    Herdr,
    Sheprd,
}

impl Filter {
    pub(super) const ALL: [Self; 4] = [Self::All, Self::Modified, Self::Herdr, Self::Sheprd];

    pub(super) const fn slug(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Modified => "modified",
            Self::Herdr => "herdr",
            Self::Sheprd => "sheprd",
        }
    }

    pub(super) fn label(self) -> String {
        let id = match self {
            Self::All => "settings-filter-all",
            Self::Modified => "settings-filter-modified",
            Self::Herdr => "settings-filter-herdr",
            Self::Sheprd => "settings-filter-sheprd",
        };
        i18n::message(id, &[])
    }
}

/// Where each row was last painted, by row id, for scrolling to it.
#[derive(Default)]
pub(super) struct RowBounds(pub HashMap<SharedString, Bounds<Pixels>>);
impl Global for RowBounds {}

/// Records the bounds of the element it is a child of under `id`. Absolute, so
/// it takes no room in the row's layout.
pub(super) fn track_bounds(id: SharedString) -> impl IntoElement {
    canvas(
        move |bounds, _, cx| {
            cx.default_global::<RowBounds>().0.insert(id, bounds);
        },
        |_, _, _, _| {},
    )
    .absolute()
    .size_full()
}

/// Space kept above a row that search scrolls to the top of the body.
const SCROLL_MARGIN: f32 = 12.;

impl SettingsWindow {
    /// Whether the body currently displays search or scope-filtered results.
    pub(super) fn showing_search(&self) -> bool {
        self.search_results.is_some() || self.search_filter != Filter::All
    }

    /// Shows the results for `query`, or the page again when empty and unfiltered.
    pub(super) fn set_search_query(&mut self, query: &str, cx: &mut Context<Self>) {
        let results = (!query.trim().is_empty()).then(|| catalog::search(query));
        if results != self.search_results {
            if results.is_some() {
                self.drop_number_preview(cx);
            }
            self.search_results = results;
            self.body_scroll.set_offset(Point::default());
            cx.notify();
        }
    }

    pub(super) fn set_search_filter(&mut self, filter: Filter, cx: &mut Context<Self>) {
        if self.search_filter == filter {
            return;
        }
        if filter != Filter::All {
            self.drop_number_preview(cx);
        }
        self.search_filter = filter;
        self.body_scroll.set_offset(Point::default());
        cx.notify();
    }

    /// Whether the page renders a row needing `availability` right now.
    pub(super) fn available(&self, availability: catalog::Availability) -> bool {
        match availability {
            catalog::Availability::Always => true,
            catalog::Availability::FollowingSystemTheme => {
                ThemeName::follows_system(self.drafted_theme())
            }
            catalog::Availability::Windows => cfg!(windows),
            #[cfg(feature = "cloud")]
            catalog::Availability::CloudProviders => !crate::cloud::enabled().is_empty(),
        }
    }

    /// Matching catalog indices after availability and scope-filter checks.
    pub(super) fn visible_results(&self) -> Vec<usize> {
        let candidates: Vec<usize> = match &self.search_results {
            Some(results) => results.clone(),
            None if self.search_filter != Filter::All => (0..catalog::CATALOG.len()).collect(),
            None => return Vec::new(),
        };
        candidates
            .into_iter()
            .filter(|index| {
                catalog::CATALOG.get(*index).is_some_and(|entry| {
                    self.available(entry.availability)
                        && match self.search_filter {
                            Filter::All => true,
                            Filter::Modified => self.is_modified(entry.id),
                            Filter::Herdr => entry.source == ui::Source::Herdr,
                            Filter::Sheprd => entry.source == ui::Source::Sheprd,
                        }
                })
            })
            .collect()
    }

    /// Drops the query, scope filter, and results, leaving the selected page showing.
    pub(super) fn clear_search(&mut self, cx: &mut Context<Self>) {
        self.search_results = None;
        self.search_filter = Filter::All;
        self.nav_search.update(cx, |input, cx| input.clear(cx));
    }

    /// Enter opens the first result and Escape clears the query, while the
    /// search box has focus. Returns whether the key was used.
    pub(super) fn search_key(
        &mut self,
        key: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let input = self.nav_search.read(cx);
        if !self.showing_search() || input.is_composing() || !input.focus.is_focused(window) {
            return false;
        }
        match key {
            "enter" => {
                if let Some(index) = self.visible_results().first().copied() {
                    self.open_result(index, window, cx);
                }
            }
            "escape" => self.clear_search(cx),
            _ => return false,
        }
        window.prevent_default();
        true
    }

    /// Opens the page of catalog entry `index` and scrolls its row into view.
    pub(super) fn open_result(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(entry) = catalog::CATALOG.get(index) else {
            return;
        };
        cx.default_global::<RowBounds>().0.clear();
        self.select_section(entry.section, window, cx);
        let id = entry.id;
        cx.on_next_frame(window, move |_, window, cx| {
            cx.on_next_frame(window, move |this, _, cx| this.scroll_to_row(id, cx));
        });
    }

    /// Scrolls the body so the row `id` sits at its top, if it was painted.
    pub(super) fn scroll_to_row(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(row) = cx.default_global::<RowBounds>().0.get(id).copied() else {
            return;
        };
        let offset = self.body_scroll.offset();
        let top = self.body_scroll.bounds().top();
        let wanted = (row.top() - top - px(SCROLL_MARGIN)).max(px(0.));
        let furthest = self.body_scroll.max_offset().y;
        let y = (offset.y - wanted).max(-furthest).min(px(0.));
        self.body_scroll.set_offset(point(offset.x, y));
        cx.notify();
    }

    /// The body while a query or scope filter is active: one row per match in
    /// a grouped card, with inline toggles where available and click-to-jump.
    pub(super) fn render_search_results(&self, cx: &mut Context<Self>) -> Div {
        let theme = &self.theme;
        let results = self.visible_results();
        if results.is_empty() {
            return ui::card(theme).child(
                div()
                    .debug_selector(|| "settings-search-empty".into())
                    .py(px(14.))
                    .text_color(rgb(theme.subtext()))
                    .child(fl!("settings-search-empty")),
            );
        }
        let total = results.len();
        let mut card = ui::card(theme);
        for (n, index) in results.into_iter().enumerate() {
            let Some(entry) = catalog::CATALOG.get(index) else {
                continue;
            };
            let id = format!("settings-search-result-{n}");
            let title = fl!(
                "settings-search-result",
                section = entry.section.label(),
                title = entry.title()
            );
            let description = entry.description();
            let mut row = ui::row(theme, id.clone(), title.clone()).tag(entry.source);
            if !description.is_empty() {
                row = row.description(description.clone());
            }
            if n + 1 == total {
                row = row.last();
            }
            if let Some(inline) = self.inline_search_control(entry.id, cx) {
                row = row.control(inline);
            } else {
                row = row.control(
                    div()
                        .row()
                        .items_center()
                        .gap(px(4.))
                        .text_size(px(10.5))
                        .text_color(rgb(theme.subtext()))
                        .child(fl!("settings-search-open"))
                        .child(
                            svg()
                                .path("icons/chevron-right.svg")
                                .size(px(12.))
                                .text_color(rgb(theme.muted)),
                        ),
                );
            }
            card = card.child(
                row.into_div()
                    .id(ElementId::Name(id.into()))
                    .role(Role::Button)
                    .aria_label(title)
                    .when(!description.is_empty(), |row| {
                        row.aria_description(description)
                    })
                    .cursor_pointer()
                    .hover(|row| row.bg(rgb(theme.active)))
                    .on_click(
                        cx.listener(move |this, _, window, cx| this.open_result(index, window, cx)),
                    ),
            );
        }
        card
    }
}
