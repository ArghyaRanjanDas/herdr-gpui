use super::*;
use crate::{connection::ConnectionBridge, terminal::InputTarget};
use gpui::TestAppContext;
use sheprd_client::protocol::{ClientKeyCode, ClientPaneInputEvent};

#[gpui::test]
fn voice_function_keys_leave_the_reader_once_and_typing_stays_owned(cx: &mut TestAppContext) {
    let (view, mut peer, _program, _stream, cx) = terminal_input::observed(cx);
    view.update(cx, |view, _| {
        let pane_keys = [
            ("f8".into(), "text:unintended prompt".into()),
            ("f9".into(), "text:another unintended prompt".into()),
        ]
        .into_iter()
        .collect();
        view.config.keybindings = crate::keymap::Keymap::with_overrides(
            &Default::default(),
            &pane_keys,
            &crate::keymap::DaemonKeys::default(),
        )
        .unwrap();
    });
    for number in [8, 9] {
        cx.update(|window, cx| {
            view.update(cx, |view, cx| {
                let pane = view.chats.pane_mut("w1:p1").unwrap();
                let focus = pane
                    .text_focus
                    .get_or_insert_with(|| cx.focus_handle())
                    .clone();
                window.focus(&focus, cx);
            });
            crate::sidebar::layout_tests::full_draw(window, cx).clear(cx);
        });
        cx.simulate_keystrokes(&format!("f{number}"));
        assert!(matches!(terminal_input::next_input(&mut peer).as_slice(),
            [ClientPaneInputEvent::Key { code: ClientKeyCode::F(actual), .. }] if *actual == number));
    }
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            let focus = view
                .chats
                .pane("w1:p1")
                .unwrap()
                .text_focus
                .clone()
                .unwrap();
            window.focus(&focus, cx);
        });
        crate::sidebar::layout_tests::full_draw(window, cx).clear(cx);
    });
    cx.simulate_keystrokes("f7 shift-f8 x");
    // A sentinel proves no duplicate key is waiting behind the forwarded one.
    view.read_with(cx, |view, _| {
        ConnectionBridge::send_input(
            view.endpoints[0].connection.handle.as_ref().unwrap(),
            &view.live.snapshot.as_ref().unwrap().boot_id,
            &InputTarget::Pane("w1:p1".into()),
            ClientPaneInputEvent::TextCommit("sentinel".into()),
        )
        .unwrap();
    });
    assert_eq!(
        terminal_input::next_input(&mut peer),
        [ClientPaneInputEvent::TextCommit("sentinel".into())]
    );
    view.update(cx, |view, _| {
        assert!(
            view.chats
                .pane_mut("w1:p1")
                .unwrap()
                .session
                .resend()
                .is_empty()
        )
    });
}
