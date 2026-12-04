//! Table widths follow the text shown for local and remote file links.

use super::*;
use crate::chat::tests::selection::{acknowledge_size, caret, clipboard, copy_key, drag, position};
use gpui::{px, size};

const PDF: &str = "/work/research/runs/experiment_20261103/papers/research-draft.pdf";
const ZIP: &str = "/work/research/runs/experiment_20261103/papers/research-overleaf.zip";

fn source() -> String {
    format!(
        "| Paper | Draft PDF | Overleaf import |\n|---|---|---|\n| Example | [**Draft** PDF]({PDF}) | [Overleaf ZIP]({ZIP}) |"
    )
}

#[gpui::test]
fn remote_table_paths_get_room_and_keep_narrow_columns_scrollable(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(
        cx,
        ConnectTarget::Ssh {
            target: "synthetic-host".into(),
            session: "default".into(),
        },
    );
    view.update(cx, |view, _| {
        view.sidebar_width = Some(150.);
        view.config.sidebar_style.activity_bar = false;
        view.config.chat.max_width = 0;
    });
    cx.simulate_resize(size(px(1400.), px(1000.)));
    let program = Program::new();
    let _stream = attach_with(
        &view,
        &program,
        snapshot(cursor(1, 0), vec![agent(1, &source())]),
        cx,
    );
    let mut wide_columns = [None, None];
    for window_width in [1400., 650.] {
        cx.simulate_resize(size(px(window_width), px(1000.)));
        poll(&view, &program, cx);
        acknowledge_size(&view, cx);
        for (index, mode) in [ChatLayoutMode::Bubbles, ChatLayoutMode::IMessage]
            .into_iter()
            .enumerate()
        {
            switch(&view, mode, cx);
            poll(&view, &program, cx);
            let case = format!("{mode:?}, window {window_width}");
            let block = cx.debug_bounds("chat-rich-block-0").unwrap();
            let table = cx.debug_bounds("chat-rich-table").unwrap();
            let first = cx.debug_bounds("chat-table-cell-1-0").unwrap();
            let pdf = cx.debug_bounds("chat-table-cell-1-1").unwrap();
            let zip = cx.debug_bounds("chat-table-cell-1-2").unwrap();
            assert!(
                pdf.size.width > px(200.) && zip.size.width > px(200.),
                "{case}: expanded paths need more than label widths: {pdf:?}, {zip:?}"
            );
            assert!(
                table.left() >= block.left() && table.right() <= block.right(),
                "{case}: scroller {table:?} must fit block {block:?}"
            );
            assert!(
                first.left() >= table.left() && first.left() < table.left() + px(3.),
                "{case}: first column {first:?} must start inside scroller {table:?}"
            );
            if window_width == 650. {
                assert_eq!(
                    Some((pdf.size.width, zip.size.width)),
                    wide_columns[index],
                    "{case}: narrowing the viewport must not shrink columns"
                );
                assert!(
                    first.right() <= table.right() && zip.right() > table.right(),
                    "{case}: first column stays visible and wide cells scroll: {first:?}, {zip:?}, {table:?}"
                );
            } else {
                wide_columns[index] = Some((pdf.size.width, zip.size.width));
                assert!(
                    zip.right() <= table.right(),
                    "{case}: all columns fit the wide table: {zip:?}, {table:?}"
                );
                if mode == ChatLayoutMode::Bubbles {
                    let expected = format!("Draft PDF ({PDF})");
                    let from = position(&view, caret(&view, 0, 1, 1, 0, cx), cx);
                    let to = position(&view, caret(&view, 0, 1, 1, expected.len(), cx), cx);
                    drag(cx, from, to);
                    cx.simulate_keystrokes(copy_key());
                    assert_eq!(
                        clipboard(cx).as_deref(),
                        Some(expected.as_str()),
                        "styled remote label and its path copy once"
                    );
                }
            }
        }
    }
}

#[gpui::test]
fn local_file_link_tables_keep_their_compact_label_widths(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    view.update(cx, |view, _| {
        view.sidebar_width = Some(150.);
        view.config.sidebar_style.activity_bar = false;
        view.config.chat.max_width = 0;
    });
    cx.simulate_resize(size(px(1400.), px(1000.)));
    let program = Program::new();
    let _stream = attach_with(
        &view,
        &program,
        snapshot(cursor(1, 0), vec![agent(1, &source())]),
        cx,
    );
    acknowledge_size(&view, cx);
    for mode in [ChatLayoutMode::Bubbles, ChatLayoutMode::IMessage] {
        switch(&view, mode, cx);
        poll(&view, &program, cx);
        let table = cx.debug_bounds("chat-rich-table").unwrap();
        let block = cx.debug_bounds("chat-rich-block-0").unwrap();
        let pdf = cx.debug_bounds("chat-table-cell-1-1").unwrap();
        let zip = cx.debug_bounds("chat-table-cell-1-2").unwrap();
        assert!(
            pdf.size.width < px(200.) && zip.size.width < px(200.),
            "{mode:?}: local targets are hidden behind compact labels: {pdf:?}, {zip:?}"
        );
        assert!(
            (table.center().x - block.center().x).abs() <= px(1.),
            "{mode:?}: compact table stays centered: {table:?}, {block:?}"
        );
    }
}
