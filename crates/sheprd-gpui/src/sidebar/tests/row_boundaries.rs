use super::*;
use crate::{
    config::{Density, LayoutMode, Style},
    sidebar::{cell::RowState, layout},
};
use gpui::{Hsla, Styled, div, rgba};

#[test]
fn rounded_rows_keep_a_quiet_boundary_until_selected() {
    for name in ["Catppuccin Mocha", "Catppuccin Latte"] {
        let theme = Theme::builtin(name).unwrap();
        for density in [Density::Normal, Density::Compact, Density::Comfortable] {
            for style in [Style::Flat, Style::Rounded] {
                let look = layout::for_mode(LayoutMode::new(density, style));
                for selected in [false, true] {
                    for highlighted in [false, true] {
                        let mut layer = look.paint_highlight(
                            div(),
                            "agent-boundary",
                            RowState {
                                selected,
                                highlighted,
                                ..RowState::default()
                            },
                            &theme,
                        );
                        let expected = match style {
                            Style::Flat => None,
                            Style::Rounded => Some(Hsla::from(rgba(
                                (theme.foreground << 8) | if selected { 0x40 } else { 0x20 },
                            ))),
                        };
                        assert_eq!(
                            layer.style().border_color,
                            expected,
                            "{name} {density:?} {style:?}, selected={selected}, highlighted={highlighted}"
                        );
                    }
                }
            }
        }
    }
}
