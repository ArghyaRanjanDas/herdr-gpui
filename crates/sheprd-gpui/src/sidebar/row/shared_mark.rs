//! The mark a row on a shared main checkout wears among its other marks: a
//! quiet link on a later workspace there, turning to a warning while agents
//! work in two of them at once. Hovering it says what that means.

use crate::{
    config::{Theme, corners},
    i18n::fl,
    shared_checkout::Sharing,
};
use gpui::{prelude::*, *};

/// The mark's glyph: this folder is linked to another workspace's.
const LINK: &str = "icons/link.svg";

/// What the mark says, and the workspace it shares the checkout with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::sidebar) struct SharedMark {
    pub(in crate::sidebar) sharing: Sharing,
    /// The other workspace's name: one whose agent works there too for a
    /// contended row, else the first one on the checkout.
    pub(in crate::sidebar) partner: String,
}

impl SharedMark {
    /// The mark of workspace `index` in session `number` of a host, if its
    /// row wears one.
    pub(in crate::sidebar) fn of(
        sharing: &crate::shared_checkout::HostSharing,
        number: usize,
        index: usize,
    ) -> Option<Self> {
        let mark = sharing.mark(number, index)?;
        Some(Self {
            sharing: mark.sharing,
            partner: mark.partner.clone(),
        })
    }

    /// The mark, `size` square like the row's other marks: the theme's quiet
    /// greys while only one workspace works there, the warning hue while
    /// agents work in two at once.
    pub(in crate::sidebar) fn element(&self, key: &str, size: f32, theme: &Theme) -> Stateful<Div> {
        let (box_color, glyph) = match self.sharing {
            Sharing::Quiet => (theme.muted, theme.subtext()),
            Sharing::Contended => (theme.palette[3], theme.ink(theme.palette[3])),
        };
        let hint = match self.sharing {
            Sharing::Quiet => fl!(
                "sidebar-shared-checkout-hint",
                workspace = self.partner.as_str()
            ),
            Sharing::Contended => fl!(
                "sidebar-shared-checkout-contended-hint",
                workspace = self.partner.as_str()
            ),
        };
        let (foreground, surface) = (theme.foreground, theme.surface);
        div()
            .id(SharedString::from(format!("shared-checkout-{key}")))
            .debug_selector(|| format!("shared-checkout-{key}"))
            .size(px(size))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(corners::SMALL))
            .bg(rgba((box_color << 8) | 0x24))
            .border_1()
            .border_color(rgba((box_color << 8) | 0x70))
            .child(svg().path(LINK).size(px(size - 4.)).text_color(rgb(glyph)))
            .tooltip(move |_, cx| {
                cx.new(|_| Hint {
                    text: hint.clone().into(),
                    foreground,
                    surface,
                })
                .into()
            })
    }
}

/// The mark's explanation, wrapped to a readable width.
struct Hint {
    text: SharedString,
    foreground: u32,
    surface: u32,
}

impl Render for Hint {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .max_w(px(300.))
            .px(px(8.))
            .py(px(4.))
            .rounded(px(corners::CONTROL))
            .shadow_md()
            .text_size(px(12.))
            .text_color(rgb(self.foreground))
            .bg(rgb(self.surface))
            .child(self.text.clone())
    }
}
