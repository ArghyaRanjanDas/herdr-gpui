//! Shared row and control builders for the Settings pages. Pure rendering:
//! they take the theme and return elements; state and saves stay on the view.
// i18n: migrated
use crate::direction::Logical;
use crate::{
    config::{Theme, corners},
    i18n::fl,
};
use gpui::{prelude::*, *};
use std::rc::Rc;

mod number;
mod popover;
mod swatches;
pub(in crate::settings_window) use number::{
    Look, Number, NumberChange, NumberEdit, Unit, number, parse_number,
};
pub(in crate::settings_window) use popover::{Dropdown, dropdown};
pub(in crate::settings_window) use swatches::{
    HostColorChange, parse_hex_input, swatch, swatch_row,
};

pub(in crate::settings_window) const ROW_HEIGHT: f32 = 38.;

/// Where a setting is stored: Herdr's own config, which its terminal client
/// reads too, or Sheprd's file, which only this app reads. The tags name
/// the apps rather than the files, since that is what decides who sees it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::settings_window) enum Source {
    Herdr,
    Sheprd,
}

pub(in crate::settings_window) fn source_color(theme: &Theme, source: Source) -> u32 {
    match source {
        Source::Herdr => theme.ink(0x8fb8d9),
        Source::Sheprd => theme.ink(0xc9b26f),
    }
}

pub(in crate::settings_window) fn tag(theme: &Theme, source: Source) -> Div {
    let label = match source {
        Source::Herdr => fl!("settings-source-herdr"),
        Source::Sheprd => fl!("settings-source-herdr-ui"),
    };
    let color = source_color(theme, source);
    div()
        .text_size(px(9.))
        .line_height(px(13.))
        .px(px(5.))
        .rounded(px(corners::SMALL))
        .border_1()
        .border_color(rgb(theme.active))
        .text_color(rgb(color))
        .font_weight(FontWeight::MEDIUM)
        .child(label)
}

pub(in crate::settings_window) fn section(
    theme: &Theme,
    title: &str,
    tag_source: Option<Source>,
) -> Div {
    div()
        .row()
        .items_center()
        .gap(px(6.))
        .mt(px(18.))
        .mb(px(6.))
        .px(px(4.))
        .text_size(px(11.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(theme.subtext()))
        .child(title.to_uppercase())
        .children(tag_source.map(|source| tag(theme, source)))
}

/// An inset macOS-style grouped card holding related settings rows.
/// Deliberately omits `overflow_hidden` so dropdown popovers inside rows are
/// never clipped.
pub(in crate::settings_window) fn card(theme: &Theme) -> Div {
    div()
        .flex()
        .flex_col()
        .min_w_0()
        .rounded(px(10.))
        .border_1()
        .border_color(rgb(theme.active))
        .bg(rgb(theme.surface))
        .px(px(14.))
        .py(px(2.))
}

/// Wraps a sequence of [`Row`]s in a grouped [`card`], omitting the trailing
/// divider on the final row.
pub(in crate::settings_window) fn rows_card(theme: &Theme, rows: Vec<Row>) -> Div {
    let total = rows.len();
    let mut group = card(theme);
    for (index, mut row) in rows.into_iter().enumerate() {
        if index + 1 == total {
            row = row.last();
        }
        group = group.child(row);
    }
    group
}

/// A Settings section heading over an inset grouped [`card`] for form content.
pub(in crate::settings_window) struct SectionCard {
    wrapper: Div,
    header: Div,
    body: Div,
}

impl SectionCard {
    pub(in crate::settings_window) fn new(theme: &Theme, title: &str) -> Self {
        Self {
            wrapper: div().flex().flex_col().min_w_0(),
            header: section(theme, title, None),
            body: card(theme).gap(px(10.)).py(px(12.)),
        }
    }

    pub(in crate::settings_window) fn relative(mut self) -> Self {
        self.wrapper = self.wrapper.relative();
        self
    }

    pub(in crate::settings_window) fn debug_selector(
        mut self,
        f: impl FnOnce() -> String + 'static,
    ) -> Self {
        self.wrapper = self.wrapper.debug_selector(f);
        self
    }
}

impl ParentElement for SectionCard {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.body.extend(elements);
    }
}

