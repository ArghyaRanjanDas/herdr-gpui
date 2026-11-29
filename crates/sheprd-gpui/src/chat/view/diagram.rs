//! A diagram fence in an agent message: a card with the diagram, or its
//! source as a code block once the user asks for it.

#[cfg(feature = "diagram")]
pub(crate) mod picture;

use super::super::{diagram::Chart, page::PageKey, prepared::tool::Code, visual::Visuals};
use gpui::{prelude::*, *};
use std::rc::Rc;

/// The tallest a diagram stands in a message; a taller one is shrunk to fit.
#[cfg(feature = "diagram")]
pub(crate) const MOST_HEIGHT: f32 = 480.;

impl crate::SheprdWindow {
    #[cfg(not(feature = "diagram"))]
    pub(super) fn render_chat_diagram(
        &self,
        _: &str,
        _: PageKey,
        chart: &Rc<Chart>,
        _: &Code,
        _: &Visuals,
        _: &mut Context<Self>,
    ) -> AnyElement {
        match **chart {}
    }

    /// The card, or the fence's code when its switch says so. Either way a
    /// Diagram | Source switch leads the header.
    #[cfg(feature = "diagram")]
    pub(super) fn render_chat_diagram(
        &self,
        pane_id: &str,
        key: PageKey,
        chart: &Rc<Chart>,
        code: &Code,
        visuals: &Visuals,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        use crate::chat::{code_block, selection::Region};
        let part = key.part;
        let shows_source = self
            .chats
            .pane(pane_id)
            .is_some_and(|pane| pane.code.shows_diagram_source(key));
        let selection = self.chat_text_scope(pane_id, key.entry, Region::Body(part));
        // It failed to lay out: its code, with no switch.
        if chart.failed() {
            return self
                .render_chat_tool_code(pane_id, code, selection.as_ref(), visuals, None, cx)
                .debug_selector(move || format!("chat-diagram-code-{part}"))
                .into_any_element();
        }
        let tabs = self.diagram_tabs(pane_id, key, shows_source, cx);
        if shows_source {
            return self
                .render_chat_fence_code(pane_id, code, selection.as_ref(), visuals, tabs, cx)
                .debug_selector(move || format!("chat-diagram-code-{part}"))
                .into_any_element();
        }
        let theme = &self.theme;
        let palette = picture::Palette::of(theme, &self.config.ui);
        let copy = self
            .rich_copy(super::copy::CODE, chart.source.clone(), cx)
            .debug_selector(move || format!("chat-diagram-copy-{part}"));
        code_block::frame(theme)
            .debug_selector(move || format!("chat-diagram-{part}"))
            .child(code_block::header(
                theme,
                self.chat_text_size() - 2.,
                tabs,
                [copy.into_any_element()],
            ))
            .child(picture::picture(chart.clone(), palette, MOST_HEIGHT))
            .into_any_element()
    }

    /// The segmented switch between a fence's diagram and its source.
    #[cfg(feature = "diagram")]
    fn diagram_tabs(
        &self,
        pane_id: &str,
        key: PageKey,
        shows_source: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        use crate::{config::corners, i18n::fl};
        let theme = &self.theme;
        let part = key.part;
        let segment = |name: &'static str, label: String, source: bool| {
            let on = source == shows_source;
            let pane_id = pane_id.to_owned();
            div()
                .id((name, part))
                .debug_selector(move || format!("{name}-{part}"))
                .px(px(6.))
                .py(px(1.))
                .rounded(px(corners::SMALL))
                .text_color(rgb(if on { theme.foreground } else { theme.muted }))
                .when(on, |segment| segment.bg(rgb(theme.active)))
                .when(!on, |segment| {
                    segment
                        .cursor_pointer()
                        .hover(|segment| segment.text_color(rgb(theme.foreground)))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            cx.stop_propagation();
                            if let Some(pane) = this.chats.pane_mut(&pane_id) {
                                pane.code.set_diagram_source(key, source);
                                // Its source is selectable only while shown.
                                pane.refresh_text();
                                pane.remeasure(key.entry);
                            }
                            cx.notify();
                        }))
                })
                .child(label)
        };
        let diagram = segment("chat-diagram-tab", fl!("chat-diagram-show-diagram"), false);
        let source = segment(
            "chat-diagram-source-tab",
            fl!("chat-diagram-show-source"),
            true,
        );
        div()
            .flex()
            .flex_none()
            .p(px(2.))
            .gap(px(2.))
            .rounded(px(corners::CONTROL))
            .bg(rgb(theme.background))
            .child(diagram)
            .child(source)
            .into_any_element()
    }
}
