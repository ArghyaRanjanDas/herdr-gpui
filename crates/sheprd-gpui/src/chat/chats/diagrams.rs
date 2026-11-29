//! Chats prepared again when diagram drawing is switched on or off.

use super::Chats;
use crate::chat::page::PageKey;

impl Chats {
    /// Prepares every pane's messages again, with or without their diagrams,
    /// once `[features] chat_diagrams` changed; a new pane takes it before
    /// its first messages arrive. Says whether any pane changed.
    ///
    /// A diagram's source joins the Markdown around it, or leaves it, so a
    /// message's later parts are numbered anew: the pages live in messages
    /// close, and the choices kept by part are forgotten, rather than stay
    /// with whatever part now has their number.
    pub(crate) fn rediagram(&mut self, diagrams: bool) -> bool {
        let mut changed = false;
        for pane in &mut self.panes {
            if !pane.prepared.set_diagrams(diagrams) {
                continue;
            }
            // A tool call's page is not numbered by part, so it stays.
            let (tool, message): (Vec<_>, Vec<_>) = std::mem::take(&mut pane.pages)
                .into_iter()
                .partition(|page| page.key.part == PageKey::TOOL);
            pane.pages = tool;
            #[cfg(any(target_os = "macos", windows))]
            self.closed_pages
                .extend(message.into_iter().map(|page| page.id));
            #[cfg(not(any(target_os = "macos", windows)))]
            drop(message);
            pane.code.forget_parts();
            pane.refresh_text();
            pane.list.remeasure();
            changed = true;
        }
        changed
    }
}
