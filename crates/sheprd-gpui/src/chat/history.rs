//! Bounded transcript windows. History commands only read the observer; they
//! never become prompts or terminal input.

use super::chats::ChatPane;
use crate::{
    SheprdWindow,
    config::corners,
    i18n::{Localize, fl},
};
use gpui::{prelude::*, *};
use sheprd_chat_protocol::{Command, HistoryRequest};

impl ChatPane {
    pub(super) fn history_browsing(&self) -> bool {
        self.session
            .transcript()
            .history
            .as_ref()
            .is_some_and(|page| !page.is_live)
    }

    pub(crate) fn read_history(&mut self, page: HistoryRequest) -> bool {
        if !self.attached() || self.session.history_pending() {
            return false;
        }
        let Some(current) = &self.session.transcript().history else {
            return false;
        };
        let valid = match &page {
            HistoryRequest::Older { cursor } => current.older.as_ref() == Some(cursor),
            HistoryRequest::Newer { cursor } => current.newer.as_ref() == Some(cursor),
            HistoryRequest::Latest => !current.is_live,
        };
        if !valid {
            return false;
        }
        match self.send(Command::ReadHistory { page }) {
            Ok(()) => {
                if page == HistoryRequest::Latest {
                    self.history_auto = None;
                }
                self.history_move = Some(page);
                self.error = None;
                true
            }
            Err(error) => {
                self.error = Some(error.localize());
                false
            }
        }
    }
}

impl SheprdWindow {
    pub(super) fn read_chat_history(
        &mut self,
        pane_id: &str,
        page: HistoryRequest,
        cx: &mut Context<Self>,
    ) {
        if let Some(pane) = self.chats.pane_mut(pane_id) {
            pane.read_history(page);
        }
        self.redraw_terminal(cx);
        cx.notify();
    }

    /// Only an explicit upward wheel/key at the retained top asks for a page.
    /// The cursor guard prevents a failed request from repeating on every frame.
    pub(super) fn chat_history_up(&mut self, pane_id: &str, cx: &mut Context<Self>) {
        let Some(pane) = self.chats.pane_mut(pane_id) else {
            return;
        };
        let top = pane.list.logical_scroll_top();
        if top.item_ix != 0 || top.offset_in_item > px(0.) || pane.session.history_pending() {
            return;
        }
        let Some(cursor) = pane
            .session
            .transcript()
            .history
            .as_ref()
            .and_then(|page| page.older)
        else {
            return;
        };
        if pane.history_auto.as_ref() == Some(&cursor) {
            return;
        }
        if pane.read_history(HistoryRequest::Older { cursor }) {
            pane.history_auto = Some(cursor);
            self.redraw_terminal(cx);
            cx.notify();
        }
    }

    pub(super) fn chat_history_scroll(
        &mut self,
        pane_id: &str,
        event: &ScrollEvent,
        cx: &mut Context<Self>,
    ) {
        let up = match event.delta {
            ScrollDelta::Pixels(delta) => delta.y > px(0.),
            ScrollDelta::Lines(delta) => delta.y > 0.,
        };
        if up
            && self
                .chats
                .pane(pane_id)
                .is_some_and(|pane| pane.list.viewport_bounds().contains(&event.position))
        {
            self.chat_history_up(pane_id, cx);
        }
        cx.stop_propagation();
    }

    pub(super) fn render_chat_history(
        &self,
        chat: &ChatPane,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let history = chat.session.transcript().history.as_ref()?;
        let busy = chat.session.history_pending();
        let theme = &self.theme;
        let mut row = div()
            .debug_selector(|| "chat-history".into())
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(px(8.))
            .px(px(12.))
            .py(px(4.))
            .text_size(self.chat_small_text())
            .text_color(rgb(theme.subtext()));
        for (name, label, request) in [
            (
                "older",
                fl!("chat-history-older"),
                history.older.map(|cursor| HistoryRequest::Older { cursor }),
            ),
            (
                "newer",
                fl!("chat-history-newer"),
                history.newer.map(|cursor| HistoryRequest::Newer { cursor }),
            ),
            (
                "latest",
                fl!("chat-history-latest"),
                (!history.is_live).then_some(HistoryRequest::Latest),
            ),
        ] {
            let Some(request) = request else { continue };
            let pane = chat.target.pane_id.clone();
            row = row.child(
                div()
                    .id(SharedString::from(format!("chat-history-{name}-{pane}")))
                    .debug_selector(move || format!("chat-history-{name}"))
                    .role(Role::Button)
                    .aria_label(label.clone())
                    .child(label)
                    .px(px(6.))
                    .py(px(3.))
                    .rounded(px(corners::CONTROL))
                    .border_1()
                    .border_color(rgb(theme.active))
                    .when(!busy && chat.attached(), |button| {
                        button
                            .cursor_pointer()
                            .hover(|button| button.bg(rgb(theme.active)))
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                cx.stop_propagation();
                                this.read_chat_history(&pane, request, cx);
                            }))
                    })
                    .when(busy || !chat.attached(), |button| button.opacity(0.5)),
            );
        }
        Some(row.child(if busy {
            fl!("chat-history-loading")
        } else if history.is_live {
            fl!("chat-history-live")
        } else {
            fl!("chat-history-reading")
        }))
    }
}
