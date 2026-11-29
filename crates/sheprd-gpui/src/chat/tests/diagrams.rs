//! Diagram cards drawn in a real chat window: their size, the switch to
//! their source, and a layout made once however often they are drawn.

use super::overlay::{attach_with, open, poll};
use super::*;
use crate::chat::prepared::{Body, Part};
use gpui::{Modifiers, TestAppContext, px};

/// A long left-to-right flow: wider than the column, so it is shrunk.
const WIDE: &str = "flowchart LR\n  A[Read the request] --> B[Plan the change] --> C[Write the code] --> D[Run the tests] --> E[Open a pull request] --> F[Merge]\n";
/// A tall chain: past the card's cap, so it is shrunk.
fn tall() -> String {
    std::iter::once("flowchart TD\n".to_owned())
        .chain((0..30).map(|n| format!("  n{n}[Step {n}] --> n{}[Step {}]\n", n + 1, n + 1)))
        .collect()
}

#[gpui::test]
fn a_diagram_card_fits_the_column_and_is_laid_out_once(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, sheprd_client::ConnectTarget::Local);
    let program = Program::new();
    let tall = tall();
    let text = format!(
        "Here is the flow:\n\n```mermaid\n{WIDE}```\n\nAnd the steps:\n\n```mermaid\n{tall}```\n"
    );
    let _stream = attach_with(
        &view,
        &program,
        snapshot(cursor(1, 0), vec![agent(1, &text)]),
        cx,
    );
    wait_until(|| {
        poll(&view, &program, cx);
        cx.debug_bounds("chat-diagram-1").is_some() && cx.debug_bounds("chat-diagram-3").is_some()
    });
    let wide = cx.debug_bounds("chat-diagram-1").unwrap();
    let tall_card = cx.debug_bounds("chat-diagram-3").unwrap();
    let column = wide.size.width;
    assert!(column > px(100.));
    // A shrunk wide flow keeps its proportions: no empty band above it.
    assert!(wide.size.height < px(200.), "{wide:?}");
    // A tall one stops at the cap, with room for its header.
    assert!(
        tall_card.size.height <= px(view::diagram::MOST_HEIGHT + 60.),
        "{tall_card:?}"
    );
    assert!(tall_card.size.height >= px(view::diagram::MOST_HEIGHT));
    // Drawing put back gpui-kit's theme as it found it: none.
    assert!(!cx.update(|_, cx| cx.has_global::<gpui_component::Theme>()));

    // Drawn again and again, each chart was laid out once.
    for _ in 0..5 {
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
    }
    let layouts = |cx: &mut gpui::VisualTestContext| {
        view.read_with(cx, |view, _| {
            let prepared = &view.chats.pane("w1:p1").unwrap().prepared;
            let body = prepared.body(EntryId(1)).unwrap();
            let Body::Message(parts) = &*body else {
                panic!("not a message");
            };
            parts
                .iter()
                .filter_map(|part| match part {
                    Part::Diagram { chart, .. } => Some(chart.layouts()),
                    _ => None,
                })
                .collect::<Vec<_>>()
        })
    };
    assert_eq!(layouts(cx), [1, 1]);
}

#[gpui::test]
fn a_diagram_card_switches_to_its_source_and_copies_it(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, sheprd_client::ConnectTarget::Local);
    let program = Program::new();
    let source = "sequenceDiagram\n  participant U as You\n  U->>A: prompt\n  A-->>U: answer\n";
    let _stream = attach_with(
        &view,
        &program,
        snapshot(
            cursor(1, 0),
            vec![agent(1, &format!("```mermaid\n{source}```\n"))],
        ),
        cx,
    );
    wait_until(|| {
        poll(&view, &program, cx);
        cx.debug_bounds("chat-diagram-0").is_some()
    });
    let switch = cx.debug_bounds("chat-diagram-source-tab-0").unwrap();
    cx.simulate_click(switch.center(), Modifiers::default());
    wait_until(|| {
        poll(&view, &program, cx);
        cx.debug_bounds("chat-diagram-code-0").is_some()
    });
    assert!(cx.debug_bounds("chat-diagram-0").is_none());
    // The code block keeps its own buttons, and the switch leads it.
    let wrap = cx.debug_bounds("chat-code-wrap").unwrap();
    assert!(cx.debug_bounds("chat-diagram-tab-0").unwrap().right() < wrap.left());
    let back = cx.debug_bounds("chat-diagram-tab-0").unwrap();
    cx.simulate_click(back.center(), Modifiers::default());
    wait_until(|| {
        poll(&view, &program, cx);
        cx.debug_bounds("chat-diagram-0").is_some()
    });

    let copy = cx.debug_bounds("chat-diagram-copy-0").unwrap();
    cx.simulate_click(copy.center(), Modifiers::default());
    assert_eq!(
        cx.update(|_, cx| cx.read_from_clipboard())
            .and_then(|item| item.text())
            .as_deref(),
        Some(source)
    );
}

