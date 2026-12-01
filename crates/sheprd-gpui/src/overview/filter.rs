//! Showing one host's agents: a chip per host whose agents the page lists,
//! above the list, that narrows the list, the board, and the summary to that
//! host. The activity bar's counts stay those of every host.

use super::{Row, Sections, State};
use crate::{SheprdWindow, devices_overview::Look, i18n::fl};
use gpui::{prelude::*, *};

/// How tall a host chip is.
const CHIP_HEIGHT: f32 = 24.;

impl Sections {
    /// Keeps only the rows of the host `endpoint`.
    pub(crate) fn only_host(&mut self, endpoint: &str) {
        let keep = |row: &Row| row.endpoint == endpoint;
        self.pinned.retain(keep);
        self.needs.retain(keep);
        self.working.retain(keep);
        self.ready.retain(keep);
        self.idle.retain(keep);
        self.long_idle.retain(keep);
        self.snoozed.retain(|(row, _)| keep(row));
        self.settled.retain(keep);
    }

    /// Each host with rows, in the order rows arrived, with how many of its
    /// agents are not idle.
    fn hosts(&self) -> Vec<(String, String, usize)> {
        let mut hosts: Vec<(String, String, usize)> = Vec::new();
        let rows = self
            .active(true)
            .chain(self.snoozed.iter().map(|(row, _)| row))
            .chain(&self.settled);
        for row in rows {
            let busy = usize::from(row.state != State::Idle);
            match hosts
                .iter_mut()
                .find(|(endpoint, ..)| *endpoint == row.endpoint)
            {
                Some(host) => host.2 += busy,
                None => hosts.push((row.endpoint.clone(), row.host.clone(), busy)),
            }
        }
        hosts
    }
}

impl SheprdWindow {
    /// The page's sections as it shows them: only the chosen host's rows.
    pub(super) fn overview_page_sections(&self, cx: &App) -> Sections {
        let mut sections = self.overview_sections(cx);
        if let Some(endpoint) = &self.overview.host_filter {
            sections.only_host(endpoint);
        }
        sections
    }

    /// The chips over the list, when agents run on more than one host or
    /// one is chosen.
    pub(super) fn overview_host_filter(
        &self,
        look: &Look,
        every: &Sections,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let hosts = every.hosts();
        let chosen = self.overview.host_filter.as_deref();
        if hosts.len() < 2 && chosen.is_none() {
            return None;
        }
        let theme = look.theme;
        let chip = |id: String, on: bool| {
            let selector = id.clone();
            div()
                .id(SharedString::from(id))
                .debug_selector(move || selector.clone())
                .h(px(CHIP_HEIGHT))
                .px_3()
                .flex()
                .items_center()
                .gap_2()
                .rounded_full()
                .border_1()
                .border_color(rgb(if on { theme.foreground } else { theme.active }))
                .text_color(rgb(if on {
                    theme.foreground
                } else {
                    theme.subtext()
                }))
                .cursor_pointer()
                .hover(|style| style.bg(rgb(theme.active)))
        };
        let mut bar = div()
            .debug_selector(|| "overview-host-filter".into())
            .flex_none()
            .px_5()
            .py_2()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_2()
            .border_b_1()
            .border_color(rgb(theme.active))
            .text_size(look.small())
            .child(
                chip("overview-host-filter-all".into(), chosen.is_none())
                    .child(fl!("overview-all-hosts"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.choose_overview_host(None, cx);
                    })),
            );
        for (endpoint, label, busy) in hosts {
            let on = chosen == Some(endpoint.as_str());
            let id = format!("overview-host-filter-{endpoint}");
            bar = bar.child(
                chip(id, on)
                    .child(crate::icons::icon("icons/computer.svg", 11., theme.muted))
                    .child(label)
                    .when(busy > 0, |chip| {
                        chip.child(div().text_color(rgb(theme.muted)).child(busy.to_string()))
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let choice = (!on).then(|| endpoint.clone());
                        this.choose_overview_host(choice, cx);
                    })),
            );
        }
        Some(bar)
    }

    fn choose_overview_host(&mut self, endpoint: Option<String>, cx: &mut Context<Self>) {
        self.overview.host_filter = endpoint;
        // A selection or inspected row of another host is out of sight now.
        self.overview.selection.clear();
        self.overview.batch_menu = false;
        let sections = self.overview_page_sections(cx);
        if self.inspected_row(&sections).is_none() {
            self.close_overview_inspector(cx);
        }
        cx.notify();
    }
}
