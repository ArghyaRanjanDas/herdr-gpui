//! The macOS-style sidebar lists every consolidated pane below the search box
//! and scope filter pills, with valid icons for every pane and section.
use super::*;
use gpui::{px, size};

// Debug selectors are `&'static str`; a handful of test names may leak.
fn leak(name: String) -> &'static str {
    Box::leak(name.into_boxed_str())
}

#[gpui::test]
fn navigation_lists_every_pane_below_search_and_filters(cx: &mut TestAppContext) {
    let main = cx.add_window(crate::sidebar::layout_tests::fixture_window);
    let weak = cx.update(|cx| main.update(cx, |_, _, cx| cx.weak_entity()).unwrap());
    let (_view, cx) = cx.add_window_view(|window, cx| {
        let view = SettingsWindow::new(weak, cx);
        window.focus(&view.focus, cx);
        view
    });
    cx.simulate_resize(size(px(1200.), px(900.)));
    cx.update(|window, cx| crate::sidebar::layout_tests::full_draw(window, cx).clear(cx));
    let search = cx.debug_bounds("settings-nav-search").unwrap();
    let filters = cx.debug_bounds("settings-search-filters").unwrap();
    assert!(filters.top() >= search.bottom());
    let mut last_bottom = filters.bottom();
    for &pane in Pane::ALL {
        let row = cx
            .debug_bounds(leak(pane.selector()))
            .unwrap_or_else(|| panic!("missing pane {pane:?}"));
        assert!(row.top() >= last_bottom, "{pane:?} below the previous row");
        last_bottom = row.bottom();
    }
    assert!(
        cx.debug_bounds("settings-footer-save").is_none(),
        "no pending drafts, no Save now"
    );
}

#[test]
fn every_section_icon_loads_through_the_registry() {
    use gpui::AssetSource;
    for pane in Pane::ALL {
        let loaded = crate::icons::Icons.load(pane.icon());
        assert!(
            matches!(loaded, Ok(Some(_))),
            "{pane:?} icon {} is not in the registry",
            pane.icon()
        );
    }
    for section in Section::ALL {
        let loaded = crate::icons::Icons.load(section.icon());
        assert!(
            matches!(loaded, Ok(Some(_))),
            "{section:?} icon {} is not in the registry",
            section.icon()
        );
    }
}