impl IntoElement for SectionCard {
    type Element = Div;

    fn into_element(self) -> Div {
        self.wrapper.child(self.header).child(self.body)
    }
}

/// A macOS-style color-coded rounded squircle icon badge (`size` px square).
pub(in crate::settings_window) fn squircle(icon_path: &'static str, fill: u32, size: f32) -> Div {
    let radius = if size >= 34. { 10. } else { 6. };
    let glyph = (size * 0.58).round();
    div()
        .size(px(size))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(radius))
        .bg(rgb(fill))
        .child(
            svg()
                .path(icon_path)
                .size(px(glyph))
                .flex_none()
                .text_color(rgb(0xffffff)),
        )
}

/// Top hero header card for a top-level Settings pane: squircle badge, title,
/// and short description.
pub(in crate::settings_window) fn hero(
    theme: &Theme,
    icon_path: &'static str,
    fill: u32,
    title: impl Into<SharedString>,
    lead: Option<String>,
) -> Div {
    div()
        .debug_selector(|| "settings-pane-hero".into())
        .row()
        .items_center()
        .gap(px(12.))
        .p(px(12.))
        .mb(px(6.))
        .rounded(px(12.))
        .border_1()
        .border_color(rgb(theme.active))
        .bg(rgb(theme.surface))
        .child(squircle(icon_path, fill, 36.))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(
                    div()
                        .text_size(px(15.))
                        .line_height(px(21.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(theme.foreground))
                        .child(title.into()),
                )
                .children(lead.map(|lead| {
                    div()
                        .text_size(px(12.))
                        .line_height(px(17.))
                        .text_color(rgb(theme.subtext()))
                        .child(lead)
                })),
        )
}

/// A clickable macOS drill-down row (`›`) inside a grouped card.
#[allow(clippy::too_many_arguments)]
pub(in crate::settings_window) fn nav_row(
    theme: &Theme,
    id: impl Into<SharedString>,
    icon_path: &'static str,
    fill: u32,
    title: impl Into<SharedString>,
    description: Option<String>,
    summary: Option<String>,
    last: bool,
) -> Stateful<Div> {
    let id = id.into();
    let title = title.into();
    let selector = id.clone();
    div()
        .id(ElementId::Name(id))
        .debug_selector(move || selector.to_string())
        .role(Role::Button)
        .aria_label(title.clone())
        .row()
        .items_center()
        .gap(px(12.))
        .min_h(px(44.))
        .py(px(8.))
        .when(!last, |row| {
            row.border_b_1().border_color(rgb(theme.active))
        })
        .cursor_pointer()
        .hover(|row| row.bg(rgb(theme.active)))
        .child(squircle(icon_path, fill, 24.))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .text_size(px(12.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgb(theme.foreground))
                        .child(title),
                )
                .children(description.map(|text| {
                    div()
                        .text_size(px(11.))
                        .line_height(px(15.))
                        .text_color(rgb(theme.subtext()))
                        .child(text)
                })),
        )
        .child(
            div()
                .row()
                .items_center()
                .gap(px(6.))
                .flex_none()
                .children(summary.map(|text| {
                    div()
                        .text_size(px(11.))
                        .text_color(rgb(theme.subtext()))
                        .child(text)
                }))
                .child(
                    svg()
                        .path("icons/chevron-right.svg")
                        .size(px(14.))
                        .flex_none()
                        .text_color(rgb(theme.muted)),
                ),
        )
}

