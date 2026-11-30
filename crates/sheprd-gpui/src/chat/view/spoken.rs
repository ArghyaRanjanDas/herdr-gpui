//! A prompt the person said aloud in voice mode, here or on the phone:
//! its row carries a small "Spoken" mark under the words, so the chat
//! shows which answers were read aloud.

use super::*;
use sheprd_chat_protocol::{Entry, EntryKind, note_is_spoken};

impl SheprdWindow {
    /// `row`, a prompt's row, with the mark under it when it was spoken.
    pub(super) fn with_chat_spoken(&self, entry: &Entry, row: AnyElement) -> AnyElement {
        let EntryKind::User {
            note: Some(note), ..
        } = &entry.kind
        else {
            return row;
        };
        if !note_is_spoken(note) {
            return row;
        }
        let theme = &self.theme;
        let id = entry.id.0;
        // Under the prompt: at the right where the person's words are in
        // bubbles on the right, else at the column's start.
        let right = matches!(
            self.config.chat.layout,
            crate::config::ChatLayoutMode::Bubbles | crate::config::ChatLayoutMode::IMessage
        );
        let line = div()
            .debug_selector(move || format!("chat-spoken-{id}"))
            .px(px(16.))
            .pb(px(6.))
            .flex()
            .when(right, |line| line.justify_end())
            .items_center()
            .gap(px(4.))
            .text_size(self.chat_small_text())
            .text_color(rgb(theme.subtext()))
            .child(
                svg()
                    .path("icons/waveform.svg")
                    .size(px(11.))
                    .text_color(rgb(theme.subtext())),
            )
            .child(fl!("chat-voice-spoken"));
        div()
            .w_full()
            .flex()
            .flex_col()
            .child(row)
            .child(self.chat_column(line))
            .into_any_element()
    }
}
