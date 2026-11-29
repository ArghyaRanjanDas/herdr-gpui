use super::*;

#[gpui::test]
fn host_colors_and_selection_strength_refresh_the_hosted_rows(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(crate::sidebar::layout_tests::fixture_window);
    view.update(cx, |view, cx| {
        view.endpoints
            .push(crate::sidebar::layout_tests::fixture_remote());
        let label = view.endpoints[view.selected_endpoint].label.clone();
        let before = view.hosted_stamp();
        view.config.sidebar_style.hosts.insert(label, 0xff356f);
        assert!(view.hosted_stamp() != before);
        let device = &view.hosted_state(cx).main["devices"][0];
        assert_eq!(device["wash"], "#ff356f1a");
        assert_eq!(device["opacity"], 1.);

        let before = view.hosted_stamp();
        view.config.sidebar_style.select = crate::config::SelectMode::GroupDim;
        assert!(view.hosted_stamp() != before);
        assert_eq!(
            view.hosted_state(cx).main["devices"][0]["wash"],
            "#ff356f38"
        );
        view.endpoints[1].enabled = false;
        let device = &view.hosted_state(cx).main["devices"][0];
        assert!(device["wash"].is_null());
        assert_eq!(device["opacity"], 1.);
        view.endpoints[1].enabled = true;
        view.device_filter = crate::menu::DeviceScope::only("local");
        assert!(view.hosted_state(cx).main["devices"][0]["wash"].is_null());
        view.device_filter = crate::menu::DeviceScope::All;
        assert_eq!(
            view.hosted_state(cx).main["devices"][0]["wash"],
            "#ff356f38"
        );
    });
}
