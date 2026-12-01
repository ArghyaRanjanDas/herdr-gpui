//! The shared checkout pill gives way on a one-line row before the name it
//! marks does, counting the change counts beside it.
use crate::shared_checkout::Sharing;
use crate::sidebar::{
    SidebarMetrics, glyph_width,
    row::{Counts, RowBadge, shared_pill::SharedPill},
};

fn badge(counts: Option<Counts>) -> RowBadge {
    RowBadge::with_shared(
        RowBadge::new(None, counts, false, false, false, false),
        Some(SharedPill {
            sharing: Sharing::Quiet,
            partner: "sheprd".into(),
        }),
    )
    .unwrap()
}

#[test]
fn counts_beside_the_pill_count_against_the_name() {
    let font = crate::config::Config::default().sidebar;
    let layout = SidebarMetrics::for_mode(crate::config::LayoutMode::default());
    let glyph = glyph_width(&font);
    let plain = badge(None);
    // Room for the pill and ten glyphs of name, but not for counts as well.
    let room = plain.width(&font, &layout, false) + glyph * 11.5;
    assert!(
        plain
            .fit_shared(room, &font, &layout, false)
            .is_some_and(|b| b.shared.is_some())
    );
    let counted = badge(Some(Counts::local(12, 3)));
    assert!(
        counted
            .fit_shared(room, &font, &layout, false)
            .is_some_and(|b| b.shared.is_none() && b.counts.is_some()),
        "the pill gives way, the counts stay"
    );
    // On a row with a branch line the pill sits there, whatever the room.
    assert!(
        badge(None)
            .fit_shared(0., &font, &layout, true)
            .is_some_and(|b| b.shared.is_some())
    );
}
