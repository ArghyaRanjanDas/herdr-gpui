//! The macOS-style sidebar (search box, scope filter pills, 10 squircle panes),
//! top breadcrumb/history bar, and bottom save status footer.
// i18n: migrated
use super::{search::Filter, *};

pub(super) const NAVIGATION_PADDING: f32 = 12.;

impl SettingsWindow {
    pub(super) fn navigation(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        use crate::panel_resize::{PanelDrag, Side, handle};
        let theme = &self.theme;
        let mut items: Vec<AnyElement> = Vec::new();
        let mut prev_cluster = None;
        for (index, &pane) in Pane::ALL.iter().enumerate() {
            if let Some(prev) = prev_cluster
                && prev != pane.cluster()
            {
                items.push(
                    div()
                        .h(px(1.))
                        .mx(px(8.))
                        .my(px(4.))
                        .bg(rgb(theme.active))
                        .into_any_element(),
                );
            }
            items.push(self.navigation_row(index, pane, cx).into_any_element());
            prev_cluster = Some(pane.cluster());
        }
        div()
            .id("settings-navigation")
            .role(Role::Navigation)
            .aria_label(fl!("settings-sections-label"))
            .relative()
            .w(px(self.navigation_width.width(self.viewport_width)))
            .on_drag_move(
                cx.listener(|this, event: &DragMoveEvent<PanelDrag>, _, cx| {
                    if *event.drag(cx) == PanelDrag::SettingsNavigation
                        && this.navigation_width.drag(
                            Side::start(),
                            event.bounds,
                            event.event.position.x,
                        )
                    {
                        cx.notify();
                    }
                }),
            )
            .h_full()
            .flex_none()
            .flex()
            .flex_col()
            .p(px(NAVIGATION_PADDING))
            .gap(px(4.))
            .bg(rgb(mix(theme.surface, theme.background, 25)))
            .border_e(px(1.))
            .border_color(rgb(theme.active))
            .child(
                div()
                    .debug_selector(|| "settings-nav-search".into())
                    .child(self.nav_search.clone()),
            )
            .child(self.search_filter_pills(cx))
            .child(
                self.scroll_area(
                    scrollbar::Pane::Sections,
                    div()
                        .id("settings-sections")
                        .debug_selector(|| "settings-sections".into())
                        .role(Role::TabList)
                        .aria_label(fl!("settings-sections"))
                        .aria_orientation(Orientation::Vertical)
                        .flex_1()
                        .min_h_0()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .overflow_y_scroll()
                        .track_scroll(&self.navigation_scroll)
                        .children(items),
                    cx,
                ),
            )
            .child(handle(
                "settings-navigation-resize",
                Side::start(),
                PanelDrag::SettingsNavigation,
                cx.listener(|this, _, _, cx| {
                    this.navigation_width.reset();
                    cx.notify();
                }),
            ))
    }

