//! Center block content within the selected reading width, retaining inline
//! math, Markdown cell alignment, and selection at the painted coordinates.

use super::*;
use crate::chat::tests::selection::{acknowledge_size, caret, clipboard, copy_key, drag, position};
use gpui::{point, px, size};

const SOURCE: &str =
    "Before $x^2$ after.\n\n$$\\sum_{i=1}^n i$$\n\n| Name | Value |\n|:--|--:|\n| café | 42 |";

#[gpui::test]
fn centered_blocks_keep_inline_math_and_aligned_selection(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    view.update(cx, |view, _| {
        view.sidebar_width = Some(150.);
        view.config.sidebar_style.activity_bar = false;
        view.config.chat.max_width = 0;
    });
    let program = Program::new();
    let _stream = attach_with(
        &view,
        &program,
        snapshot(cursor(1, 0), vec![agent(1, SOURCE)]),
        cx,
    );
    let mut failures = Vec::new();
    let mut check = |passed: bool, diagnostic: String| {
        if !passed {
            failures.push(diagnostic);
        }
    };
    for (window_width, reading_width) in [(1100., 0), (650., 0), (1100., 480)] {
        cx.simulate_resize(size(px(window_width), px(1000.)));
        view.update(cx, |view, _| view.config.chat.max_width = reading_width);
        poll(&view, &program, cx);
        acknowledge_size(&view, cx);
        for &mode in ChatLayoutMode::ALL {
            switch(&view, mode, cx);
            wait_until(|| {
                cx.run_until_parked();
                poll(&view, &program, cx);
                cx.debug_bounds("chat-math-inline").is_some()
                    && cx.debug_bounds("chat-math-picture").is_some()
                    && cx.debug_bounds("chat-rich-table").is_some()
            });
            let case = format!("{mode:?}, window {window_width}, reading {reading_width}");
            let display = cx.debug_bounds("chat-math-display").unwrap();
            let picture = cx.debug_bounds("chat-math-picture").unwrap();
            check(
                (picture.center().x - display.center().x).abs() <= px(1.),
                format!("{case}: display equation centered: {picture:?} in {display:?}"),
            );
            check(
                picture.left() >= display.left() && picture.right() <= display.right(),
                format!("{case}: display picture bounded: {picture:?} in {display:?}"),
            );
            let inline = cx.debug_bounds("chat-math-inline").unwrap();
            let prose = cx.debug_bounds("chat-rich-block-0").unwrap();
            check(
                inline.left() > prose.left()
                    && inline.right() < prose.right()
                    && inline.top() >= prose.top()
                    && inline.bottom() <= prose.bottom(),
                format!("{case}: inline formula within prose: {inline:?} in {prose:?}"),
            );

            let block = cx.debug_bounds("chat-rich-block-2").unwrap();
            let table = cx.debug_bounds("chat-rich-table").unwrap();
            check(
                (table.center().x - block.center().x).abs() <= px(1.),
                format!("{case}: table centered: {table:?} in {block:?}"),
            );
            // iMessage may shrink its whole bubble to the table's natural
            // width. Compact content need not leave empty space beside it.
            check(
                table.size.width <= px(220.) && table.size.width <= block.size.width,
                format!("{case}: short table stays compact: {table:?} in {block:?}"),
            );
            let from = position(&view, caret(&view, 2, 1, 1, 0, cx), cx);
            let to = position(&view, caret(&view, 2, 1, 1, 2, cx), cx);
            let cell = cx.debug_bounds("chat-table-cell-1-1").unwrap();
            check(
                to.x > cell.right() - px(24.),
                format!(
                    "{case}: right-aligned caret {from:?}..{to:?} follows cell {cell:?}, table {table:?}, block {block:?}"
                ),
            );
            drag(cx, from, to);
            cx.simulate_keystrokes(copy_key());
            let copied = clipboard(cx);
            check(
                copied.as_deref() == Some("42"),
                format!("{case}: table copied {copied:?}"),
            );

            drag(
                cx,
                point(
                    picture.left() + picture.size.width * 0.25,
                    picture.center().y,
                ),
                point(
                    picture.left() + picture.size.width * 0.75,
                    picture.center().y,
                ),
            );
            cx.simulate_keystrokes(copy_key());
            let copied = clipboard(cx);
            check(
                copied.as_deref() == Some("\\sum_{i=1}^n i"),
                format!("{case}: formula copied {copied:?}"),
            );
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[gpui::test]
fn wide_blocks_stay_bounded_and_table_columns_remain_scrollable(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    view.update(cx, |view, _| {
        view.sidebar_width = Some(150.);
        view.config.sidebar_style.activity_bar = false;
        view.config.chat.max_width = 0;
    });
    cx.simulate_resize(size(px(650.), px(860.)));
    let program = Program::new();
    let source = format!(
        "$$ {} $$\n\n| A | B | C | D | E | F |\n|---|---|---|---|---|---|\n| 1 | 2 | 3 | 4 | 5 | 6 |",
        ["x"; 40].join("+")
    );
    let _stream = attach_with(
        &view,
        &program,
        snapshot(cursor(1, 0), vec![agent(1, &source)]),
        cx,
    );
    acknowledge_size(&view, cx);
    for &mode in ChatLayoutMode::ALL {
        switch(&view, mode, cx);
        wait_until(|| {
            cx.run_until_parked();
            poll(&view, &program, cx);
            cx.debug_bounds("chat-math-picture").is_some()
                && cx.debug_bounds("chat-rich-table").is_some()
        });
        let display = cx.debug_bounds("chat-math-display").unwrap();
        let picture = cx.debug_bounds("chat-math-picture").unwrap();
        assert!(picture.left() >= display.left() && picture.right() <= display.right());
        assert!((picture.center().x - display.center().x).abs() <= px(1.));
        let block = cx.debug_bounds("chat-rich-block-1").unwrap();
        let table = cx.debug_bounds("chat-rich-table").unwrap();
        assert!(table.left() >= block.left() && table.right() <= block.right());
        assert!((table.center().x - block.center().x).abs() <= px(1.));
        let first = cx.debug_bounds("chat-table-cell-0-0").unwrap();
        let last = cx.debug_bounds("chat-table-cell-0-5").unwrap();
        assert!(first.left() >= table.left() && first.left() < table.left() + px(3.));
        assert!(first.size.width >= px(100.) && last.size.width >= px(100.));
        assert!(last.right() > table.right(), "wide cells remain scrollable");
    }
}