pub(in crate::settings_window) struct Row {
    theme: Theme,
    id: SharedString,
    title: SharedString,
    description: Option<SharedString>,
    tag: Option<Source>,
    disabled: Option<SharedString>,
    controls: Vec<AnyElement>,
    /// The color of a status dot before the title.
    dot: Option<u32>,
    /// Omits the bottom divider when this row is the last item in a card.
    last: bool,
    /// Places controls below the full-width title and description so wide
    /// controls (such as multi-option segmented strips) never squeeze text.
    stacked: bool,
}

pub(in crate::settings_window) fn row(
    theme: &Theme,
    id: impl Into<SharedString>,
    title: impl Into<SharedString>,
) -> Row {
    Row {
        theme: theme.clone(),
        id: id.into(),
        title: title.into(),
        description: None,
        tag: None,
        disabled: None,
        controls: Vec::new(),
        dot: None,
        last: false,
        stacked: false,
    }
}

impl Row {
    pub(in crate::settings_window) fn description(mut self, text: impl Into<SharedString>) -> Self {
        self.description = Some(text.into());
        self
    }
    /// A status dot before the title, in `color`. The description says the
    /// same in words: the color alone never carries the state.
    pub(in crate::settings_window) fn dot(mut self, color: u32) -> Self {
        self.dot = Some(color);
        self
    }
    pub(in crate::settings_window) fn tag(mut self, source: Source) -> Self {
        self.tag = Some(source);
        self
    }
    /// Dims the row's text and shows `reason` in place of the description.
    /// Its controls dim themselves when the caller builds them disabled.
    pub(in crate::settings_window) fn disabled(mut self, reason: impl Into<SharedString>) -> Self {
        self.disabled = Some(reason.into());
        self
    }
    pub(in crate::settings_window) fn control(mut self, control: impl IntoElement) -> Self {
        self.controls.push(control.into_any_element());
        self
    }
    /// Omits the trailing divider for the final row inside a grouped card.
    pub(in crate::settings_window) fn last(mut self) -> Self {
        self.last = true;
        self
    }
    /// Places the row's controls beneath its full-width label and description.
    pub(in crate::settings_window) fn stacked(mut self) -> Self {
        self.stacked = true;
        self
    }
    /// A switch, named for a screen reader by the row's title.
    pub(in crate::settings_window) fn switch(self, switch: Stateful<Div>) -> Self {
        let title = self.title.clone();
        self.control(switch.aria_label(title))
    }
}

/// A row is a group named by its title, with its description as the help a
/// screen reader reads after it, so its unnamed controls are heard in context.
impl IntoElement for Row {
    type Element = Stateful<Div>;
    fn into_element(self) -> Stateful<Div> {
        let id = self.id.clone();
        let title = self.title.clone();
        let help = self.disabled.clone().or_else(|| self.description.clone());
        self.into_div()
            .id(ElementId::Name(format!("{id}-row").into()))
            .role(Role::Group)
            .aria_label(title)
            .when_some(help, |row, help| row.aria_description(help))
    }
}

