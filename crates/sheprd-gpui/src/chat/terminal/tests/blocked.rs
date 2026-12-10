use super::*;

#[core::prelude::v1::test]
fn automatic_questions_keep_half_the_conversation_but_expose_the_real_caret() {
    let auto = layout(RECT, InputSize::Auto, true, None, VIEWPORT);
    assert_eq!(auto.input.height, 20);
    assert_eq!(auto.conversation.height, 19);
    assert_eq!(auto.state, InputState::Blocked);
    let cursor = CursorState {
        x: 6,
        y: 7,
        visible: true,
        shape: Default::default(),
    };
    let dialog = layout(RECT, InputSize::Auto, true, Some(&cursor), VIEWPORT);
    assert_eq!(dialog.input.y, 6);
    assert!(dialog.input.y <= cursor.y);
    for size in [InputSize::Compact, InputSize::Expanded, InputSize::Rows(12)] {
        assert_eq!(
            layout(RECT, size, true, None, VIEWPORT).input,
            layout(RECT, size, false, None, VIEWPORT).input
        );
    }
}
