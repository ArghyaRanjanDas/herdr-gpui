//! The inspector beside the list and the board, as a user clicks through.

use super::page::{bounds, click, draw, fixture, row, window};
use crate::{
    overview::{State, selection::Pick},
    sidebar::{ActivityPanel, layout_tests::fixture_remote},
    state::ConnectionStatus,
};
use gpui::{Modifiers, VisualTestContext, px, size};
use sheprd_client::protocol::AgentStatus;
use std::sync::Arc;

#[gpui::test]
fn a_clicked_row_shows_in_the_inspector_in_place_of_the_host_column(cx: &mut gpui::TestAppContext) {
    let (view, cx) = fixture(cx);
    assert!(cx.debug_bounds("overview-hosts").is_some());
    assert!(cx.debug_bounds("overview-inspector").is_none());
    let working = row(&view, cx, State::Working);
    click(cx, format!("overview-row-{working}"));
    let inspector = cx.debug_bounds("overview-inspector").unwrap();
    assert!(cx.debug_bounds("overview-hosts").is_none());
    assert!(inspector.left() >= cx.debug_bounds("overview-list").unwrap().right());
    // It names the row and says where it runs, and offers its actions.
    assert!(cx.debug_bounds("overview-inspector-title").is_some());
    assert!(cx.debug_bounds("overview-inspector-where").is_some());
    assert!(cx.debug_bounds("overview-inspector-doing").is_some());
    assert!(cx.debug_bounds("overview-inspector-snooze").is_some());
    // A working agent asks nothing, and takes a reply all the same.
    assert!(cx.debug_bounds("overview-inspector-asks").is_none());
    assert!(cx.debug_bounds("overview-inspector-reply").is_some());

    click(cx, "overview-inspector-close");
    assert!(cx.debug_bounds("overview-inspector").is_none());
    assert!(cx.debug_bounds("overview-hosts").is_some());
}

#[gpui::test]
fn the_inspector_settles_its_row_and_snoozes_it(cx: &mut gpui::TestAppContext) {
    let (view, cx) = fixture(cx);
    let blocked = row(&view, cx, State::Blocked);
    click(cx, format!("overview-row-{blocked}"));
    click(cx, "overview-inspector-snooze");
    assert!(cx.debug_bounds("overview-snooze-menu").is_some());
    click(cx, "overview-inspector-snooze");
    assert!(cx.debug_bounds("overview-snooze-menu").is_none());

    click(cx, "overview-inspector-settle");
    assert!(bounds(cx, format!("overview-row-{blocked}")).is_none());
    // Settled, it stays inspected, and offers to come back.
    assert!(cx.debug_bounds("overview-inspector").is_some());
    click(cx, "overview-restore-inspector");
    assert!(bounds(cx, format!("overview-row-{blocked}")).is_some());
}

#[gpui::test]
fn the_arrow_keys_move_the_inspector_and_escape_closes_it(cx: &mut gpui::TestAppContext) {
    let (view, cx) = fixture(cx);
    let order: Vec<_> = cx.update(|_, cx| {
        view.read(cx)
            .overview_sections(cx)
            .active(false)
            .map(|row| row.key.selector())
            .collect()
    });
    cx.update(|window, cx| {
        view.update(cx, |view, cx| view.focus_activity_section(window, cx));
    });
    let inspected = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let view = view.read(cx);
            let sections = view.overview_sections(cx);
            view.inspected_row(&sections)
                .filter(|_| view.overview.inspector.is_open())
                .map(|(row, _)| row.key.selector())
        })
    };
    cx.simulate_keystrokes("down");
    draw(cx);
    assert_eq!(inspected(cx).as_ref(), order.first());
    cx.simulate_keystrokes("down");
    draw(cx);
    assert_eq!(inspected(cx).as_ref(), order.get(1));
    cx.simulate_keystrokes("up");
    draw(cx);
    assert_eq!(inspected(cx).as_ref(), order.first());
    cx.simulate_keystrokes("escape");
    draw(cx);
    assert_eq!(inspected(cx), None);
    assert!(cx.debug_bounds("overview-inspector").is_none());
}

