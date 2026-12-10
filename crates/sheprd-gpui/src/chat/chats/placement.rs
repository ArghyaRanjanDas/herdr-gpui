//! Where a chat's list stands after its rows change: on the entry the
//! person was reading, on a requested history page, or at the end.

use super::ChatPane;
use gpui::{ListOffset, px};
use sheprd_chat_protocol::{EntryId, HistoryRequest};

impl ChatPane {
    /// The entry at the top of the list and how far into it, while the
    /// person reads above the end; `None` while the list follows the end.
    pub(super) fn reading_anchor(&self) -> Option<(Option<EntryId>, ListOffset)> {
        let top = self.list.logical_scroll_top();
        self.glide
            .stopped()
            .then(|| (self.list_keys.get(top.item_ix).map(|key| key.0), top))
    }

    /// Keeps the entry from [`Self::reading_anchor`] in place after rows
    /// were spliced in or out, or shows the first row when it went away.
    pub(super) fn keep_reading(
        &mut self,
        anchor: Option<(Option<EntryId>, ListOffset)>,
        keys: &[(EntryId, u64)],
    ) {
        let Some((anchor, top)) = anchor else {
            return;
        };
        let item_ix = anchor.and_then(|id| keys.iter().position(|key| key.0 == id));
        self.list.scroll_to(ListOffset {
            item_ix: item_ix.unwrap_or(0),
            offset_in_item: item_ix.map_or(px(0.), |_| top.offset_in_item),
        });
        self.glide.pause();
    }

    /// Starts the list over for `keys`: at its end, unless the user left it
    /// above the end and the entry they were reading is still there, as it
    /// is when a reconnect sends the same transcript again.
    pub(super) fn restart_list(&mut self, keys: &[(EntryId, u64)]) {
        let tail_changed = self.session.take_tail_changed();
        let top = self.list.logical_scroll_top();
        // A live update may already be queued when a history read is sent.
        // Keep its placement until the requested kind of snapshot arrives.
        let live = self
            .session
            .transcript()
            .history
            .as_ref()
            .map(|page| page.is_live);
        let arrived = match self.history_move {
            Some(HistoryRequest::Latest) => live == Some(true),
            Some(_) => live == Some(false),
            None => false,
        };
        let navigation = arrived.then(|| self.history_move.take()).flatten();
        let latest = matches!(navigation, Some(HistoryRequest::Latest));
        let reading = !latest && (self.glide.stopped() || navigation.is_some());
        let place = reading
            .then(|| self.list_keys.get(top.item_ix))
            .flatten()
            .and_then(|(reading, _)| keys.iter().position(|(id, _)| id == reading));
        self.list.reset(keys.len());
        match place {
            Some(item_ix) => {
                self.list.scroll_to(ListOffset { item_ix, ..top });
                self.glide.pause();
                if tail_changed
                    || self.list_keys.last().map(|key| key.0) != keys.last().map(|key| key.0)
                {
                    self.glide.note_output();
                }
            }
            None if reading => {
                let older = matches!(navigation, Some(HistoryRequest::Older { .. }));
                self.list.scroll_to(ListOffset {
                    item_ix: if older { keys.len() } else { 0 },
                    offset_in_item: px(0.),
                });
                self.glide.pause();
            }
            None => self.glide.reset(&self.list),
        }
    }
}
