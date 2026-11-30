//! Regression tests for the macOS-style 10-pane Settings shell: drill-down
//! navigation, Back/Forward history, breadcrumb parent click, inline search
//! toggles, scope filter pills, and the live mini-preview.
use super::*;
use crate::config::preferences::Preference;
use crate::settings_window::{controls::preferences::PreferenceIo, search::Filter};
use gpui::{px, size};
use std::sync::{Arc, Mutex};

#[gpui::test]
fn drill_down_breadcrumb_and_history_navigate_between_parent_and_subpage(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(skill_fixture);
    cx.simulate_resize(size(px(960.), px(2200.)));
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.select_section(Section::Sidebar, window, cx);
        });
    });
    cx.update(|window, cx| crate::sidebar::layout_tests::full_draw(window, cx).clear(cx));
    assert!(cx.debug_bounds("settings-mini-preview").is_some());
    assert!(cx.debug_bounds("settings-breadcrumb-parent").is_none());

    let tabs_drill = cx.debug_bounds("workspace-drill-tabs").unwrap().center();
    cx.simulate_click(tabs_drill, Default::default());
    cx.run_until_parked();
    view.read_with(cx, |view, _| assert_eq!(view.section, Section::Tabs));

    cx.update(|window, cx| crate::sidebar::layout_tests::full_draw(window, cx).clear(cx));
    assert!(cx.debug_bounds("settings-breadcrumb-parent").is_some());

    let back = cx.debug_bounds("settings-nav-back").unwrap().center();
    cx.simulate_click(back, Default::default());
    cx.run_until_parked();
    view.read_with(cx, |view, _| assert_eq!(view.section, Section::Sidebar));

    cx.update(|window, cx| crate::sidebar::layout_tests::full_draw(window, cx).clear(cx));
    let forward = cx.debug_bounds("settings-nav-forward").unwrap().center();
    cx.simulate_click(forward, Default::default());
    cx.run_until_parked();
    view.read_with(cx, |view, _| assert_eq!(view.section, Section::Tabs));

    cx.update(|window, cx| crate::sidebar::layout_tests::full_draw(window, cx).clear(cx));
    let parent = cx
        .debug_bounds("settings-breadcrumb-parent")
        .unwrap()
        .center();
    cx.simulate_click(parent, Default::default());
    cx.run_until_parked();
    view.read_with(cx, |view, _| assert_eq!(view.section, Section::Sidebar));
}

#[gpui::test]
fn scope_filter_pills_and_inline_search_toggle_work_without_leaving_results(
    cx: &mut TestAppContext,
) {
    let (view, cx) = cx.add_window_view(skill_fixture);
    let edits = Arc::new(Mutex::new(Vec::new()));
    let captured = edits.clone();
    view.update(cx, |view, cx| {
        view.controls.preference_io = Some(PreferenceIo {
            write: Arc::new(move |edit| {
                captured.lock().unwrap().push(edit);
                Ok(())
            }),
            load: Arc::new(skill_load),
        });
        view.config.smooth_scroll = !Config::default().smooth_scroll;
        cx.notify();
    });
    cx.simulate_resize(size(px(960.), px(2200.)));
    cx.update(|window, cx| crate::sidebar::layout_tests::full_draw(window, cx).clear(cx));

    let modified_pill = cx
        .debug_bounds("settings-filter-modified")
        .unwrap()
        .center();
    cx.simulate_click(modified_pill, Default::default());
    cx.run_until_parked();
    cx.update(|window, cx| crate::sidebar::layout_tests::full_draw(window, cx).clear(cx));
    view.read_with(cx, |view, _| {
        assert_eq!(view.search_filter, Filter::Modified);
        assert!(
            view.visible_results()
                .iter()
                .any(|i| catalog::CATALOG[*i].id == "general-smooth-scroll")
        );
    });

    let toggle = cx
        .debug_bounds("search-inline-general-smooth-scroll")
        .unwrap()
        .center();
    cx.simulate_click(toggle, Default::default());
    cx.run_until_parked();
    assert_eq!(
        edits.lock().unwrap().pop(),
        Some(Preference::SmoothScroll(Config::default().smooth_scroll))
    );
    view.read_with(cx, |view, _| {
        assert_eq!(
            view.search_filter,
            Filter::Modified,
            "inline toggle keeps search results open"
        );
    });

    let herdr_pill = cx.debug_bounds("settings-filter-herdr").unwrap().center();
    cx.simulate_click(herdr_pill, Default::default());
    cx.run_until_parked();
    view.read_with(cx, |view, _| {
        assert!(!view.visible_results().is_empty());
        assert!(
            view.visible_results()
                .iter()
                .all(|i| catalog::CATALOG[*i].source == ui::Source::Herdr)
        );
    });
}

fn leak(name: String) -> &'static str {
    Box::leak(name.into_boxed_str())
}

