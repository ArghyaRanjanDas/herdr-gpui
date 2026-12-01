//! Settings > Chat > Agents: a switch per agent narrows which installed
//! agents chats offer, and the last one on stays on.
use super::*;
use crate::config::{ChatAgents, preferences::Preference};
use gpui::{px, size};
use sheprd_chat_protocol::Agent;
use std::sync::{Arc, Mutex};

#[gpui::test]
fn each_agent_switch_saves_the_narrowed_list_and_the_last_stays_on(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(skill_fixture);
    let edits = Arc::new(Mutex::new(Vec::new()));
    view.update(cx, |view, _| {
        let captured = edits.clone();
        view.controls.preference_io = Some(controls::preferences::PreferenceIo::recording(
            move |edit| captured.lock().unwrap().push(edit),
        ));
        view.config.features.acp_chats = true;
        view.section = Section::Chat;
    });
    cx.simulate_resize(size(px(960.), px(4000.)));
    let click = |cx: &mut VisualTestContext, selector: &'static str| {
        cx.update(|window, cx| crate::sidebar::layout_tests::full_draw(window, cx).clear(cx));
        let point = cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector}"))
            .center();
        cx.simulate_click(point, Default::default());
        cx.run_until_parked();
    };
    click(cx, "chat-agents-codex-toggle");
    assert_eq!(
        edits.lock().unwrap().last(),
        Some(&Preference::ChatAgents(
            ChatAgents::All.toggled(Agent::Codex)
        ))
    );

    // With only Pi left, its switch does nothing.
    let count = edits.lock().unwrap().len();
    view.update(cx, |view, cx| {
        view.config.chat.agents = ChatAgents::only(&[Agent::Pi]);
        cx.notify();
    });
    click(cx, "chat-agents-pi-toggle");
    assert_eq!(edits.lock().unwrap().len(), count);
    click(cx, "chat-agents-claude-toggle");
    assert_eq!(
        edits.lock().unwrap().last(),
        Some(&Preference::ChatAgents(ChatAgents::only(&[
            Agent::Claude,
            Agent::Pi
        ])))
    );
}
