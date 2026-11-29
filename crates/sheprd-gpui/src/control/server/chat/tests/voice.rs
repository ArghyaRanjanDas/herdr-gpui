use super::*;
use crate::control::protocol::app::Switch;

fn voice(switch: Switch, pane: Option<&str>) -> ChatOp {
    ChatOp::Voice {
        switch,
        pane: pane.map(str::to_owned),
    }
}

#[gpui::test]
fn voice_mode_needs_a_window(cx: &mut gpui::TestAppContext) {
    cx.update(|cx| {
        assert_eq!(
            code(&serve(call(voice(Switch::On, Some("w1:p1"))), cx)),
            Some(ErrorCode::NoWindow)
        );
    });
}

#[gpui::test]
fn voice_mode_opens_only_over_a_chat(cx: &mut gpui::TestAppContext) {
    let (view, cx) = cx.add_window_view(fixture_window);
    cx.cx.update(|cx| {
        for switch in [Switch::On, Switch::Off, Switch::Toggle] {
            assert_eq!(
                code(&serve(call(voice(switch, Some("w1:p1"))), cx)),
                Some(ErrorCode::NotFound),
                "{switch:?}"
            );
        }
    });
    // With no pane named, focused, or calling, there is none to open over.
    view.update(cx, |view, _| view.live.snapshot = None);
    cx.cx.update(|cx| {
        assert_eq!(
            code(&serve(call(voice(Switch::On, None)), cx)),
            Some(ErrorCode::InvalidRequest)
        );
    });
}