#[gpui::test]
fn the_board_lists_cards_by_state_and_a_card_opens_the_inspector(cx: &mut gpui::TestAppContext) {
    let (view, cx) = fixture(cx);
    click(cx, "overview-mode-board");
    let (blocked, working) = (
        row(&view, cx, State::Blocked),
        row(&view, cx, State::Working),
    );
    let needs = cx.debug_bounds("overview-board-needs").unwrap();
    let busy = cx.debug_bounds("overview-board-working").unwrap();
    assert!(
        needs.contains(
            &bounds(cx, format!("overview-card-{blocked}"))
                .unwrap()
                .center()
        )
    );
    assert!(
        busy.contains(
            &bounds(cx, format!("overview-card-{working}"))
                .unwrap()
                .center()
        )
    );
    assert!(busy.left() > needs.right());
    assert!(bounds(cx, format!("overview-row-{blocked}")).is_none());

    click(cx, format!("overview-card-{working}"));
    assert!(cx.debug_bounds("overview-inspector").is_some());
    // A Cmd or Ctrl click picks it for the batch bar instead.
    let modifiers = cx.update(|_, cx| Modifiers::secondary_key(cx));
    let card = bounds(cx, format!("overview-card-{blocked}")).unwrap();
    cx.simulate_click(card.center(), modifiers);
    draw(cx);
    assert!(cx.debug_bounds("overview-batch").is_some());

    click(cx, "overview-mode-list");
    assert!(cx.debug_bounds("overview-board").is_none());
    assert!(bounds(cx, format!("overview-row-{blocked}")).is_some());
}

#[gpui::test]
fn a_narrow_window_keeps_the_inspector_beside_a_readable_list(cx: &mut gpui::TestAppContext) {
    let (view, cx) = fixture(cx);
    cx.simulate_resize(size(px(760.), px(700.)));
    draw(cx);
    let blocked = row(&view, cx, State::Blocked);
    click(cx, format!("overview-row-{blocked}"));
    let inspector = cx.debug_bounds("overview-inspector").unwrap();
    let title = bounds(cx, format!("overview-title-{blocked}")).unwrap();
    assert!(title.size.width >= px(140.), "{title:?}");
    assert!(title.right() <= inspector.left());
}

#[gpui::test]
fn a_range_picked_under_a_host_chip_leaves_other_hosts_out(cx: &mut gpui::TestAppContext) {
    let (view, cx) = window(cx);
    // A remote whose finished agent sits between the local blocked and
    // working ones in the page's order.
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            let mut remote = fixture_remote();
            let mut shown = (**view.live.snapshot.as_ref().unwrap()).clone();
            shown
                .agents
                .retain(|agent| agent.agent_status == AgentStatus::Done);
            shown.agents[0].pane_id = "r0".into();
            remote.live.snapshot = Some(Arc::new(shown));
            remote.live.status = ConnectionStatus::Connected;
            view.endpoints.push(remote);
            view.show_activity_panel(ActivityPanel::Overview, window, cx);
            view.poll_overview(cx);
        })
    });
    draw(cx);
    let local = cx.update(|_, cx| view.read(cx).endpoints[0].id.clone());
    click(cx, format!("overview-host-filter-{local}"));
    let (blocked, working) = (
        row(&view, cx, State::Blocked),
        row(&view, cx, State::Working),
    );
    let modifiers = cx.update(|_, cx| Modifiers::secondary_key(cx));
    let at = bounds(cx, format!("overview-row-{blocked}"))
        .unwrap()
        .center();
    cx.simulate_click(at, modifiers);
    let at = bounds(cx, format!("overview-row-{working}"))
        .unwrap()
        .center();
    cx.simulate_click(at, Modifiers::shift());
    draw(cx);
    let remote = Pick::Pane {
        endpoint: "ssh:test".into(),
        pane: "r0".into(),
    };
    cx.update(|_, cx| {
        let picked = &view.read(cx).overview.selection;
        assert!(!picked.contains(&remote), "the hidden host's agent");
        // The local blocked, finished, and working agents.
        assert_eq!(picked.len(), 3);
    });
}

#[gpui::test]
fn an_agent_that_closes_takes_its_inspector_with_it(cx: &mut gpui::TestAppContext) {
    let (view, cx) = fixture(cx);
    let working = row(&view, cx, State::Working);
    click(cx, format!("overview-row-{working}"));
    assert!(cx.debug_bounds("overview-inspector").is_some());
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            let mut shown = (**view.live.snapshot.as_ref().unwrap()).clone();
            shown
                .agents
                .retain(|agent| agent.agent_status != AgentStatus::Working);
            view.live.snapshot = Some(Arc::new(shown));
            view.poll_overview(cx);
        })
    });
    draw(cx);
    assert!(cx.debug_bounds("overview-inspector").is_none());
    assert!(cx.debug_bounds("overview-hosts").is_some());
    assert!(!cx.update(|_, cx| view.read(cx).overview.inspector.is_open()));
}
