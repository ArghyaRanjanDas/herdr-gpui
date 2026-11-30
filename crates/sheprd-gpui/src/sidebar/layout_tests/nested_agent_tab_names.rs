use super::*;
use crate::{
    browser::{Location, Store},
    config::AgentsPlacement,
    core_terminals::panes::Panes,
};
use sheprd_backend::TerminalId;
use std::path::Path;

fn labels(cx: &mut gpui::VisualTestContext) -> Vec<String> {
    cx.update(|window, cx| {
        cx.default_global::<TextProbes>().0.clear();
        full_draw(window, cx).clear(cx);
        cx.global::<TextProbes>().0.keys().cloned().collect()
    })
}

#[gpui::test]
fn nested_agent_tab_names_keep_split_pane_captions(cx: &mut gpui::TestAppContext) {
    let (fixture, cx) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| {
            let mut view = fixture_window(window, cx);
            let mut listing = snapshot(1);
            listing.tabs[0].label = "Release review".into();
            listing.tabs[0].custom_label = true;
            listing.agents[0].title = Some("Checks".into());
            listing.agents[1].workspace_id = "w0".into();
            listing.agents[1].tab_id = "t0".into();
            listing.agents[1].title = Some("Changes".into());
            view.live.snapshot = Some(Arc::new(listing));
            view.config.show_agents = true;
            view.config.agents_placement = AgentsPlacement::Nested;
            view.sidebar_width = Some(350.);
            view
        });
        cx.observe(&view, |_, _, cx| cx.notify()).detach();
        SidebarFixture(view)
    });
    let view = cx.update(|_, cx| fixture.read(cx).0.clone());
    cx.simulate_resize(size(px(900.), px(800.)));

    let before = labels(cx);
    assert!(before.iter().any(|text| text.contains("Checks")));
    assert!(before.iter().all(|text| !text.contains("Release review")));

    view.update(cx, |view, cx| {
        view.config.sidebar_style.show_agent_tab_names = true;
        cx.notify();
    });
    let after = labels(cx);
    for caption in ["Release review", "Checks", "Changes"] {
        assert!(after.iter().any(|text| text.contains(caption)), "{after:?}");
    }
    assert!(after.iter().all(|text| text != "Claude Code"));

    view.update(cx, |view, cx| {
        let listing = Arc::make_mut(view.live.snapshot.as_mut().unwrap());
        listing.tabs[0].label = "Renamed tab".into();
        cx.notify();
    });
    let renamed = labels(cx);
    assert!(renamed.iter().any(|text| text == "Renamed tab"));
    assert!(renamed.iter().all(|text| !text.contains("Release review")));
}

#[gpui::test]
fn nested_agent_tab_names_use_agent_title_for_an_unnamed_tab(cx: &mut gpui::TestAppContext) {
    let (_, cx) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| {
            let mut view = fixture_window(window, cx);
            let mut listing = snapshot(1);
            listing.agents.truncate(1);
            listing.agents[0].terminal_title_stripped = Some("Investigate tests".into());
            view.live.snapshot = Some(Arc::new(listing));
            view.config.show_agents = true;
            view.config.agents_placement = AgentsPlacement::Nested;
            view.config.sidebar_style.show_agent_tab_names = true;
            view.config.tab_labels.agent_title = true;
            view.sidebar_width = Some(350.);
            view
        });
        SidebarFixture(view)
    });
    cx.simulate_resize(size(px(900.), px(800.)));
    let painted = labels(cx);
    assert!(
        painted
            .iter()
            .any(|text| text.contains("Investigate tests")),
        "{painted:?}"
    );
}

#[gpui::test]
fn nested_agent_tab_names_use_the_core_tab_label(cx: &mut gpui::TestAppContext) {
    let (fixture, cx) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| {
            let mut view = fixture_window(window, cx);
            view.config.show_agents = true;
            view.config.agents_placement = AgentsPlacement::Nested;
            view.config.sidebar_style.show_agent_tab_names = true;
            view.sidebar_width = Some(350.);
            view.live.snapshot = Some(Arc::new(snapshot(1)));
            view
        });
        cx.observe(&view, |_, _, cx| cx.notify()).detach();
        SidebarFixture(view)
    });
    let view = cx.update(|_, cx| fixture.read(cx).0.clone());
    let location = Location::core_terminal(Panes::single(TerminalId::new("t1").unwrap()), false);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            let workspace = view
                .open_kept_workspace(None, Path::new("/src/api"), location, window, cx)
                .unwrap();
            let scope = crate::browser::scope(&view.endpoints[0]);
            let tab = cx
                .global::<Store>()
                .in_workspace(&scope, &workspace)
                .next()
                .unwrap()
                .id;
            assert!(
                cx.global_mut::<Store>()
                    .visited(tab, None, Some("Core review"))
            );
            view.set_core_session_for_test(core_agents::session(
                &workspace,
                &tab.number().to_string(),
            ));
            cx.notify();
        });
    });
    cx.simulate_resize(size(px(900.), px(800.)));
    let painted = labels(cx);
    assert!(
        painted.iter().any(|text| text.contains("Core review")),
        "{painted:?}"
    );
}
