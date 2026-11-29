//! A formula keeps the size of the text it sits in, so a layout that sets
//! a message smaller does not leave its formulas at full size.

use super::*;
use crate::chat::visual::{Drawn, MathStyle, Output, Source};
use core::prelude::v1::test;
use std::sync::Arc;

#[gpui::test]
fn a_formula_scales_with_its_message(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(crate::sidebar::layout_tests::fixture_window);
    view.update(cx, |view, cx| {
        let mut visuals = Visuals::default();
        let math = VisualId::of("x");
        visuals.want(
            math,
            Source::Math {
                source: "x".into(),
                mode: crate::chat::rich::MathMode::Inline,
            },
        );
        for job in visuals.jobs(&MathStyle::of(&view.theme, &view.config.ui)) {
            let drawn = Drawn {
                texture: Arc::new(RenderImage::new(vec![image::Frame::new(
                    image::RgbaImage::new(1, 1),
                )])),
                width: 40.,
                height: 20.,
                baseline: Some(16.),
            };
            assert!(visuals.finish(job.id, job.ticket, Ok(Output::Image(drawn))));
        }
        let full = view.chat_text_size();
        let width = |size: f32| {
            view.rich_math(math, "x", &visuals, true, size, cx)
                .style()
                .size
                .width
        };
        // Plus 1px each side for the selection border, which does not scale.
        assert_eq!(width(full), Some(px(42.).into()));
        assert_eq!(
            width(full / 2.),
            Some(px(22.).into()),
            "half the text, half the formula"
        );
    });
}
