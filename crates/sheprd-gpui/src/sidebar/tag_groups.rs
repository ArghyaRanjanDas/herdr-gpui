//! Devices grouped by tag: the switch over the list, which narrows it to one
//! tag, and the section heading above each group.

use super::{HOST_ARROW_WIDTH, label_text, layout::SidebarLook, line_height, scaled};
use crate::{
    SheprdWindow,
    config::corners,
    device_tags::{Daemon, DeviceTags, Tags},
    i18n::fl,
};
use gpui::{prelude::*, *};

/// The ANSI colors a tag takes, leaving out green, which says online.
const HUES: [usize; 4] = [3, 4, 5, 6];

/// A tag's color: from its letters, so it is the same on every machine.
pub(super) fn tag_color(theme: &crate::config::Theme, tag: &str) -> u32 {
    let sum: usize = tag.to_lowercase().bytes().map(usize::from).sum();
    let hue = theme.palette[HUES[sum % HUES.len()]];
    theme.ink(crate::config::mix(theme.foreground, hue, 44))
}

/// A section's key among the folds: tags match whatever their case.
fn fold_key(section: Option<&str>) -> Option<String> {
    section.map(str::to_lowercase)
}

/// Whether two devices list together: `work` and `Work` are one section.
pub(super) fn same_section(one: Option<&str>, other: Option<&str>) -> bool {
    match (one, other) {
        (Some(one), Some(other)) => sheprd_remote_control::control::tags::same(one, other),
        (None, None) => true,
        _ => false,
    }
}

fn in_use(tags: &Tags, tag: &str) -> bool {
    tags.all()
        .iter()
        .any(|known| sheprd_remote_control::control::tags::same(known, tag))
}

/// Whether the switch shows: with one tag, its sections already say it all.
fn switchable(tags: &[&str]) -> bool {
    tags.len() > 1
}

/// Whether `filter` can no longer be cleared, its switch or segment gone.
pub(super) fn filter_stale(tags: &Tags, filter: &str) -> bool {
    !switchable(&tags.all()) || !in_use(tags, filter)
}

impl SheprdWindow {
    /// Follows the tags as they change: a filter with no segment left to
    /// clear it would stay on.
    pub(crate) fn observe_device_tags(cx: &mut Context<Self>) -> Subscription {
        cx.observe_global::<DeviceTags>(|this, cx| {
            this.device_tags = DeviceTags::current(cx);
            let stale = this
                .device_tag_filter
                .as_deref()
                .is_some_and(|filter| filter_stale(&this.device_tags, filter));
            if stale {
                this.device_tag_filter = None;
            }
            // A tag that comes back later starts open, not hiding its devices.
            let tags = this.device_tags.clone();
            this.device_tag_folds
                .retain(|fold| fold.as_deref().is_none_or(|tag| in_use(&tags, tag)));
            cx.notify();
        })
    }

    /// Tells the tags, shortcuts, relay sharing, and fleet which devices this
    /// window can reach now: this computer, and every remote host connected
    /// through Herdr 1 or herdr-core, so no exchange waits on one that is away.
    pub(crate) fn reach_device_tags(&self, cx: &mut Context<Self>) {
        let reachable = self.reachable_daemons(|host| self.core_terminals.is_connected(host));
        // The same computers keep the text shortcuts.
        crate::text_shortcuts::Store::reach(cx, &reachable);
        // And their favorite agents.
        crate::agent_favorites::AgentFavorites::reach(cx, &reachable);
        // And what was read of them.
        crate::agent_read::AgentRead::reach(cx, &reachable);
        // And hear which relays this computer listens on.
        let window = cx.entity_id();
        crate::relay_sharing::RelaySharing::reach(cx, window, &reachable);
        // And carry the fleet's log to those in it.
        // By the names Devices shows: a computer paired nearby is reached
        // through a relay address nobody would recognise.
        let names = self
            .endpoints
            .iter()
            .filter(|endpoint| reachable.contains_key(&endpoint.id))
            .map(|endpoint| (endpoint.id.clone(), endpoint.label.clone()))
            .collect();
        crate::fleet::Fleet::reach(cx, window, &reachable, &names);
        DeviceTags::reach(cx, reachable);
    }

    pub(super) fn reachable_daemons(
        &self,
        core_connected: impl Fn(&crate::core_terminals::Host) -> bool,
    ) -> std::collections::BTreeMap<String, Daemon> {
        self.endpoints
            .iter()
            .enumerate()
            .filter_map(|(index, endpoint)| {
                if endpoint.id == crate::endpoint::LOCAL {
                    return Some((endpoint.id.clone(), Daemon::Local));
                }
                let live = if index == self.selected_endpoint {
                    &self.live
                } else {
                    &endpoint.live
                };
                let target = &endpoint.connection.target;
                let remote = crate::automations::Machine::of(target)
                    .is_some_and(|machine| !machine.is_local());
                let core = crate::core_terminals::Host::Remote(crate::browser::scope(endpoint));
                let connected = live.status.is_connected() || core_connected(&core);
                (endpoint.enabled && connected && remote)
                    .then(|| (endpoint.id.clone(), Daemon::Remote(target.clone())))
            })
            .collect()
    }

