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

#[test]
fn switched_off_no_fence_is_parsed_and_on_again_each_is_drawn() {
    let mut transcript = Transcript::new("Claude");
    transcript.entries = vec![agent(1, &format!("```mermaid\n{FLOW}```\n"))];
    let keys = [(EntryId(1), 1)];
    let mut prepared = Prepared::default();
    assert!(prepared.set_diagrams(false));
    assert!(!prepared.set_diagrams(false));
    prepared.update(&transcript, &keys);
    // Code, and never handed to the parser.
    assert!(charts(&prepared).is_empty());
    assert_eq!(prepared.visuals.charts.len(), 0);
    // Turned on, the same revision is prepared again with its diagram.
    assert!(prepared.set_diagrams(true));
    prepared.update(&transcript, &keys);
    assert_eq!(charts(&prepared).len(), 1);
    // And off again, its chart is forgotten.
    prepared.set_diagrams(false);
    prepared.update(&transcript, &keys);
    assert!(charts(&prepared).is_empty());
    assert_eq!(prepared.visuals.charts.len(), 0);
}

#[test]
fn a_diagram_source_is_selectable_only_while_shown() {
    use crate::chat::{page::PageKey, selection::Selection};
    use std::collections::HashSet;
    let mut transcript = Transcript::new("Claude");
    transcript.entries = vec![agent(1, &format!("Before\n```mermaid\n{FLOW}```\nAfter"))];
    let keys = [(EntryId(1), 1)];
    let mut prepared = Prepared::default();
    prepared.update(&transcript, &keys);
    let all = |prepared: &Prepared| {
        let mut selection = Selection::default();
        selection.select_all(prepared.text());
        selection.text(prepared.text()).unwrap_or_default()
    };
    let drawn = all(&prepared);
    assert!(
        drawn.contains("Before") && drawn.contains("After"),
        "{drawn:?}"
    );
    assert!(!drawn.contains("flowchart"), "{drawn:?}");
    // The diagram is the message's second part.
    let shown = HashSet::from([PageKey {
        entry: EntryId(1),
        part: 1,
    }]);
    prepared.set_diagram_sources(&shown);
    prepared.update(&transcript, &keys);
    let source = all(&prepared);
    assert!(source.contains("flowchart LR"), "{source:?}");
    assert!(source.contains("B -->|yes| C[Card]"), "{source:?}");
    assert!(source.find("Before") < source.find("flowchart"));
    prepared.set_diagram_sources(&HashSet::new());
    prepared.update(&transcript, &keys);
    assert!(!all(&prepared).contains("flowchart"));
}
