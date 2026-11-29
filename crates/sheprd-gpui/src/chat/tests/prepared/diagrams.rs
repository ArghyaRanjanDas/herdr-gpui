//! Mermaid and DOT fences becoming diagram cards, and those that stay code.

use super::*;
use crate::chat::diagram::{self, Chart};
use core::prelude::v1::test;
use std::rc::Rc;

const FLOW: &str = "flowchart LR\n  A[Ask] -->|prompt| B{Draw?}\n  B -->|yes| C[Card]\n";

/// The charts of an agent message, in order.
fn charts(prepared: &Prepared) -> Vec<Rc<Chart>> {
    let body = prepared.body(EntryId(1)).unwrap();
    let Body::Message(parts) = &*body else {
        panic!("not a message");
    };
    parts
        .iter()
        .filter_map(|part| match part {
            Part::Diagram { chart, .. } => Some(chart.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn a_closed_mermaid_fence_becomes_a_diagram_between_text() {
    let (prepared, shape) = visual::message(&format!("Here:\n```mermaid\n{FLOW}```\nDone."));
    assert_eq!(shape, ["text:Here:", "diagram", "text:Done."]);
    let charts = charts(&prepared);
    assert_eq!(charts[0].language, "mermaid");
    assert_eq!(&*charts[0].source, FLOW);
    assert_eq!(prepared.visuals.charts.len(), 1);
}

#[test]
fn dot_and_graphviz_fences_are_diagrams_in_any_case() {
    for info in ["dot", "graphviz", "gv", "Mermaid", "DOT"] {
        let source = if info.eq_ignore_ascii_case("mermaid") {
            FLOW
        } else {
            "digraph {\n  ask -> draw -> card\n}\n"
        };
        let shape = visual::message(&format!("```{info}\n{source}```\n")).1;
        assert_eq!(shape, ["diagram"], "{info}");
    }
}

#[test]
fn a_fence_still_streaming_stays_code_until_it_closes() {
    let open = format!("```mermaid\n{FLOW}");
    assert_eq!(visual::message(&open).1, ["text:flowchart LR"]);
    // Its closing line arrives in the next revision.
    let mut transcript = Transcript::new("Claude");
    transcript.entries = vec![agent(1, &open)];
    let mut prepared = Prepared::default();
    prepared.update(&transcript, &[(EntryId(1), 1)]);
    assert!(charts(&prepared).is_empty());
    transcript.entries = vec![agent(1, &format!("{open}```\n"))];
    prepared.update(&transcript, &[(EntryId(1), 2)]);
    assert_eq!(charts(&prepared).len(), 1);
}

#[test]
fn a_fence_that_does_not_parse_or_is_unsupported_stays_code() {
    for source in [
        // Half a node, as an agent's slip leaves it.
        "flowchart TD\n  A[Ask --> B\n",
        // A kind the parser has no reader for.
        "gantt\n  title Plan\n  section A\n  Task :a1, 2026-01-01, 3d\n",
        "pie title Pets\n  \"Dogs\" : 386\n",
        // Nothing to draw.
        "   \n",
        "digraph {\n",
    ] {
        let shape = visual::message(&format!("```mermaid\n{source}```\n")).1;
        assert!(!shape.iter().any(|part| part == "diagram"), "{source:?}");
    }
    let shape = visual::message("```dot\nthis is not dot\n```\n").1;
    assert_eq!(shape, ["text:this is not dot"]);
    // Other fences are code as before.
    assert_eq!(
        visual::message("```rust\nfn main() {}\n```\n").1,
        ["text:fn main() {}"]
    );
}

#[test]
fn a_fence_past_the_caps_stays_code() {
    let long = format!(
        "flowchart TD\n{}",
        "  A --> B\n".repeat(diagram::MAX_SOURCE / 10 + 1)
    );
    assert!(long.len() > diagram::MAX_SOURCE);
    let many_nodes: String = std::iter::once("flowchart TD\n".to_owned())
        .chain((0..=diagram::MAX_NODES).map(|n| format!("  n{n}\n")))
        .collect();
    let many_lines = format!(
        "flowchart TD\n{}",
        "  A --> B\n".repeat(diagram::MAX_LINES + 1)
    );
    // Few nodes and edges, but edges across many ranks cost a stand-in on
    // each rank they cross.
    let chain: String = (0..120)
        .map(|n| format!("  n{n} --> n{}\n", n + 1))
        .collect();
    let far = "  n0 --> n120\n".repeat(30);
    let costly = format!("flowchart TD\n{chain}{far}");
    for source in [&long, &many_nodes, &many_lines, &costly] {
        assert!(
            Chart::parse("mermaid", source).is_none(),
            "{}",
            &source[..40]
        );
        let shape = visual::message(&format!("```mermaid\n{source}```\n")).1;
        assert!(!shape.iter().any(|part| part == "diagram"));
    }
    // Just under the caps it is drawn.
    let fits: String = std::iter::once("flowchart TD\n".to_owned())
        .chain((0..diagram::MAX_NODES).map(|n| format!("  n{n}\n")))
        .collect();
    assert!(Chart::parse("mermaid", &fits).is_some());
}

#[test]
fn a_message_draws_at_most_eight_diagrams() {
    let text: String = (0..9)
        .map(|n| format!("```mermaid\nflowchart LR\n  A{n} --> B\n```\n\n"))
        .collect();
    let shape = visual::message(&text).1;
    assert_eq!(shape.iter().filter(|part| *part == "diagram").count(), 8);
    assert_eq!(shape.last().map(String::as_str), Some("text:flowchart LR"));
}

#[test]
fn a_fence_keeps_its_chart_while_the_answer_streams_on_and_forgets_it_after() {
    let first = format!("```mermaid\n{FLOW}```\n\nAnd then");
    let mut transcript = Transcript::new("Claude");
    transcript.entries = vec![agent(1, &first)];
    let mut prepared = Prepared::default();
    prepared.update(&transcript, &[(EntryId(1), 1)]);
    let before = charts(&prepared).remove(0);
    transcript.entries = vec![agent(1, &format!("{first} some more words."))];
    prepared.update(&transcript, &[(EntryId(1), 2)]);
    let after = charts(&prepared).remove(0);
    // Not parsed again, so the layout it holds is kept too.
    assert!(Rc::ptr_eq(&before, &after));
    transcript.entries.clear();
    prepared.update(&transcript, &[]);
    assert_eq!(prepared.visuals.charts.len(), 0);
}

#[test]
fn a_user_may_paste_a_diagram_too() {
    let mut transcript = Transcript::new("Claude");
    transcript.entries = vec![Entry {
        id: EntryId(1),
        kind: EntryKind::User {
            text: format!("Like this?\n```mermaid\n{FLOW}```\n"),
            files: 0,
            note: None,
            guest: None,
        },
    }];
    let mut prepared = Prepared::default();
    prepared.update(&transcript, &[(EntryId(1), 1)]);
    assert_eq!(charts(&prepared).len(), 1);
}