    /// Lists only `tag`'s devices, from the top, as a device scope does.
    fn set_device_tag_filter(&mut self, tag: Option<String>, cx: &mut Context<Self>) {
        self.device_tag_filter = tag;
        for scroll in &self.sidebar_scroll {
            scroll.set_offset(Point::default());
        }
        for revealed in &self.sidebar_revealed {
            revealed.set(None);
        }
        self.sidebar_pin_reveal.set(None);
        cx.notify();
    }

    /// The switch over the device list, while there are tags to choose from.
    pub(super) fn tag_switch(&self, cx: &mut Context<Self>) -> Option<Div> {
        let tags = self.device_tags.all();
        if !switchable(&tags) {
            return None;
        }
        let segments = std::iter::once(None)
            .chain(tags.into_iter().map(Some))
            .map(|tag| self.tag_segment(tag, cx));
        Some(
            div()
                .debug_selector(|| "device-tag-switch".into())
                .flex()
                .flex_none()
                .flex_wrap()
                .mx_2()
                .mt_2()
                .mb_2()
                .p(px(2.))
                .rounded(px(corners::CONTROL))
                .bg(rgb(self.theme.active))
                .children(segments),
        )
    }

    fn tag_segment(&self, tag: Option<&str>, cx: &mut Context<Self>) -> Stateful<Div> {
        let font = &self.config.sidebar;
        let active = self.device_tag_filter.as_deref() == tag;
        let paused = tag.is_some_and(|tag| self.tag_all_paused(tag));
        let label: SharedString = tag
            .map_or_else(|| fl!("device-tags-all"), str::to_owned)
            .into();
        let chosen = tag.map(str::to_owned);
        let name = format!("device-tag-segment-{}", tag.unwrap_or_default());
        div()
            .id(SharedString::from(name.clone()))
            .debug_selector(move || name.clone())
            .role(Role::Button)
            .aria_label(label.clone())
            .flex()
            .flex_grow(1.)
            .justify_center()
            .min_w_0()
            .px(px(6.))
            .py(px(2.))
            .rounded(px(corners::SMALL))
            .text_size(px(font.size - 1.))
            .truncate()
            .when(paused && !active, |segment| {
                segment.text_color(rgb(self.theme.muted))
            })
            .when(active, |segment| {
                segment
                    .bg(rgb(self.theme.surface))
                    .font_weight(FontWeight::SEMIBOLD)
            })
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| {
                this.set_device_tag_filter(chosen.clone(), cx);
            }))
            .child(label)
    }

    /// Whether `tag` has at least one pausable device and all of them are
    /// paused.
    fn tag_all_paused(&self, tag: &str) -> bool {
        let mut any = false;
        for endpoint in &self.endpoints {
            if self.device_tags.has(&endpoint.id, tag) && self.device_pausable(&endpoint.id) {
                any = true;
                if !self.device_paused(&endpoint.id) {
                    return false;
                }
            }
        }
        any
    }

    /// Pausable devices currently listed under `section`.
    fn tag_section_pausable(&self, section: Option<&str>) -> Vec<String> {
        let filter = self.device_tag_filter.as_deref();
        self.endpoints
            .iter()
            .filter(|endpoint| self.device_visible(&endpoint.id))
            .filter(|endpoint| {
                same_section(self.device_tags.section(&endpoint.id, filter), section)
            })
            .filter(|endpoint| self.device_pausable(&endpoint.id))
            .map(|endpoint| endpoint.id.clone())
            .collect()
    }

    /// Pauses every pausable device listed in `section`, or resumes them all
    /// when every one of them is already paused.
    fn toggle_tag_section_paused(&mut self, section: Option<&str>, cx: &mut Context<Self>) {
        let ids = self.tag_section_pausable(section);
        if ids.is_empty() {
            return;
        }
        let all_paused = ids.iter().all(|id| self.device_paused(id));
        self.set_devices_paused(&ids, !all_paused, cx);
    }

    /// Whether `id` is in a section folded away. Without tags there are no
    /// sections, so a fold left on Untagged hides nothing.
    pub(super) fn device_tag_folded(&self, id: &str) -> bool {
        self.device_tags.any()
            && self.device_tag_folds.contains(&fold_key(
                self.device_tags
                    .section(id, self.device_tag_filter.as_deref()),
            ))
    }

    /// Folds or unfolds a section, as a host's arrow does its workspaces.
    fn toggle_device_tag_fold(&mut self, key: Option<String>, cx: &mut Context<Self>) {
        if !self.device_tag_folds.remove(&key) {
            self.device_tag_folds.insert(key);
        }
        cx.notify();
    }

    /// The heading above a section of `count` devices, which folds it and
    /// pauses or resumes its pausable devices as a group. `None` is Untagged.
    pub(super) fn tag_section(
        &self,
        tag: Option<&str>,
        count: usize,
        look: SidebarLook,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let font = &self.config.sidebar;
        let theme = &self.theme;
        let color = tag.map_or(theme.muted, |tag| tag_color(theme, tag));
        let label = tag.map_or_else(|| fl!("device-tags-untagged"), str::to_owned);
        let name = format!("device-tag-section-{}", tag.unwrap_or_default());
        let dot = scaled(font, 7.);
        let arrow = format!("device-tag-arrow-{}", tag.unwrap_or_default());
        let key = fold_key(tag);
        let folded = self.device_tag_folds.contains(&key);
        let spoken = if folded {
            fl!("device-tags-folded", group = label.as_str())
        } else {
            label.clone()
        };
        let pausable = self.tag_section_pausable(tag);
        let all_paused = !pausable.is_empty() && pausable.iter().all(|id| self.device_paused(id));
        let heading_color = if all_paused && pausable.len() == count {
            theme.muted
        } else {
            color
        };
        let height = line_height(font) + 4.;
        let pause_button = (!pausable.is_empty()).then(|| {
            let size = scaled(font, 18.).min(height - 2.);
            let icon = scaled(font, 11.);
            let pause_name = format!("device-tag-pause-{}", tag.unwrap_or_default());
            let pause_label: SharedString = if all_paused {
                fl!("device-tags-resume-group", group = label.as_str())
            } else {
                fl!("device-tags-pause-group", group = label.as_str())
            }
            .into();
            let hint = pause_label.clone();
            let (foreground, surface) = (theme.foreground, theme.surface);
            let section = tag.map(str::to_owned);
            let button = div()
                .id(SharedString::from(pause_name.clone()))
                .debug_selector(move || pause_name.clone());
            self.sidebar_button(button, pause_label)
                .flex_none()
                .size(px(size))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(corners::SMALL))
                .cursor_pointer()
                .hover(|style| style.bg(rgb(theme.active)))
                .tooltip(move |_, cx| {
                    cx.new(|_| crate::usage::Hint {
                        text: hint.clone(),
                        foreground,
                        surface,
                    })
                    .into()
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.toggle_tag_section_paused(section.as_deref(), cx);
                }))
                .child(
                    svg()
                        .path(if all_paused {
                            "icons/play.svg"
                        } else {
                            "icons/pause.svg"
                        })
                        .size(px(icon))
                        .text_color(rgb(if all_paused {
                            theme.subtext()
                        } else {
                            theme.muted
                        })),
                )
        });
        div()
            .id(SharedString::from(name.clone()))
            .debug_selector(move || name.clone())
            .role(Role::Button)
            .aria_label(SharedString::from(spoken))
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| {
                this.toggle_device_tag_fold(key.clone(), cx);
            }))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(look.density.host_gap()))
            .px(px(look.content_x()))
            .pt_1()
            .h(px(height))
            .text_size(px(font.size - 2.))
            // The host's arrow, in its place and at its size, over the
            // heading's smaller text.
            .child(
                div()
                    .debug_selector(move || arrow.clone())
                    .flex_none()
                    .w(px(scaled(font, HOST_ARROW_WIDTH)))
                    .text_size(px(font.size))
                    .text_color(rgb(theme.foreground))
                    .child(label_text(if folded {
                        crate::direction::glyph("\u{25b8}")
                    } else {
                        "\u{25be}"
                    })),
            )
            .child(
                div()
                    .flex_none()
                    .size(px(dot))
                    .rounded_full()
                    .bg(rgb(heading_color)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(heading_color))
                    .child(label.to_uppercase()),
            )
            .child(
                div()
                    .flex_none()
                    .text_color(rgb(theme.subtext()))
                    .child(count.to_string()), // i18n: data
            )
            .children(pause_button)
    }

    /// How many listed devices share `section`.
    pub(super) fn tag_section_count(&self, section: Option<&str>) -> usize {
        let filter = self.device_tag_filter.as_deref();
        self.endpoints
            .iter()
            .filter(|endpoint| self.device_visible(&endpoint.id))
            .filter(|endpoint| {
                same_section(self.device_tags.section(&endpoint.id, filter), section)
            })
            .count()
    }
}
