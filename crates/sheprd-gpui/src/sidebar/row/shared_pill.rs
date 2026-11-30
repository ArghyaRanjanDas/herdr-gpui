//! The pill a row on a shared main checkout wears before its other marks:
//! `checkout` on a later workspace there, turning to a warning while agents
//! work in two of them at once. Hovering it says what that means.

use super::label_text;
use crate::{
    config::{FontConfig, Theme, corners},
    i18n::fl,
    shared_checkout::Sharing,
    sidebar::{glyph_width, line_height},
};
use gpui::{prelude::*, *};

/// What the pill says, and the workspace it shares the checkout with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::sidebar) struct SharedPill {
    pub(in crate::sidebar) sharing: Sharing,
    /// The other workspace's name: the first one on the checkout, or for
    /// that one, the first later one.
    pub(in crate::sidebar) partner: String,
}

impl SharedPill {
    /// The pill of the row at `index` among `workspaces`, if it wears one.
    pub(in crate::sidebar) fn of(
        shared: &crate::shared_checkout::SharedCheckouts,
        workspaces: &[sheprd_session::Workspace],
        index: usize,
    ) -> Option<Self> {
        let sharing = shared.sharing(index)?;
        let partner = &workspaces[shared.partner(index)?];
        Some(Self {
            sharing,
            partner: crate::sidebar::workspaces::workspace_label(partner, false).to_owned(),
        })
    }

    fn text(&self) -> String {
        match self.sharing {
            Sharing::Quiet => fl!("sidebar-shared-checkout"),
            Sharing::Contended => fl!("sidebar-shared-checkout-contended"),
        }
    }

    /// The pill's width: its text, half a glyph of padding each side, and
    /// its border.
    pub(in crate::sidebar) fn width(&self, font: &FontConfig) -> f32 {
        let chars = super::badge::visible_chars(&self.text());
        (glyph_width(font) * (chars as f32 + 1.)).ceil() + 2.
    }

    pub(in crate::sidebar) fn element(
        &self,
        key: &str,
        font: &FontConfig,
        theme: &Theme,
    ) -> Stateful<Div> {
        let contended = self.sharing == Sharing::Contended;
        let warning = theme.ink(theme.palette[3]);
        let (text, border) = if contended {
            (warning, warning)
        } else {
            (theme.muted, theme.muted)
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
        let height = (line_height(font) * 0.8).round();
        div()
            .id(SharedString::from(format!("shared-checkout-{key}")))
            .debug_selector(|| format!("shared-checkout-{key}"))
            .flex_none()
            .h(px(height))
            .px(px(glyph_width(font) / 2.))
            .flex()
            .items_center()
            .rounded(px(corners::SMALL))
            .border_1()
            .border_color(rgba((border << 8) | 0x99))
            .when(contended, |pill| pill.bg(rgba((warning << 8) | 0x24)))
            .text_color(rgb(text))
            .child(label_text(&self.text()))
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

/// The pill's explanation, wrapped to a readable width.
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
