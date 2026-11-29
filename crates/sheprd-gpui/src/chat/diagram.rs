//! Mermaid and Graphviz DOT fences in agent messages, drawn as diagrams by
//! Moonframe's diagram crate when the `diagram` feature is built.
//!
//! A fence is parsed when its message is prepared, never while drawing, and
//! only once it is closed: one still streaming stays code until its closing
//! line arrives, so a card never jumps or flickers while text grows. A fence
//! that does not parse, names a kind the parser lacks, or is past the caps
//! below stays the code block it was. A chart keeps its layout, computed the
//! first time it is drawn and again only when the font changes; a fence
//! that keeps its text across a message's revisions keeps its chart.

#[cfg(feature = "diagram")]
mod chart;
#[cfg(not(feature = "diagram"))]
mod off;

#[cfg(feature = "diagram")]
pub(crate) use chart::{Chart, Charts};
#[cfg(not(feature = "diagram"))]
pub(crate) use off::{Chart, Charts};

/// Bytes of a fence drawn; a longer fence stays code.
pub(crate) const MAX_SOURCE: usize = 16 * 1024;
/// Nodes and groups of a diagram drawn: it is laid out on the UI thread the
/// first time it shows, so a bigger one stays code. Agents' diagrams are far
/// smaller.
#[cfg(feature = "diagram")]
pub(crate) const MAX_NODES: usize = 300;
/// Edges, messages, and notes of a diagram drawn, for the same reason.
#[cfg(feature = "diagram")]
pub(crate) const MAX_LINES: usize = 600;
/// Items its layout may place, stand-ins for long edges included: a few
/// edges across many ranks cost as much as a big diagram.
#[cfg(feature = "diagram")]
pub(crate) const MAX_COST: usize = 3_000;

/// Whether a fence's info string names a diagram language.
pub(crate) fn is_diagram(info: &str) -> bool {
    cfg!(feature = "diagram")
        && ["mermaid", "dot", "graphviz", "gv"]
            .iter()
            .any(|language| info.eq_ignore_ascii_case(language))
}
