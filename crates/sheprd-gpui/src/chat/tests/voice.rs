//! Voice mode over a chat: the composer's waveform opens it over the chat,
//! it says when no provider writes down what is said, it holds the
//! keyboard, and Escape or the end button closes it. Prompts said aloud
//! are marked in the chat. The microphone and the providers are not used.

use super::{
    overlay::{attach_with, open, poll},
    *,
};
use gpui::{Modifiers, TestAppContext};
use sheprd_client::ConnectTarget;

const SPOKEN: &str = "<sheprd device=\"desktop\" paths=\"here\" spoken=\"yes\" sum=\"0\">\nThe person said this aloud.\n</sheprd>";

fn prompt(id: u64, text: &str, note: Option<&str>) -> Entry {
    Entry {
        id: EntryId(id),
        kind: EntryKind::User {
            guest: None,
            text: text.into(),
            files: 0,
            note: note.map(str::to_owned),
        },
    }
}

fn idle(entries: Vec<Entry>) -> ServerMessage {
    let mut transcript = Transcript::new("Claude");
    transcript.status = Status::Idle;
    transcript.entries = entries;
    ServerMessage::Snapshot {
        cursor: cursor(1, 0),
        transcript: Box::new(transcript),
    }
}

fn pane_id(view: &gpui::Entity<crate::SheprdWindow>, cx: &mut gpui::VisualTestContext) -> String {
    view.read_with(cx, |view, _| {
        view.chats.panes().next().unwrap().target.pane_id.clone()
    })
}

fn composer_text(
    view: &gpui::Entity<crate::SheprdWindow>,
    cx: &mut gpui::VisualTestContext,
) -> String {
    view.read_with(cx, |view, cx| {
        let pane = view.chats.panes().next().unwrap();
        pane.composer.as_ref().unwrap().read(cx).text().to_owned()
    })
}

/// Opens voice mode with the composer's button and finds no provider.
fn open_voice(
    view: &gpui::Entity<crate::SheprdWindow>,
    program: &Program,
    cx: &mut gpui::VisualTestContext,
) {
    let button = cx.debug_bounds("chat-voice").unwrap();
    cx.simulate_click(button.center(), Modifiers::default());
    let pane = pane_id(view, cx);
    view.update(cx, |view, cx| view.find_no_chat_voice_provider(&pane, cx));
    poll(view, program, cx);
}

fn close(
    view: &gpui::Entity<crate::SheprdWindow>,
    program: &Program,
    cx: &mut gpui::VisualTestContext,
) {
    cx.executor().advance_clock(crate::motion::LEAVE * 2);
    cx.run_until_parked();
    poll(view, program, cx);
}

#[gpui::test]
fn the_waveform_opens_voice_mode_over_the_chat_and_escape_ends_it(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let _stream = attach_with(&view, &program, idle(Vec::new()), cx);
    poll(&view, &program, cx);
    // Beside the send button.
    let button = cx.debug_bounds("chat-voice").unwrap();
    let send = cx.debug_bounds("chat-send").unwrap();
    assert!((button.center().y - send.center().y).abs() < gpui::px(2.));
    assert!(button.origin.x < send.origin.x);

    open_voice(&view, &program, cx);
    let chat = cx.debug_bounds("chat-view").unwrap();
    // It covers the chat pane, not the window.
    let voice = cx.debug_bounds("chat-voice").unwrap();
    assert_eq!(voice, chat);
    assert!(cx.debug_bounds("chat-voice-clock").is_some());
    // Without a provider it asks for one and offers Settings > Voice.
    assert!(cx.debug_bounds("chat-voice-settings").is_some());
    for control in ["chat-voice-mute", "chat-voice-captions", "chat-voice-end"] {
        assert!(cx.debug_bounds(control).is_some(), "{control}");
    }
    assert!(cx.debug_bounds("chat-voice-send").is_none());

    // Typing never reaches the composer behind it.
    cx.simulate_input("hidden");
    cx.simulate_keystrokes("enter");
    poll(&view, &program, cx);
    assert_eq!(composer_text(&view, cx), "");

    cx.simulate_keystrokes("escape");
    close(&view, &program, cx);
    assert!(cx.debug_bounds("chat-voice-clock").is_none());
    let pane = pane_id(&view, cx);
    assert!(!view.read_with(cx, |view, _| view.chat_voice_open(&pane)));
    // The keyboard is back on the composer.
    cx.simulate_input("back");
    assert_eq!(composer_text(&view, cx), "back");
}

#[gpui::test]
fn the_end_button_and_the_terminal_end_voice_mode(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let _stream = attach_with(&view, &program, idle(Vec::new()), cx);
    poll(&view, &program, cx);
    open_voice(&view, &program, cx);
    let end = cx.debug_bounds("chat-voice-end").unwrap();
    cx.simulate_click(end.center(), Modifiers::default());
    close(&view, &program, cx);
    assert!(cx.debug_bounds("chat-voice-clock").is_none());

    // Turning the pane back to its terminal ends it too.
    open_voice(&view, &program, cx);
    assert!(cx.debug_bounds("chat-voice-clock").is_some());
    let pane = pane_id(&view, cx);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| view.set_chat_raw(&pane, true, window, cx));
    });
    poll(&view, &program, cx);
    assert!(!view.read_with(cx, |view, _| view.chat_voice_open(&pane)));
}

#[gpui::test]
fn prompts_said_aloud_are_marked_spoken(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let _stream = attach_with(
        &view,
        &program,
        idle(vec![
            prompt(1, "Did CI pass?", Some(SPOKEN)),
            agent(2, "Almost."),
            prompt(
                3,
                "typed",
                Some("<sheprd device=\"desktop\" sum=\"0\">\n</sheprd>"),
            ),
            prompt(4, "plain", None),
        ]),
        cx,
    );
    wait_until(|| {
        cx.run_until_parked();
        poll(&view, &program, cx);
        cx.debug_bounds("chat-spoken-1").is_some()
    });
    assert!(cx.debug_bounds("chat-spoken-3").is_none());
    assert!(cx.debug_bounds("chat-spoken-4").is_none());
}
