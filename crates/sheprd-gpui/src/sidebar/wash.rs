//! A host's colour over its rows. The config file names a colour per host;
//! painted faintly behind the host's header, its workspace rows, and its
//! agents' rows, it lets a long list read by colour. Selecting a workspace
//! can raise its host's wash and quiet the other hosts, so the active
//! machine stands out from the ones it shares the sidebar with.

use super::layout::SidebarLook;
use crate::config::{SelectMode, SidebarStyle, Theme};
use crate::direction::Logical;
use gpui::{Div, InteractiveElement, ParentElement, Styled, div, px, rgba};

/// Alpha of a host's colour over rows at rest: a tint, never a fill, so
/// `theme.foreground` text stays legible on it in any theme.
pub(super) const REST_ALPHA: u32 = 0x1a;
/// Alpha over the selected host's rows in the group modes.
pub(super) const SELECTED_ALPHA: u32 = 0x38;
/// Opacity of every row on a host that is not selected in `group-dim`.
const DIM_OPACITY: f32 = 0.55;

/// A colour and how strongly it shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) struct Wash {
    pub(super) color: u32,
    pub(super) alpha: u32,
}

/// What one host's rows get: a wash, a dimming, both, or neither.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(super) struct HostMark {
    pub(super) wash: Option<Wash>,
    pub(super) dim: bool,
}

impl crate::SheprdWindow {
    /// Resolve row colors for this sidebar pass. A host color distinguishes
    /// devices only while at least two enabled devices share the current scope.
    pub(super) fn sidebar_host_marks(
        &self,
    ) -> impl Fn(&crate::endpoint::Endpoint, bool) -> HostMark + '_ {
        let multiple = self
            .endpoints
            .iter()
            .filter(|endpoint| endpoint.enabled && self.device_visible(&endpoint.id))
            .nth(1)
            .is_some();
        move |endpoint, selected| {
            if multiple && endpoint.enabled {
                HostMark::resolve(
                    &self.config.sidebar_style,
                    &endpoint.label,
                    selected,
                    &self.theme,
                )
            } else {
                HostMark::default()
            }
        }
    }
}

impl HostMark {
    /// The opacity of the host's rows.
    pub(super) fn opacity(self) -> f32 {
        if self.dim { DIM_OPACITY } else { 1. }
    }

    /// The mark for the host named `label`, given whether it holds the
    /// selected workspace. In `row` mode only configured colours show. The
    /// group modes raise the selected host's wash, with the theme's active
    /// colour standing in when no colour was configured, so the mode works
    /// without one; `group-dim` also quiets every other host.
    pub(super) fn resolve(
        style: &SidebarStyle,
        label: &str,
        selected: bool,
        theme: &Theme,
    ) -> Self {
        let configured = style.hosts.get(label).copied();
        let rest = configured.map(|color| Wash {
            color,
            alpha: REST_ALPHA,
        });
        match style.select {
            SelectMode::Row => Self {
                wash: rest,
                dim: false,
            },
            SelectMode::Group | SelectMode::GroupDim if selected => Self {
                wash: Some(Wash {
                    color: configured.unwrap_or(theme.active),
                    alpha: SELECTED_ALPHA,
                }),
                dim: false,
            },
            SelectMode::Group => Self {
                wash: rest,
                dim: false,
            },
            SelectMode::GroupDim => Self {
                wash: rest,
                dim: true,
            },
        }
    }

    /// The row's wash layer and dimming. The layer is absolutely positioned
    /// and inset like the highlight; [`SidebarLook::washed`] decides which
    /// of the two paints on top. The row's content paints over both.
    pub(super) fn apply<E: ParentElement + Styled>(
        &self,
        row: E,
        key: &str,
        look: &SidebarLook,
    ) -> E {
        let row = if self.dim {
            row.opacity(DIM_OPACITY)
        } else {
            row
        };
        match self.wash {
            Some(wash) => row.child(layer(
                key,
                wash,
                (look.inset(), look.spacing() / 2., look.density.radius),
            )),
            None => row,
        }
    }

    /// Carry an edge-to-edge row's tint into the margin above it. The gap
    /// stays outside the clickable row and rounded cards retain their gutters.
    pub(super) fn gap(self, height: f32, look: &SidebarLook) -> Option<Div> {
        let wash = self.wash?;
        (height > 0. && look.inset() == 0. && look.spacing() == 0.).then(|| {
            div()
                .absolute()
                .inset_s(px(0.))
                .inset_e(px(0.))
                .top(px(-height))
                .h(px(height))
                .bg(rgba((wash.color << 8) | wash.alpha))
        })
    }

    /// As [`Self::apply`] for a row that is already its own card, such as
    /// orca's: the wash fills the card inside its corners.
    pub(super) fn fill<E: ParentElement + Styled>(&self, card: E, key: &str, radius: f32) -> E {
        let card = if self.dim {
            card.opacity(DIM_OPACITY)
        } else {
            card
        };
        match self.wash {
            Some(wash) => card.child(layer(key, wash, (0., 0., radius))),
            None => card,
        }
    }
}

/// The wash as a layer `inset` from the row's sides, `edge` from its top and
/// bottom, with `radius` corners.
fn layer(key: &str, wash: Wash, (inset, edge, radius): (f32, f32, f32)) -> Div {
    div()
        .debug_selector(|| format!("wash-{key}"))
        .absolute()
        .inset_s(px(inset))
        .inset_e(px(inset))
        .top(px(edge))
        .bottom(px(edge))
        .rounded(px(radius))
        .bg(rgba((wash.color << 8) | wash.alpha))
}