    fn search_filter_pills(&self, cx: &mut Context<Self>) -> Div {
        let theme = &self.theme;
        let is_light = crate::contrast::luminance(theme.background)
            > crate::contrast::luminance(theme.foreground);
        let track_bg = if is_light {
            mix(theme.active, theme.surface, 50)
        } else {
            mix(theme.background, theme.surface, 55)
        };
        let neutral_thumb_bg = if is_light {
            theme.background
        } else {
            theme.active
        };
        let neutral_thumb_border = if is_light {
            theme.active
        } else {
            mix(theme.active, theme.foreground, 14)
        };
        let active_filter_border = mix(theme.active, theme.primary(), 45);
        div()
            .debug_selector(|| "settings-search-filters".into())
            .flex()
            .flex_col()
            .gap(px(2.))
            .p(px(2.))
            .mt(px(2.))
            .mb(px(4.))
            .rounded(px(corners::CONTROL))
            .border_1()
            .border_color(rgb(theme.active))
            .bg(rgb(track_bg))
            .children(Filter::ALL.chunks(2).map(|pair| {
                div()
                    .row()
                    .gap(px(2.))
                    .min_w_0()
                    .children(pair.iter().copied().map(|filter| {
                        let active = self.search_filter == filter;
                        let accented = active && filter != Filter::All;
                        let id = format!("settings-filter-{}", filter.slug());
                        let selector = id.clone();
                        let dot = match filter {
                            Filter::Herdr => Some(ui::source_color(theme, ui::Source::Herdr)),
                            Filter::Sheprd => Some(ui::source_color(theme, ui::Source::Sheprd)),
                            Filter::All | Filter::Modified => None,
                        };
                        div()
                            .id(ElementId::Name(id.into()))
                            .debug_selector(move || selector.clone())
                            .role(Role::Button)
                            .aria_label(filter.label())
                            .aria_toggled(if active {
                                Toggled::True
                            } else {
                                Toggled::False
                            })
                            .flex_1()
                            .min_w_0()
                            .min_h(px(22.))
                            .px(px(6.))
                            .py(px(3.))
                            .row()
                            .items_center()
                            .justify_center()
                            .gap(px(5.))
                            .rounded(px(corners::CONTROL - 2.))
                            .border_1()
                            .border_color(if accented {
                                rgb(active_filter_border).into()
                            } else if active {
                                rgb(neutral_thumb_border).into()
                            } else {
                                transparent_black()
                            })
                            .when(accented, |pill| pill.bg(rgb(theme.primary_wash())))
                            .when(active && !accented, |pill| pill.bg(rgb(neutral_thumb_bg)))
                            .text_size(px(11.))
                            .line_height(px(14.))
                            .font_weight(if active {
                                FontWeight::SEMIBOLD
                            } else {
                                FontWeight::MEDIUM
                            })
                            .text_color(rgb(if accented {
                                theme.primary()
                            } else if active {
                                theme.foreground
                            } else {
                                theme.subtext()
                            }))
                            .cursor_pointer()
                            .when(!active, |pill| {
                                pill.hover(|pill| {
                                    pill.bg(rgb(theme.active)).text_color(rgb(theme.foreground))
                                })
                            })
                            .children(dot.map(|color| {
                                div().flex_none().size(px(5.)).rounded_full().bg(rgb(color))
                            }))
                            .child(div().min_w_0().text_center().child(filter.label()))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.set_search_filter(filter, cx);
                            }))
                    }))
            }))
    }

    fn pane_badge(&self, pane: Pane) -> Option<String> {
        match pane {
            #[cfg(feature = "cloud")]
            Pane::Cloud => {
                let count = crate::cloud::enabled().len();
                Some(fl!("settings-badge-on", count = count))
            }
            Pane::Remote => Some(if self.config.remote.enabled {
                fl!("settings-badge-live")
            } else {
                fl!("settings-badge-off")
            }),
            Pane::Labs => {
                let count = crate::config::Feature::ALL
                    .iter()
                    .filter(|f| !f.is_cloud() && self.config.features.enabled(**f))
                    .count();
                (count > 0).then(|| count.to_string())
            }
            _ => None,
        }
    }

    fn navigation_row(&self, index: usize, pane: Pane, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = &self.theme;
        let selected = !self.showing_search() && self.section.pane() == pane;
        let badge = self.pane_badge(pane);
        let root = pane.root();
        div()
            .id(("settings-section", index))
            .role(Role::Tab)
            .aria_label(pane.label())
            .aria_selected(selected)
            .relative()
            .map(|row| {
                #[cfg(all(feature = "integration-test", target_os = "macos"))]
                let row = row.child(native::probe(index));
                row
            })
            .debug_selector(move || pane.selector())
            .row()
            .items_center()
            .gap(px(9.))
            .px(px(8.))
            .py(px(5.))
            .rounded(px(corners::CONTROL))
            .cursor_pointer()
            .when(selected, |el| el.bg(rgb(theme.primary_wash())))
            .hover(|el| el.bg(rgb(theme.active)))
            .child(ui::squircle(pane.icon(), pane.squircle_color(), 22.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .font_weight(if selected {
                        FontWeight::SEMIBOLD
                    } else {
                        FontWeight::MEDIUM
                    })
                    .child(pane.label()),
            )
            .children(badge.map(|text| {
                div()
                    .flex_none()
                    .text_size(px(10.))
                    .text_color(rgb(if selected {
                        theme.primary()
                    } else {
                        theme.subtext()
                    }))
                    .child(text)
            }))
            .on_click(cx.listener(move |this, _, window, cx| this.select_section(root, window, cx)))
    }

    /// Top breadcrumb & Back/Forward history bar above the Settings body.
    pub(super) fn body_toolbar(&self, cx: &mut Context<Self>) -> Div {
        let theme = &self.theme;
        let searching = self.showing_search();
        let pane = self.section.pane();
        let is_subpage = !searching && !self.section.is_pane_root();
        let can_back = !self.nav_back.is_empty() || is_subpage;
        let can_forward = !self.nav_forward.is_empty();
        let nav_button = |id: &'static str, icon: &'static str, label: String, enabled: bool| {
            let btn = div()
                .id(id)
                .debug_selector(move || id.into())
                .role(Role::Button)
                .aria_label(label)
                .size(px(26.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(corners::CONTROL))
                .when(enabled, |b| {
                    b.cursor_pointer().hover(|s| s.bg(rgb(theme.active)))
                })
                .when(!enabled, |b| b.opacity(0.35))
                .child(
                    svg()
                        .path(icon)
                        .size(px(14.))
                        .text_color(rgb(theme.foreground)),
                );
            crate::accessibility::disabled(btn, !enabled)
        };
        let back = nav_button(
            "settings-nav-back",
            "icons/chevron-left.svg",
            fl!("settings-nav-back"),
            can_back,
        )
        .when(can_back, |b| {
            b.on_click(cx.listener(|this, _, window, cx| this.go_back(window, cx)))
        });
        let forward = nav_button(
            "settings-nav-forward",
            "icons/chevron-right.svg",
            fl!("settings-nav-forward"),
            can_forward,
        )
        .when(can_forward, |b| {
            b.on_click(cx.listener(|this, _, window, cx| this.go_forward(window, cx)))
        });

        let crumb = if searching {
            div()
                .row()
                .items_center()
                .gap(px(8.))
                .child(
                    div()
                        .text_size(px(14.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(fl!("settings-results")),
                )
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(rgb(theme.subtext()))
                        .child(fl!(
                            "settings-search-results-count",
                            count = self.visible_results().len()
                        )),
                )
        } else if is_subpage {
            let root = pane.root();
            div()
                .row()
                .items_center()
                .gap(px(6.))
                .child(
                    div()
                        .id("settings-breadcrumb-parent")
                        .debug_selector(|| "settings-breadcrumb-parent".into())
                        .role(Role::Button)
                        .aria_label(pane.label())
                        .text_size(px(14.))
                        .text_color(rgb(theme.subtext()))
                        .cursor_pointer()
                        .hover(|s| s.text_color(rgb(theme.foreground)))
                        .child(pane.label())
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.select_section(root, window, cx)
                        })),
                )
                .child(
                    svg()
                        .path("icons/chevron-right.svg")
                        .size(px(12.))
                        .text_color(rgb(theme.muted)),
                )
                .child(
                    div()
                        .text_size(px(14.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(self.section.label()),
                )
        } else {
            div()
                .text_size(px(14.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(pane.label())
        };

        div()
            .debug_selector(|| "settings-body-toolbar".into())
            .flex_none()
            .h(px(40.))
            .px(px(20.))
            .row()
            .items_center()
            .gap(px(10.))
            .border_b_1()
            .border_color(rgb(theme.active))
            .bg(rgb(theme.background))
            .child(
                div()
                    .row()
                    .items_center()
                    .gap(px(2.))
                    .child(back)
                    .child(forward),
            )
            .child(div().flex_1().min_w_0().child(crumb))
            .when(searching, |bar| {
                bar.child(
                    ui::button(
                        theme,
                        "settings-clear-search",
                        fl!("settings-filter-clear"),
                        true,
                    )
                    .on_click(cx.listener(|this, _, _, cx| this.clear_search(cx))),
                )
            })
    }

    fn pending_drafts(&self) -> Vec<String> {
        [
            (self.theme_dirty(), fl!("settings-draft-theme")),
            (self.layout_intent.is_some(), fl!("settings-draft-layout")),
            (self.sidebar_dirty(), fl!("settings-draft-sidebar")),
        ]
        .into_iter()
        .filter_map(|(dirty, name)| dirty.then_some(name))
        .collect()
    }

    pub(super) fn footer_text(&self) -> String {
        let pending = self.pending_drafts();
        if let Some(error) = &self.error {
            error.clone()
        } else if self.loading {
            fl!("settings-loading")
        } else if let Some(status) = &self.status {
            status.clone()
        } else if pending.is_empty() {
            match self.section {
                // Its account fields are a form with their own Save button.
                #[cfg(feature = "cloud")]
                Section::CloudDevices => {
                    fl!("settings-saved-cloud")
                }
                _ => fl!("settings-saved"),
            }
        } else {
            fl!("settings-unsaved", drafts = pending.join(", "))
        }
    }

    pub(super) fn footer(&self, cx: &mut Context<Self>) -> Div {
        let pending = self.pending_drafts();
        let text = self.footer_text();
        div()
            .flex_none()
            .min_h(px(36.))
            .px(px(16.))
            .row()
            .items_center()
            .gap(px(12.))
            .border_t_1()
            .border_color(rgb(self.theme.active))
            .text_size(px(11.))
            .when(!pending.is_empty() && self.error.is_none(), |footer| {
                footer.child(
                    div()
                        .size(px(7.))
                        .rounded_full()
                        .bg(rgb(self.theme.ink(0xe3b341))),
                )
            })
            .child(
                div()
                    .id("settings-footer-status")
                    .debug_selector(|| "settings-footer-status".into())
                    .role(Role::Status)
                    .aria_label(SharedString::from(text.clone()))
                    .flex_1()
                    .min_w_0()
                    .child(text),
            )
            .when(!pending.is_empty(), |footer| {
                footer.child(
                    self.control_choice(
                        "settings-footer-save",
                        fl!("settings-save-now"),
                        false,
                        !self.busy(),
                    )
                    .debug_selector(|| "settings-footer-save".into())
                    .role(Role::Button)
                    .aria_label(fl!("settings-save-now"))
                    .flex_none()
                    .px(px(10.))
                    .py(px(3.))
                    .on_click(cx.listener(|this, _, _, cx| this.save_pending_drafts(cx))),
                )
            })
            .child(
                self.control_choice(
                    "settings-footer-reload",
                    fl!("settings-reload"),
                    false,
                    true,
                )
                .debug_selector(|| "settings-footer-reload".into())
                .role(Role::Button)
                .aria_label(fl!("settings-reload"))
                .flex_none()
                .px(px(10.))
                .py(px(3.))
                .on_click(cx.listener(|this, _, _, cx| this.reload(cx))),
            )
    }
}
