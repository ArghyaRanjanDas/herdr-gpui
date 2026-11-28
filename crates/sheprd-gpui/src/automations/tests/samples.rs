//! The Samples tab drawn headless from fixture reads.
use super::*;
use crate::sidebar::layout_tests::SidebarFixture;
use gpui::{AppContext as _, Entity, Modifiers, VisualTestContext, px, size};

fn click(cx: &mut VisualTestContext, selector: &'static str) {
    let bounds = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("no {selector}"));
    cx.simulate_click(bounds.center(), Modifiers::default());
    section::draw(cx);
}

#[gpui::test]
fn samples_tab_lists_built_in_samples_and_toggles_script_preview(cx: &mut gpui::TestAppContext) {
    let (view, cx) = section::window(cx);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.automations.install_for_test(
                wanted(Machine::Local, "This computer"),
                Read::Ready(Arc::new(status())),
            );
            view.show_activity_panel(ActivityPanel::Automations, window, cx);
        });
    });
    section::draw(cx);

    click(cx, "automations-mode-samples");
    assert!(cx.debug_bounds("automations-samples").is_some());
    assert!(cx.debug_bounds("automations-sample-repo-0").is_some());
    for sample in sheprd_automation::samples::ALL {
        assert!(
            cx.debug_bounds(sample.id).is_some(),
            "missing sample card {}",
            sample.id
        );
    }
    assert!(cx.debug_bounds("automations-sample-add-0").is_some());
    assert!(cx.debug_bounds("automations-sample-source").is_none());

    click(cx, "automations-sample-toggle-0");
    assert!(cx.debug_bounds("automations-sample-source").is_some());
    click(cx, "automations-sample-toggle-0");
    assert!(cx.debug_bounds("automations-sample-source").is_none());
}

#[gpui::test]
fn already_installed_sample_shows_added_chip(cx: &mut gpui::TestAppContext) {
    let (fixture, cx) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| {
            let mut view = crate::sidebar::layout_tests::fixture_window(window, cx);
            view.config.sidebar_style.activity_bar = true;
            view
        });
        cx.observe(&view, |_, _, cx| cx.notify()).detach();
        SidebarFixture(view)
    });
    cx.simulate_resize(size(px(1100.), px(800.)));
    let view: Entity<SheprdWindow> = cx.update(|_, cx| fixture.read(cx).0.clone());

    let mut installed = status();
    installed
        .scripts
        .push(script("pr-greptile-five", ScriptState::AwaitingApproval));
    installed
        .scripts
        .push(script("pr-fix-ci", ScriptState::Active));
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.automations.install_for_test(
                wanted(Machine::Local, "This computer"),
                Read::Ready(Arc::new(installed)),
            );
            view.show_activity_panel(ActivityPanel::Automations, window, cx);
            view.automations.mode = super::super::Mode::Samples;
        });
    });
    section::draw(cx);

    // Unapproved installed sample offers direct Review & approve; active one shows Added.
    assert!(cx.debug_bounds("automations-sample-review-0").is_some());
    assert!(cx.debug_bounds("automations-sample-add-0").is_none());
    assert!(cx.debug_bounds("automations-sample-added-1").is_some());
    assert!(cx.debug_bounds("automations-sample-add-1").is_none());
    assert!(cx.debug_bounds("automations-sample-add-2").is_some());
}