fn assert_scope_filter_grid(cx: &mut VisualTestContext, context: &str) {
    let well = cx.debug_bounds("settings-search-filters").unwrap();
    let edge = cx.debug_bounds("settings-navigation-resize").unwrap();
    let all = cx.debug_bounds("settings-filter-all").unwrap();
    let modified = cx.debug_bounds("settings-filter-modified").unwrap();
    let herdr = cx.debug_bounds("settings-filter-herdr").unwrap();
    let sheprd = cx.debug_bounds("settings-filter-sheprd").unwrap();

    assert!(
        well.right() <= edge.right() + px(1.),
        "{context}: filter well spills past sidebar: well={well:?} edge={edge:?}"
    );
    for (name, cell) in [
        ("all", all),
        ("modified", modified),
        ("herdr", herdr),
        ("sheprd", sheprd),
    ] {
        assert!(
            cell.size.width > px(0.) && cell.size.height > px(0.),
            "{context}: {name} collapsed: {cell:?}"
        );
        assert!(
            cell.left() >= well.left() - px(1.)
                && cell.right() <= well.right() + px(1.)
                && cell.top() >= well.top() - px(1.)
                && cell.bottom() <= well.bottom() + px(1.),
            "{context}: {name} spills outside well: cell={cell:?} well={well:?}"
        );
    }
    assert!(
        (all.top() - modified.top()).abs() < px(1.),
        "{context}: top row misaligned: all={all:?} modified={modified:?}"
    );
    assert!(
        all.right() <= modified.left() + px(1.),
        "{context}: top row overlaps: all={all:?} modified={modified:?}"
    );
    assert!(
        (herdr.top() - sheprd.top()).abs() < px(1.),
        "{context}: bottom row misaligned: herdr={herdr:?} sheprd={sheprd:?}"
    );
    assert!(
        herdr.right() <= sheprd.left() + px(1.),
        "{context}: bottom row overlaps: herdr={herdr:?} sheprd={sheprd:?}"
    );
    assert!(
        herdr.top() >= all.bottom() - px(1.) && sheprd.top() >= modified.bottom() - px(1.),
        "{context}: rows overlap vertically: all={all:?} modified={modified:?} herdr={herdr:?} sheprd={sheprd:?}"
    );
    assert!(
        (all.size.width - modified.size.width).abs() < px(1.),
        "{context}: top row widths differ: all={all:?} modified={modified:?}"
    );
    assert!(
        (herdr.size.width - sheprd.size.width).abs() < px(1.),
        "{context}: bottom row widths differ: herdr={herdr:?} sheprd={sheprd:?}"
    );
    assert!(
        (all.left() - herdr.left()).abs() < px(1.),
        "{context}: left edges differ: all={all:?} herdr={herdr:?}"
    );
    assert!(
        (modified.right() - sheprd.right()).abs() < px(1.),
        "{context}: right edges differ: modified={modified:?} sheprd={sheprd:?}"
    );
}

fn assert_stacked_chat_rows(cx: &mut VisualTestContext, context: &str) {
    use crate::config::{ChatLauncher, ChatLayoutMode};

    for (row_id, desc_id, prefix, count) in [
        (
            "chat-layout",
            "chat-layout-description",
            "chat-layout-control",
            ChatLayoutMode::ALL.len(),
        ),
        (
            "chat-launcher",
            "chat-launcher-description",
            "chat-launcher-control",
            ChatLauncher::ALL.len(),
        ),
    ] {
        let row = cx.debug_bounds(row_id).unwrap();
        let desc = cx.debug_bounds(desc_id).unwrap();
        assert!(
            desc.size.width >= row.size.width - px(4.),
            "{context}: {desc_id} should span full row width: desc={desc:?} row={row:?}"
        );
        let segments: Vec<_> = (0..count)
            .map(|index| {
                let selector = leak(format!("{prefix}-{index}"));
                cx.debug_bounds(selector)
                    .unwrap_or_else(|| panic!("{context}: missing {selector}"))
            })
            .collect();
        for (index, seg) in segments.iter().enumerate() {
            assert!(
                seg.size.width > px(0.) && seg.size.height > px(0.),
                "{context}: {prefix}-{index} collapsed: {seg:?}"
            );
            assert!(
                seg.top() >= desc.bottom() - px(1.),
                "{context}: {prefix}-{index} overlaps description: seg={seg:?} desc={desc:?}"
            );
            assert!(
                seg.left() >= row.left() - px(1.)
                    && seg.right() <= row.right() + px(1.)
                    && seg.bottom() <= row.bottom() + px(1.),
                "{context}: {prefix}-{index} spills outside row: seg={seg:?} row={row:?}"
            );
        }
        for (i, a) in segments.iter().enumerate() {
            for (j, b) in segments.iter().enumerate().skip(i + 1) {
                let separated = a.right() <= b.left() + px(1.)
                    || b.right() <= a.left() + px(1.)
                    || a.bottom() <= b.top() + px(1.)
                    || b.bottom() <= a.top() + px(1.);
                assert!(
                    separated,
                    "{context}: {prefix}-{i} and {prefix}-{j} overlap: a={a:?} b={b:?}"
                );
            }
        }
    }
}

