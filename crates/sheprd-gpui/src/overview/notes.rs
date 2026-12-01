//! What a row shows beneath itself: the replies queued for its agent. What
//! a blocked agent asks is the row's own third line.

use super::{
    Row,
    replies::{Phase, Reply},
};
use crate::{SheprdWindow, devices_overview::Look, i18n::fl};
use gpui::{prelude::*, *};

/// Lines up with the row's title: its padding, its disc, and the gap.
const INSET: f32 = 8. + super::row::DISC + 12.;

impl SheprdWindow {
    /// What goes beneath `row`, when anything does.
    pub(super) fn overview_row_notes(
        &self,
        look: &Look,
        row: &Row,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let notes = self.overview_reply_notes(look, row, cx)?;
        let selector = format!("overview-notes-{}", row.key.selector());
        Some(
            notes
                .debug_selector(move || selector.clone())
                .flex_none()
                .pl(px(INSET))
                .pr_2()
                .pb_2(),
        )
    }

    /// The replies queued for `row`'s agent, one line each, when it has
    /// any: under a row, on a card, and in the inspector.
    pub(super) fn overview_reply_notes(
        &self,
        look: &Look,
        row: &Row,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let (endpoint, pane) = row.reply_pane()?;
        let replies: Vec<_> = self.overview.replies.of(endpoint, pane).cloned().collect();
        if replies.is_empty() {
            return None;
        }
        let mut notes = div().flex().flex_col().gap_1();
        for reply in replies {
            notes = notes.child(self.overview_reply_line(look, reply, cx));
        }
        Some(notes)
    }

    fn overview_reply_line(&self, look: &Look, reply: Reply, cx: &mut Context<Self>) -> Div {
        let theme = look.theme;
        let id = reply.id;
        let (label, dismissable) = match &reply.phase {
            Phase::Waiting => (fl!("overview-reply-waiting"), true),
            Phase::Sending => (fl!("overview-reply-sending"), false),
            Phase::Failed(why) => (fl!("overview-reply-failed", error = why.as_str()), true),
        };
        let name = format!("overview-reply-cancel-{id}");
        let line = format!("overview-reply-{id}");
        div()
            .debug_selector(move || line.clone())
            .flex()
            .items_center()
            .gap_2()
            .text_size(look.small())
            .text_color(rgb(theme.muted))
            .child(
                svg()
                    .path("icons/arrow-right.svg")
                    .size(px(11.))
                    .flex_none()
                    .text_color(rgb(theme.muted)),
            )
            .child(div().flex_none().child(label))
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .truncate()
                    .text_color(rgb(theme.subtext()))
                    .child(crate::notifications::safe_text(&reply.text, 200)),
            )
            .when(dismissable, |line| {
                line.child(
                    super::view::pill(name, "icons/close.svg", fl!("overview-reply-cancel"), look)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            if this.overview.replies.cancel(id) {
                                cx.notify();
                            }
                        })),
                )
            })
    }
}
