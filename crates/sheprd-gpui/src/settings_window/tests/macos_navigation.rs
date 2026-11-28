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
