//! A fence parsed into a diagram, and each chat's charts by what they draw.

use super::{MAX_COST, MAX_LINES, MAX_NODES, MAX_SOURCE};
use crate::chat::visual::VisualId;
use gpui::{App, SharedString, Window};
use moonframe_diagram::{Diagram, Layout, Options, layout, parse, view};
use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet},
    panic::{AssertUnwindSafe, catch_unwind},
    rc::Rc,
    sync::Arc,
};

/// A fence that parsed within the caps.
pub(crate) struct Chart {
    /// The fence's language as written, which its card is titled with.
    pub(crate) language: String,
    pub(crate) source: Arc<str>,
    diagram: Arc<Diagram>,
    /// Its layout and the font its labels were measured in.
    laid: RefCell<Option<(SharedString, Arc<Layout>)>>,
    /// Laying it out panicked: it shows as code from then on.
    failed: Cell<bool>,
    /// Times it was laid out, for tests that drawing does not lay it out
    /// again.
    #[cfg(test)]
    layouts: Cell<usize>,
}

impl std::fmt::Debug for Chart {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Chart") // i18n: data
            .field("language", &self.language)
            .field("nodes", &self.diagram.nodes.len())
            .finish_non_exhaustive()
    }
}

impl Chart {
    /// `source` as a diagram of `language`, unless it is not one the parser
    /// reads, does not parse, or is past the caps. The parser reads an
    /// agent's text: should it panic, the fence stays code.
    pub(crate) fn parse(language: &str, source: &str) -> Option<Self> {
        if source.len() > MAX_SOURCE || source.trim().is_empty() {
            return None;
        }
        let diagram = catch_unwind(|| within_caps(parse::fenced(language, source)?.ok()?))
            .ok()
            .flatten()?;
        Some(Self {
            language: crate::notifications::safe_text(language, 40),
            source: source.into(),
            diagram: Arc::new(diagram),
            laid: RefCell::default(),
            failed: Cell::new(false),
            #[cfg(test)]
            layouts: Cell::default(),
        })
    }

    pub(crate) fn diagram(&self) -> Arc<Diagram> {
        self.diagram.clone()
    }

    /// The chart laid out with its labels measured in `font`, the family
    /// gpui-kit's theme names while this runs. Computed once per font;
    /// `None`, and code from then on, should laying it out panic.
    pub(crate) fn layout(
        &self,
        font: &SharedString,
        window: &mut Window,
        cx: &App,
    ) -> Option<Arc<Layout>> {
        if let Some((measured, layout)) = &*self.laid.borrow()
            && measured == font
        {
            return Some(layout.clone());
        }
        if self.failed.get() {
            return None;
        }
        let laid = catch_unwind(AssertUnwindSafe(|| {
            let options = Options::default();
            let widths = view::measure(&self.diagram, options.font_size, window, cx);
            Arc::new(layout(&self.diagram, &widths, &options, None))
        }));
        let Ok(laid) = laid else {
            self.failed.set(true);
            return None;
        };
        *self.laid.borrow_mut() = Some((font.clone(), laid.clone()));
        #[cfg(test)]
        self.layouts.set(self.layouts.get() + 1);
        Some(laid)
    }

    /// Whether laying it out failed, so it shows as code.
    pub(crate) fn failed(&self) -> bool {
        self.failed.get()
    }

    /// Times it was laid out.
    #[cfg(test)]
    pub(crate) fn layouts(&self) -> usize {
        self.layouts.get()
    }
}

/// `diagram`, unless it has nothing to draw or is past the caps.
fn within_caps(diagram: Diagram) -> Option<Diagram> {
    let nodes = diagram.nodes.len() + diagram.groups.len();
    let lines = diagram.edges.len() + diagram.messages.len() + diagram.notes.len();
    let over = nodes > MAX_NODES || lines > MAX_LINES || layout::cost(&diagram, None) > MAX_COST;
    (!over && nodes + lines > 0).then_some(diagram)
}

/// A chat's charts by the identity of their text, so a fence that keeps its
/// text across a message's revisions, as earlier fences do while the answer
/// streams on, is neither parsed nor laid out again.
#[derive(Default)]
pub(crate) struct Charts {
    charts: HashMap<VisualId, Rc<Chart>>,
}

impl Charts {
    /// The chart of a fence, parsed the first time it is asked for. `None`
    /// when it stays code; such a fence is parsed again only when its
    /// message changes.
    pub(crate) fn chart(
        &mut self,
        id: VisualId,
        language: &str,
        source: &str,
    ) -> Option<Rc<Chart>> {
        if let Some(chart) = self.charts.get(&id) {
            return Some(chart.clone());
        }
        let chart = Rc::new(Chart::parse(language, source)?);
        self.charts.insert(id, chart.clone());
        Some(chart)
    }

    /// Forgets the charts no entry draws any more.
    pub(crate) fn retain(&mut self, live: &HashSet<VisualId>) {
        self.charts.retain(|id, _| live.contains(id));
    }

    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.charts.len()
    }
}