impl Row {
    /// The row without its group, for a caller that makes the whole row one
    /// control, as search results do.
    pub(in crate::settings_window) fn into_div(self) -> Div {
        let theme = &self.theme;
        let id = self.id.clone();
        let title_id = format!("{id}-title");
        let desc_id = format!("{id}-description");
        let tag_id = format!("{id}-tag");
        let dot_id = format!("{id}-dot");
        let dimmed = self.disabled.is_some();
        let tracked = id.clone();
        let reason_id = format!("{id}-reason");
        // A disabled row shows its reason instead of the description.
        let (description, desc_id) = match self.disabled {
            Some(reason) => (Some(reason), reason_id),
            None => (self.description, desc_id),
        };
        let text =
            div()
                .when(!self.stacked, |text| text.flex_1())
                .min_w_0()
                .when(dimmed, |text| text.opacity(0.5))
                .child(
                    div()
                        .debug_selector(move || title_id.clone())
                        .row()
                        .items_center()
                        .gap(px(6.))
                        .text_size(px(12.))
                        .font_weight(FontWeight::MEDIUM)
                        .children(self.dot.map(|color| {
                            div()
                                .debug_selector(move || dot_id.clone())
                                .flex_none()
                                .size(px(8.))
                                .rounded_full()
                                .bg(rgb(color))
                        }))
                        .child(self.title)
                        .children(self.tag.map(|source| {
                            tag(theme, source).debug_selector(move || tag_id.clone())
                        })),
                )
                .children(description.map(|text| {
                    div()
                        .debug_selector(move || desc_id.clone())
                        .text_size(px(11.))
                        .line_height(px(15.))
                        .text_color(rgb(theme.subtext()))
                        .child(text)
                }));
        let controls = if self.stacked {
            div()
                .row()
                .flex_wrap()
                .items_center()
                .gap(px(8.))
                .min_w_0()
                .children(self.controls)
        } else {
            div()
                .row()
                .items_center()
                .gap(px(8.))
                .flex_none()
                .children(self.controls)
        };
        div()
            .debug_selector(move || id.to_string())
            .relative()
            .when(self.stacked, |row| {
                row.flex().flex_col().gap(px(8.)).py(px(8.))
            })
            .when(!self.stacked, |row| {
                row.row().items_center().gap(px(16.)).py(px(6.))
            })
            .min_h(px(ROW_HEIGHT))
            .when(!self.last, |row| {
                row.border_b_1().border_color(rgb(theme.active))
            })
            .child(super::search::track_bounds(tracked))
            // Only the text dims: a control a disabled row cannot use is
            // built disabled and dims itself, and GPUI multiplies nested
            // opacity, so dimming the whole row would show it at 25 %.
            .child(text)
            .child(controls)
    }
}

/// The switch track alone; the row carries the label.
pub(in crate::settings_window) fn toggle(
    theme: &Theme,
    id: impl Into<SharedString>,
    checked: bool,
    enabled: bool,
) -> Stateful<Div> {
    let id = id.into();
    let track = crate::toggles::switch(theme, 20., checked)
        .id(ElementId::Name(id.clone()))
        .debug_selector(move || id.to_string())
        .role(Role::Switch)
        .aria_toggled(if checked {
            Toggled::True
        } else {
            Toggled::False
        });
    crate::accessibility::disabled(track, !enabled)
        .when(enabled, |track| track.cursor_pointer())
        .when(!enabled, |track| track.opacity(0.5))
}

/// A bordered text button; the caller adds `.on_click` when it is enabled.
pub(in crate::settings_window) fn button(
    theme: &Theme,
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    enabled: bool,
) -> Stateful<Div> {
    let id = id.into();
    let label = label.into();
    let button = div()
        .id(ElementId::Name(id.clone()))
        .debug_selector(move || id.to_string())
        .role(Role::Button)
        .aria_label(label.clone());
    crate::accessibility::disabled(button, !enabled)
        .flex_none()
        .whitespace_nowrap()
        .px(px(10.))
        .py(px(3.))
        .rounded(px(corners::CONTROL))
        .border_1()
        .border_color(rgb(theme.active))
        .bg(rgb(theme.surface))
        .when(enabled, |button| {
            button
                .cursor_pointer()
                .hover(|style| style.bg(rgb(theme.active)))
        })
        .when(!enabled, |button| button.opacity(0.5))
        .child(label)
}