#[gpui::test]
fn the_switch_turned_off_shows_each_fence_as_code(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, sheprd_client::ConnectTarget::Local);
    let program = Program::new();
    let _stream = attach_with(
        &view,
        &program,
        snapshot(
            cursor(1, 0),
            vec![agent(1, &format!("```mermaid\n{WIDE}```\n"))],
        ),
        cx,
    );
    wait_until(|| {
        poll(&view, &program, cx);
        cx.debug_bounds("chat-diagram-0").is_some()
    });
    view.update(cx, |view, _| view.config.features.chat_diagrams = false);
    // An ordinary code block, and no chart kept.
    wait_until(|| {
        poll(&view, &program, cx);
        cx.debug_bounds("chat-diagram-0").is_none() && cx.debug_bounds("chat-code-block").is_some()
    });
    assert!(cx.debug_bounds("chat-diagram-tab-0").is_none());
    view.read_with(cx, |view, _| {
        assert_eq!(
            view.chats
                .pane("w1:p1")
                .unwrap()
                .prepared
                .visuals
                .charts
                .len(),
            0
        );
    });
    view.update(cx, |view, _| view.config.features.chat_diagrams = true);
    wait_until(|| {
        poll(&view, &program, cx);
        cx.debug_bounds("chat-diagram-0").is_some()
    });
}

#[gpui::test]
fn switching_diagrams_closes_message_pages_and_forgets_part_choices(cx: &mut TestAppContext) {
    use crate::chat::page::{ChatPage, PageKey};
    let (view, _peer, cx) = open(cx, sheprd_client::ConnectTarget::Local);
    let program = Program::new();
    let text = format!("Before\n```mermaid\n{WIDE}```\nBetween\n```html\n<p>hi</p>\n```\n");
    let _stream = attach_with(
        &view,
        &program,
        snapshot(cursor(1, 0), vec![agent(1, &text)]),
        cx,
    );
    wait_until(|| {
        poll(&view, &program, cx);
        cx.debug_bounds("chat-diagram-1").is_some()
    });
    // A page shown for the HTML fence, a tool call's page, and choices kept
    // by part, as the user's clicks would leave them.
    let html = PageKey {
        entry: EntryId(1),
        part: 3,
    };
    let tool = PageKey {
        entry: EntryId(1),
        part: PageKey::TOOL,
    };
    view.update(cx, |view, _| {
        let pane = view.chats.pane_mut("w1:p1").unwrap();
        pane.pages.push(ChatPage {
            key: html,
            id: crate::browser::TabId::panel(9_001),
        });
        pane.pages.push(ChatPage {
            key: tool,
            id: crate::browser::TabId::panel(9_002),
        });
        pane.code.set_shows_code(html, true);
        pane.code.set_diagram_source(
            PageKey {
                entry: EntryId(1),
                part: 1,
            },
            true,
        );
        view.config.features.chat_diagrams = false;
    });
    wait_until(|| {
        poll(&view, &program, cx);
        cx.debug_bounds("chat-diagram-code-1").is_none()
            && cx.debug_bounds("chat-diagram-1").is_none()
    });
    view.read_with(cx, |view, _| {
        let pane = view.chats.pane("w1:p1").unwrap();
        // The message's parts are numbered anew: its page closed, the tool's kept.
        assert_eq!(
            pane.pages.iter().map(|page| page.key).collect::<Vec<_>>(),
            [tool]
        );
        assert!(!pane.code.shows_code(html));
        assert!(pane.code.diagram_sources().is_empty());
    });
}
