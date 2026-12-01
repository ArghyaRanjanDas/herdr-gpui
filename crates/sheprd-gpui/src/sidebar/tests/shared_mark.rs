//! The shared checkout mark takes one mark's room on the name's line, like
//! the row's other marks, rather than a pill or a line of its own.
use crate::shared_checkout::Sharing;
use crate::sidebar::{
    SidebarMetrics, glyph_width, line_height,
    row::{RowBadge, shared_mark::SharedMark},
};

fn shared(badge: Option<RowBadge>) -> RowBadge {
    RowBadge::with_shared(
        badge,
        Some(SharedMark {
            sharing: Sharing::Quiet,
            partner: "sheprd".into(),
        }),
    )
    .unwrap()
}

#[test]
fn the_mark_takes_one_mark_on_the_first_line() {
    let font = crate::config::Config::default().sidebar;
    let layout = SidebarMetrics::for_mode(crate::config::LayoutMode::default());
    let mark = line_height(&font) + glyph_width(&font);
    let alone = shared(None);
    for details in [false, true] {
        assert_eq!(alone.width(&font, &layout, details), mark);
        assert_eq!(alone.lines(&layout, details), 1, "no line of its own");
    }
    assert_eq!(alone.counts_width(&font, &layout), 0.);
    let noted = RowBadge::new(None, None, false, false, true, false);
    let both = shared(noted);
    assert_eq!(both.first_width(&font, &layout), mark * 2.);
}