/// An accent-filled primary action button; the caller adds `.on_click` when enabled.
pub(in crate::settings_window) fn primary_button(
    theme: &Theme,
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    enabled: bool,
) -> Stateful<Div> {
    let id = id.into();
    let label = label.into();
    let fill = theme.primary();
    let hover = crate::config::mix(fill, theme.background, 15);
    let button = div()
        .id(ElementId::Name(id.clone()))
        .debug_selector(move || id.to_string())
        .role(Role::Button)
        .aria_label(label.clone());
    crate::accessibility::disabled(button, !enabled)
        .flex_none()
        .whitespace_nowrap()
        .px(px(14.))
        .py(px(5.))
        .rounded(px(corners::CONTROL))
        .border_1()
        .border_color(rgb(fill))
        .bg(rgb(fill))
        .text_size(px(12.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(rgb(theme.text_on(fill)))
        .when(enabled, |button| {
            button
                .cursor_pointer()
                .hover(move |style| style.bg(rgb(hover)))
        })
        .when(!enabled, |button| button.opacity(0.5))
        .child(label)
}

pub(in crate::settings_window) fn segmented<T: Copy + PartialEq + 'static>(
    theme: &Theme,
    id: &'static str,
    options: &[(T, impl Clone + Into<SharedString>)],
    selected: Option<T>,
    enabled: bool,
    on_pick: impl Fn(T, &mut Window, &mut App) + 'static,
) -> Div {
    let names = options
        .iter()
        .map(|(_, label)| Some(label.clone().into()))
        .collect();
    let options = options
        .iter()
        .map(|(value, label)| (*value, label.clone().into().into_any_element()))
        .collect();
    segments(
        theme,
        id,
        (options, names),
        selected,
        enabled,
        |_| true,
        on_pick,
    )
}

/// Like [`segmented`], with an element per segment (e.g. coloured status marks).
/// `live` says which segments respond while the strip is enabled; the others
/// are dimmed and ignore clicks. Only tests build one now.
#[cfg(test)]
pub(in crate::settings_window) fn segmented_elements<T: Copy + PartialEq + 'static>(
    theme: &Theme,
    id: &'static str,
    options: Vec<(T, AnyElement)>,
    selected: Option<T>,
    enabled: bool,
    live: impl Fn(T) -> bool,
    on_pick: impl Fn(T, &mut Window, &mut App) + 'static,
) -> Div {
    let names = vec![None; options.len()];
    segments(
        theme,
        id,
        (options, names),
        selected,
        enabled,
        live,
        on_pick,
    )
}

/// The strip itself: each segment a radio button, named by `names` where
/// its element is more than plain text.
fn segments<T: Copy + PartialEq + 'static>(
    theme: &Theme,
    id: &'static str,
    (options, names): (Vec<(T, AnyElement)>, Vec<Option<SharedString>>),
    selected: Option<T>,
    enabled: bool,
    live: impl Fn(T) -> bool,
    on_pick: impl Fn(T, &mut Window, &mut App) + 'static,
) -> Div {
    let on_pick = Rc::new(on_pick);
    div()
        .row()
        .flex_wrap()
        .max_w_full()
        .p(px(2.))
        .rounded(px(corners::CONTROL))
        .border_1()
        .border_color(rgb(theme.active))
        .bg(rgb(theme.surface))
        .when(!enabled, |strip| strip.opacity(0.5))
        .children(options.into_iter().zip(names).enumerate().map(
            |(index, ((value, label), name))| {
                let on = selected == Some(value);
                let segment_live = enabled && live(value);
                let on_pick = on_pick.clone();
                let segment = div()
                    .id((id, index))
                    .role(Role::RadioButton)
                    .when_some(name, |segment, name| segment.aria_label(name))
                    .aria_toggled(if on { Toggled::True } else { Toggled::False });
                crate::accessibility::disabled(segment, !segment_live)
                    .debug_selector(move || format!("{id}-{index}"))
                    .px(px(10.))
                    .py(px(3.))
                    .rounded(px(corners::SMALL))
                    .whitespace_nowrap()
                    .text_color(rgb(if on {
                        theme.foreground
                    } else {
                        theme.subtext()
                    }))
                    .when(on, |seg| seg.bg(rgb(theme.active)))
                    .when(enabled && !segment_live, |seg| seg.opacity(0.5))
                    .when(segment_live, |seg| seg.cursor_pointer())
                    .when(segment_live && !on, move |seg| {
                        seg.on_click(move |_, window, cx| on_pick(value, window, cx))
                    })
                    .child(label)
            },
        ))
}

#[cfg(test)]
mod tests;