#[gpui::test]
fn scope_filters_lay_out_as_a_balanced_two_by_two_grid(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(skill_fixture);
    for (width, nav_width, label) in [
        (960., None, "960px default sidebar"),
        (680., None, "680px default sidebar"),
        (680., Some(150.), "680px min sidebar"),
    ] {
        view.update(cx, |view, cx| {
            view.navigation_width.restore(nav_width);
            cx.notify();
        });
        cx.simulate_resize(size(px(width), px(780.)));
        cx.update(|window, cx| crate::sidebar::layout_tests::full_draw(window, cx).clear(cx));
        assert_scope_filter_grid(cx, label);
    }
}

#[test]
fn scope_filters_stay_balanced_under_en_xa_at_minimum_width() {
    crate::i18n::leak_tests::under_en_xa("Settings en-XA scope filters", |cx, _| {
        let (view, cx) = cx.add_window_view(skill_fixture);
        for (width, nav_width, label) in [
            (960., None, "en-XA 960px default sidebar"),
            (680., Some(150.), "en-XA 680px min sidebar"),
        ] {
            view.update(cx, |view, cx| {
                view.navigation_width.restore(nav_width);
                cx.notify();
            });
            cx.simulate_resize(size(px(width), px(780.)));
            crate::i18n::leak_tests::draw(cx);
            assert_scope_filter_grid(cx, label);
        }
    });
}

#[gpui::test]
fn wide_segmented_chat_rows_stack_controls_below_full_width_descriptions(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(skill_fixture);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.config.features.acp_chats = true;
            view.select_section(Section::Chat, window, cx);
        });
    });
    for (width, label) in [(960., "960px"), (680., "680px")] {
        cx.simulate_resize(size(px(width), px(1400.)));
        cx.update(|window, cx| crate::sidebar::layout_tests::full_draw(window, cx).clear(cx));
        assert_stacked_chat_rows(cx, label);
    }
}

#[test]
fn wide_segmented_chat_rows_wrap_inside_card_under_en_xa() {
    crate::i18n::leak_tests::under_en_xa("Settings en-XA chat segmented rows", |cx, _| {
        let (view, cx) = cx.add_window_view(skill_fixture);
        cx.update(|window, cx| {
            view.update(cx, |view, cx| {
                view.config.features.acp_chats = true;
                view.select_section(Section::Chat, window, cx);
            });
        });
        for (width, label) in [(960., "en-XA 960px"), (680., "en-XA 680px")] {
            cx.simulate_resize(size(px(width), px(1600.)));
            crate::i18n::leak_tests::draw(cx);
            assert_stacked_chat_rows(cx, label);
        }
    });
}

#[gpui::test]
fn modified_reports_individual_padding_sides_and_changed_shared_settings(cx: &mut TestAppContext) {
    use crate::config::Sides;
    let (view, cx) = cx.add_window_view(skill_fixture);
    view.update(cx, |view, _| {
        let default_x = Config::default().terminal_padding.x;
        view.config.terminal_padding.x =
            Sides::new(default_x.start() + 4., default_x.end()).unwrap();
        assert!(view.is_modified("theme-padding-left"));
        assert!(!view.is_modified("theme-padding-right"));
        assert!(!view.is_modified("theme-padding-top"));
        assert!(!view.is_modified("theme-padding-bottom"));

        let shared = herdr_settings::Settings::parse_text(
            "[ui]\ncopy_on_select = false\ntab_bar_position = \"bottom\"\nhide_tab_bar_when_single_tab = true\n[ui.sound]\nenabled = false\n[ui.toast]\ndelivery = \"system\"\n[experimental]\npane_history = true\n",
        )
        .unwrap();
        view.shared = Some(shared);
        for id in [
            "general-copy-on-select",
            "tabs-position",
            "tabs-hide-single",
            "tabs-pane-history",
            "notif-delivery",
            "notif-sound",
        ] {
            assert!(view.is_modified(id), "{id} should be marked modified");
        }
    });
}

#[gpui::test]
fn blocked_navigation_leaves_back_and_forward_history_unchanged(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(skill_fixture);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.select_section(Section::Sidebar, window, cx);
            view.select_section(Section::Tabs, window, cx);
            view.go_back(window, cx);
            assert_eq!(view.section, Section::Sidebar);
            assert_eq!(view.nav_back, vec![Section::General]);
            assert_eq!(view.nav_forward, vec![Section::Tabs]);

            // An open hex edit while busy blocks navigation; history must not mutate.
            view.begin_hex_edit("local", window, cx);
            view.saving = true;

            view.go_back(window, cx);
            assert_eq!(view.section, Section::Sidebar);
            assert_eq!(view.nav_back, vec![Section::General]);
            assert_eq!(view.nav_forward, vec![Section::Tabs]);

            view.go_forward(window, cx);
            assert_eq!(view.section, Section::Sidebar);
            assert_eq!(view.nav_back, vec![Section::General]);
            assert_eq!(view.nav_forward, vec![Section::Tabs]);

            view.select_section(Section::Fonts, window, cx);
            assert_eq!(view.section, Section::Sidebar);
            assert_eq!(view.nav_back, vec![Section::General]);
            assert_eq!(view.nav_forward, vec![Section::Tabs]);
        });
    });
}
