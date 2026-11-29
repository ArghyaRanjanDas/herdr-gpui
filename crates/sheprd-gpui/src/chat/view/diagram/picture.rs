//! A chart drawn by moonframe-diagram's stateless picture, in Sheprd's theme
//! and sized to the width it is given.
//!
//! The picture reads its colors and font from gpui-kit's global theme, which
//! the classic window never sets and Moonframe's window sets for its own
//! shell (on macOS with a clear background, which would leave edge labels
//! without their backing). So while this element lays the chart out and
//! paints it, it installs a gpui-kit theme made from Sheprd's, then puts back
//! whatever was there. Nothing observes that global, so the swap redraws
//! nothing.
//!
//! The picture itself takes a fixed height. This element instead keeps the
//! chart's own proportions at the width the column gives it, up to its
//! natural size and a cap, and builds the picture once that box is known,
//! so a wide diagram in a narrow column leaves no empty band.

use crate::{
    chat::diagram::Chart,
    config::{FontConfig, Theme},
};
use gpui::{prelude::*, *};
use gpui_component::{Theme as KitTheme, ThemeColor, ThemeMode};
use moonframe_diagram::Layout;
use std::{cell::RefCell, rc::Rc, sync::Arc};

/// Room the picture leaves around a diagram, in points: moonframe-diagram's
/// own margin, on each side.
const MARGIN: f32 = 12.;
/// The least height a picture takes.
const LEAST_HEIGHT: f32 = 48.;

/// The colors and font a chart is painted in, from Sheprd's theme.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Palette {
    /// Behind the diagram and its edge labels.
    pub(crate) canvas: u32,
    /// Inside a node.
    pub(crate) card: u32,
    pub(crate) outline: u32,
    pub(crate) text: u32,
    /// Edges and secondary text.
    pub(crate) quiet: u32,
    pub(crate) accent: u32,
    pub(crate) success: u32,
    pub(crate) warning: u32,
    pub(crate) danger: u32,
    pub(crate) dark: bool,
    pub(crate) font: SharedString,
}

impl Palette {
    pub(crate) fn of(theme: &Theme, font: &FontConfig) -> Self {
        Self {
            canvas: theme.surface,
            card: theme.surface,
            outline: crate::config::mix(theme.surface, theme.foreground, 28),
            text: theme.foreground,
            quiet: theme.subtext(),
            accent: theme.primary(),
            success: theme.ink(theme.palette[2]),
            warning: theme.ink(theme.palette[3]),
            danger: theme.ink(theme.palette[1]),
            dark: luminance(theme.background) < 0.5,
            font: font.family.clone().into(),
        }
    }

    fn kit(&self) -> KitTheme {
        let color = |value: u32| -> Hsla { rgb(value).into() };
        let mut colors = ThemeColor::default();
        colors.background = color(self.canvas);
        colors.popover = color(self.card);
        colors.border = color(self.outline);
        colors.foreground = color(self.text);
        colors.muted_foreground = color(self.quiet);
        colors.primary = color(self.accent);
        colors.success = color(self.success);
        colors.warning = color(self.warning);
        colors.danger = color(self.danger);
        let mut theme = KitTheme::from(&colors);
        theme.mode = if self.dark {
            ThemeMode::Dark
        } else {
            ThemeMode::Light
        };
        theme.font_family = self.font.clone();
        theme
    }
}

fn luminance(color: u32) -> f32 {
    let channel = |shift: u32| ((color >> shift) & 0xff) as f32 / 255.;
    0.2126 * channel(16) + 0.7152 * channel(8) + 0.0722 * channel(0)
}

thread_local! {
    /// The gpui-kit theme last made, kept out of the global between uses.
    static KIT: RefCell<Option<(Palette, KitTheme)>> = const { RefCell::new(None) };
}

/// Runs `paint` with gpui-kit's global theme made from `palette`, then puts
/// back the theme that was there, if any.
fn themed<R>(
    palette: &Palette,
    window: &mut Window,
    cx: &mut App,
    paint: impl FnOnce(&mut Window, &mut App) -> R,
) -> R {
    let kit = KIT
        .take()
        .filter(|(made, _)| made == palette)
        .map_or_else(|| palette.kit(), |(_, kit)| kit);
    let previous = cx
        .has_global::<KitTheme>()
        .then(|| cx.remove_global::<KitTheme>());
    cx.set_global(kit);
    let result = paint(window, cx);
    let kit = cx.remove_global::<KitTheme>();
    if let Some(previous) = previous {
        cx.set_global(previous);
    }
    KIT.set(Some((palette.clone(), kit)));
    result
}

/// `chart` as a picture at most `most_height` tall.
pub(crate) fn picture(chart: Rc<Chart>, palette: Palette, most_height: f32) -> Picture {
    Picture {
        chart,
        palette,
        most_height,
    }
}

pub(crate) struct Picture {
    chart: Rc<Chart>,
    palette: Palette,
    most_height: f32,
}

impl IntoElement for Picture {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

impl Element for Picture {
    type RequestLayoutState = Option<Arc<Layout>>;
    type PrepaintState = Option<AnyElement>;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Option<Arc<Layout>>) {
        let font = self.palette.font.clone();
        let chart = self.chart.clone();
        let layout = themed(&self.palette, window, cx, |window, cx| {
            chart.layout(&font, window, cx)
        });
        // It could not be laid out: nothing this frame, its code the next.
        let Some(layout) = layout else {
            return (window.request_layout(Style::default(), [], cx), None);
        };
        let (width, height) = natural(&layout);
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.aspect_ratio = Some(width / height);
        style.max_size.height = px(height.min(self.most_height).max(LEAST_HEIGHT)).into();
        style.min_size.height = px(LEAST_HEIGHT).into();
        (window.request_layout(style, [], cx), Some(layout))
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        layout: &mut Option<Arc<Layout>>,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<AnyElement> {
        let layout = layout.as_ref()?;
        let mut picture = moonframe_diagram::view::picture(
            self.chart.diagram(),
            layout.clone(),
            f32::from(bounds.size.height),
        );
        themed(&self.palette, window, cx, |window, cx| {
            picture.prepaint_as_root(
                bounds.origin,
                bounds.size.map(AvailableSpace::Definite),
                window,
                cx,
            );
        });
        Some(picture)
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut Option<Arc<Layout>>,
        picture: &mut Option<AnyElement>,
        window: &mut Window,
        cx: &mut App,
    ) {
        if let Some(picture) = picture {
            themed(&self.palette, window, cx, |window, cx| {
                picture.paint(window, cx)
            });
        }
    }
}

/// A layout's size with the picture's margin, never zero.
fn natural(layout: &Layout) -> (f32, f32) {
    (
        (layout.bounds.w + MARGIN * 2.).max(1.),
        (layout.bounds.h + MARGIN * 2.).max(1.),
    )
}
