//! Drawing the Ports section: header with search, scope tabs, and Refresh;
//! sortable dense table with collapsible Desktop Apps and System groups; and
//! a resizable right-hand inspector pane when a row is selected.
// i18n: migrated

use super::{
    Category, Listener, PortKey, Report, SUPPORTED, Scope, Sort, YELLOW,
    filter::ScopeCounts,
    row::{
        ACTIONS_COMPACT_W, ACTIONS_W, CPU_COMPACT_W, CPU_W, MEM_COMPACT_W, MEM_W, PORT_COMPACT_W,
        PORT_W, UPTIME_W,
    },
};
use crate::{
    NavigationTarget, SheprdWindow,
    config::{corners, mix},
    direction::Logical,
    fonts::StyledFont,
    i18n::{Localize, fl},
    listening_ports::Link,
    orchestrator::{Look, pane},
    sidebar::ActivityPanel,
    usage::Host,
    window::Flash,
};
use gpui::{prelude::*, *};
use sheprd_control_protocol::protocol::hosts::PortAction;
use std::{
    path::Path,
    time::{Duration, SystemTime},
};

/// Viewport width below which the table drops secondary columns so rows fit
/// cleanly without horizontal overflow.
const COMPACT_WIDTH: f32 = 760.;

/// The Herdr workspace whose pane started a listener on this computer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Owned {
    pub endpoint: String,
    pub workspace: String,
    /// The workspace's name as the sidebar shows it.
    pub label: String,
}

/// `5m`, `2h 3m`, `4d 1h`: compact uptime for table cells and metrics cards.
pub(super) fn short_uptime_text(uptime: Duration) -> SharedString {
    let seconds = uptime.as_secs();
    let (days, hours, minutes) = (seconds / 86_400, seconds / 3600 % 24, seconds / 60 % 60);
    match (days, hours) {
        (0, 0) => fl!("local-ports-uptime-minutes", minutes = minutes),
        (0, _) => fl!("local-ports-uptime-hours", hours = hours, minutes = minutes),
        _ => fl!("local-ports-uptime-days", days = days, hours = hours),
    }
    .into()
}

fn report_text(report: Report) -> Option<SharedString> {
    let done = match report.action? {
        PortAction::Stop => fl!("local-ports-report-stop", count = report.done),
        PortAction::Pause => fl!("local-ports-report-pause", count = report.done),
        PortAction::Resume => fl!("local-ports-report-resume", count = report.done),
    };
    let mut text = done.to_string();
    for extra in [
        (report.killed > 0).then(|| fl!("local-ports-report-killed", count = report.killed)),
        (report.gone > 0).then(|| fl!("local-ports-report-gone", count = report.gone)),
        (report.failed > 0).then(|| fl!("local-ports-report-failed", count = report.failed)),
    ]
    .into_iter()
    .flatten()
    {
        text.push(' ');
        text.push_str(&extra);
    }
    Some(text.into())
}

struct Entry<'a> {
    listener: &'a Listener,
    owner: Option<Owned>,
    category: Category,
}

impl SheprdWindow {
    fn local_ports_look(&self) -> Look {
        Look {
            theme: self.theme.clone(),
            ui: self.config.ui.clone(),
            mono: self.config.terminal.clone(),
        }
    }

    /// The workspace of a daemon on this computer that started the listening
    /// process `pid`, as the workspace chips found it.
    pub(crate) fn local_port_owner(&self, pid: u32) -> Option<Owned> {
        self.endpoints
            .iter()
            .enumerate()
            .filter(|(_, endpoint)| {
                endpoint.enabled && Host::of(&endpoint.connection.target) == Some(Host::Local)
            })
            .find_map(|(index, endpoint)| {
                let daemon = crate::listening_ports::Daemon::of(&endpoint.connection.target)?;
                let workspace = self.listening_ports.workspace_of(&daemon, pid)?;
                let live = if index == self.selected_endpoint {
                    &self.live
                } else {
                    &endpoint.live
                };
                let label = live
                    .snapshot
                    .as_ref()
                    .and_then(|snapshot| {
                        snapshot
                            .workspaces
                            .iter()
                            .find(|known| known.workspace_id == workspace)
                    })
                    .map_or_else(|| workspace.to_owned(), |known| known.label.clone());
                Some(Owned {
                    endpoint: endpoint.id.clone(),
                    workspace: workspace.to_owned(),
                    label,
                })
            })
    }

    /// Opens a listener's page: in a browser tab of the workspace that
    /// started it, else in the system's browser.
    pub(super) fn open_listener_page(
        &mut self,
        listener: &Listener,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(url) = listener.url() else {
            return;
        };
        match self.local_port_owner(listener.identity.pid) {
            Some(owned) => {
                self.open_port_link(
                    &owned.endpoint,
                    &owned.workspace,
                    &Link::Page(url),
                    true,
                    window,
                    cx,
                );
            }
            None => cx.open_url(url.as_str()),
        }
    }

    pub(super) fn jump_to_port_workspace(
        &mut self,
        owned: &Owned,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_activity_panel(ActivityPanel::Workspaces, window, cx);
        self.activity.return_to = Some(ActivityPanel::Ports);
        self.navigate_endpoint(
            &owned.endpoint,
            NavigationTarget::Workspace(&owned.workspace),
            cx,
        );
        cx.notify();
    }

    pub(super) fn copy_local_port_text(&mut self, text: String, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        self.show_flash(Flash::success(fl!("local-ports-copied")), cx);
    }

    pub(super) fn resume_local_port(&mut self, listener: &Listener, cx: &mut Context<Self>) {
        if let Err(error) = self
            .local_ports
            .signal(PortAction::Resume, vec![listener.identity])
        {
            self.local_error = Some(error.localize());
        }
        cx.notify();
    }

    pub(super) fn toggle_local_port_inspector(&mut self, key: PortKey, cx: &mut Context<Self>) {
        if self.local_ports.selected == Some(key) {
            self.local_ports.selected = None;
        } else {
            self.local_ports.selected = Some(key);
        }
        cx.notify();
    }

    pub(super) fn close_local_port_inspector(&mut self, cx: &mut Context<Self>) {
        if self.local_ports.selected.take().is_some() {
            cx.notify();
        }
    }

    fn sort_entries<'a>(&self, entries: &mut [Entry<'a>]) {
        let sort = self.local_ports.sort;
        entries
            .sort_by(|a, b| super::compare(a.listener, a.category, b.listener, b.category, sort));
    }

    pub(crate) fn render_local_ports_section(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let look = self.local_ports_look();
        let theme = &look.theme;
        let now = SystemTime::now();
        let home = std::env::var_os("HOME").map(std::path::PathBuf::from);
        let listing = self.local_ports.listing();

        let (entries, counts, selected_entry) = match listing {
            Some(listeners) => {
                let mut matched = Vec::with_capacity(listeners.len());
                let mut counts = ScopeCounts::default();
                let mut selected_entry: Option<(Listener, Option<Owned>, Category)> = None;
                for listener in listeners {
                    let owner = self.local_port_owner(listener.identity.pid);
                    let category = listener.category(owner.is_some());
                    if self.local_ports.selected == Some(listener.key()) {
                        selected_entry = Some((listener.clone(), owner.clone(), category));
                    }
                    if !self
                        .local_ports_search
                        .matches(listener, owner.as_ref(), home.as_deref())
                    {
                        continue;
                    }
                    counts.total += 1;
                    if listener.exposed() {
                        counts.exposed += 1;
                    }
                    match category {
                        Category::Dev => counts.dev += 1,
                        Category::App => counts.apps += 1,
                        Category::System => counts.system += 1,
                    }
                    matched.push(Entry {
                        listener,
                        owner,
                        category,
                    });
                }
                self.sort_entries(&mut matched);
                (Some(matched), Some(counts), selected_entry)
            }
            None => (None, None, None),
        };

        let viewport_w = f32::from(window.viewport_size().width);
        let sidebar_w = self.sidebar_column_width(viewport_w).unwrap_or(0.);
        let section_w = (viewport_w - sidebar_w).max(0.);
        // Compact columns + comfortable room for process names + row padding & gaps.
        let min_table_w = look.column(PORT_COMPACT_W)
            + look.column(120.)
            + look.column(CPU_COMPACT_W)
            + look.column(MEM_COMPACT_W)
            + ACTIONS_COMPACT_W
            + 48.;
        let split_fits = section_w >= min_table_w + pane::PANE_MIN;
        let max_pane_w = (section_w - min_table_w).max(pane::PANE_MIN);
        let inspector_w = self
            .local_ports
            .pane_width
            .clamp(pane::PANE_MIN, max_pane_w);
        let table_w = if selected_entry.is_some() && split_fits {
            (section_w - inspector_w).max(0.)
        } else {
            section_w
        };
        let compact = table_w < COMPACT_WIDTH;

        let content: AnyElement = match selected_entry {
            Some((listener, owner, category)) if !split_fits => self
                .render_local_port_inspector(
                    &listener,
                    owner.as_ref(),
                    category,
                    now,
                    home.as_deref(),
                    &look,
                    cx,
                )
                .into_any_element(),
            Some((listener, owner, category)) => {
                let table_pane = self.render_local_ports_table_pane(
                    entries.as_deref(),
                    compact,
                    now,
                    home.as_deref(),
                    &look,
                    cx,
                );
                div()
                    .id("local-ports-split")
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .on_drag_move(cx.listener(
                        move |this, event: &DragMoveEvent<pane::PaneDrag>, window, cx| {
                            match pane::Resize::of(event, window) {
                                pane::Resize::Close => this.close_local_port_inspector(cx),
                                pane::Resize::Width(width) => {
                                    this.local_ports.pane_width =
                                        width.clamp(pane::PANE_MIN, max_pane_w);
                                    cx.notify();
                                }
                            }
                        },
                    ))
                    .child(table_pane)
                    .child(
                        div()
                            .debug_selector(|| "local-ports-inspector-pane".into())
                            .flex_none()
                            .w(px(inspector_w))
                            .h_full()
                            .flex()
                            .child(pane::handle(theme, "local-ports-pane-handle"))
                            .child(self.render_local_port_inspector(
                                &listener,
                                owner.as_ref(),
                                category,
                                now,
                                home.as_deref(),
                                &look,
                                cx,
                            )),
                    )
                    .into_any_element()
            }
            None => self
                .render_local_ports_table_pane(
                    entries.as_deref(),
                    compact,
                    now,
                    home.as_deref(),
                    &look,
                    cx,
                )
                .into_any_element(),
        };

        div()
            .id("local-ports-section")
            .debug_selector(|| "local-ports-section".into())
            .flex()
            .flex_col()
            .flex_1()
            .size_full()
            .min_w_0()
            .min_h_0()
            .bg(rgb(theme.background))
            .text_color(rgb(theme.foreground))
            .text_size(look.size())
            .child(self.local_ports_header(counts, &look, window, cx))
            .child(content)
            .into_any_element()
    }

    fn render_local_ports_table_pane(
        &self,
        entries: Option<&[Entry<'_>]>,
        compact: bool,
        now: SystemTime,
        home: Option<&Path>,
        look: &Look,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = &look.theme;
        let mut notices = div().flex().flex_col();
        let notice_row = |text: SharedString, color: u32, selector: &'static str| {
            div()
                .debug_selector(move || selector.into())
                .px_5()
                .py_3()
                .text_color(rgb(color))
                .child(text)
        };
        if !SUPPORTED {
            notices = notices.child(notice_row(
                fl!("local-ports-unsupported").into(),
                theme.muted,
                "local-ports-unsupported",
            ));
        } else if let Some(error) = self.local_ports.error() {
            notices = notices.child(notice_row(
                fl!("local-ports-failed", error = error).into(),
                look.hue(YELLOW),
                "local-ports-error",
            ));
        }
        if let Some(text) = self.local_ports.report().and_then(report_text) {
            notices = notices.child(notice_row(text, theme.muted, "local-ports-report"));
        }

        let mut rows = div().flex().flex_col();
        let has_listing = self.local_ports.listing().is_some();
        let has_rows = match (self.local_ports.listing(), entries) {
            (None, _) if SUPPORTED && self.local_ports.error().is_none() => {
                rows = rows.child(notice_row(
                    fl!("local-ports-reading").into(),
                    theme.muted,
                    "local-ports-reading",
                ));
                false
            }
            (Some([]), _) => {
                rows = rows.child(notice_row(
                    fl!("local-ports-empty").into(),
                    theme.muted,
                    "local-ports-empty",
                ));
                false
            }
            (Some(_), Some(entries)) => {
                let drawn =
                    self.fill_local_port_rows(&mut rows, entries, compact, now, home, look, cx);
                if drawn == 0 {
                    rows = rows.child(notice_row(
                        fl!("local-ports-no-match").into(),
                        theme.muted,
                        "local-ports-no-match",
                    ));
                }
                true
            }
            _ => false,
        };

        div()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .flex()
            .flex_col()
            .when(has_listing && has_rows, |pane| {
                pane.child(self.local_ports_table_header(compact, look, cx))
            })
            .child(
                div()
                    .id("local-ports-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.local_ports.scroll)
                    .child(notices)
                    .child(rows),
            )
    }

    #[allow(clippy::too_many_arguments)]
    fn fill_local_port_rows(
        &self,
        rows: &mut Div,
        entries: &[Entry<'_>],
        compact: bool,
        now: SystemTime,
        home: Option<&Path>,
        look: &Look,
        cx: &mut Context<Self>,
    ) -> usize {
        let scope = self.local_ports.scope;
        let searching = self.local_ports_search.active();
        let mut index = 0usize;

        let mut push_row = |rows: &mut Div, entry: &Entry<'_>, cx: &mut Context<Self>| {
            let selected = self.local_ports.selected == Some(entry.listener.key());
            let row = self.local_port_row(
                index,
                entry.listener,
                entry.category,
                entry.owner.clone(),
                selected,
                compact,
                now,
                home,
                look,
                cx,
            );
            index += 1;
            *rows = std::mem::replace(rows, div()).child(row);
        };

        if scope != Scope::Smart {
            for entry in entries {
                let keep = match scope {
                    Scope::Smart => true,
                    Scope::Dev => entry.category == Category::Dev,
                    Scope::Exposed => entry.listener.exposed(),
                    Scope::Apps => entry.category == Category::App,
                    Scope::System => entry.category == Category::System,
                };
                if keep {
                    push_row(rows, entry, cx);
                }
            }
            return index;
        }

        let dev: Vec<&Entry<'_>> = entries
            .iter()
            .filter(|entry| entry.category == Category::Dev)
            .collect();
        let apps: Vec<&Entry<'_>> = entries
            .iter()
            .filter(|entry| entry.category == Category::App)
            .collect();
        let system: Vec<&Entry<'_>> = entries
            .iter()
            .filter(|entry| entry.category == Category::System)
            .collect();

        for entry in &dev {
            push_row(rows, entry, cx);
        }

        let mut dividers = 0usize;
        if !apps.is_empty() {
            let collapsed = self.local_ports.apps_collapsed && !searching;
            dividers += 1;
            let divider = self.section_divider(
                "local-ports-apps",
                fl!("local-ports-group-apps"),
                apps.len(),
                Some(fl!("local-ports-group-apps-hint")),
                collapsed,
                compact,
                look,
                cx.listener(|this, _, _, cx| {
                    this.local_ports.apps_collapsed = !this.local_ports.apps_collapsed;
                    cx.notify();
                }),
            );
            *rows = std::mem::replace(rows, div()).child(divider);
            if !collapsed {
                for entry in &apps {
                    push_row(rows, entry, cx);
                }
            }
        }

        if !system.is_empty() {
            let collapsed = self.local_ports.system_collapsed && !searching;
            dividers += 1;
            let divider = self.section_divider(
                "local-ports-system",
                fl!("local-ports-system"),
                system.len(),
                collapsed.then(|| fl!("local-ports-collapsed-hint")),
                collapsed,
                compact,
                look,
                cx.listener(|this, _, _, cx| {
                    this.local_ports.system_collapsed = !this.local_ports.system_collapsed;
                    cx.notify();
                }),
            );
            *rows = std::mem::replace(rows, div()).child(divider);
            if !collapsed {
                for entry in &system {
                    push_row(rows, entry, cx);
                }
            }
        }

        index + dividers
    }

    #[allow(clippy::too_many_arguments)]
    fn section_divider(
        &self,
        id: &'static str,
        title: String,
        count: usize,
        hint: Option<String>,
        collapsed: bool,
        compact: bool,
        look: &Look,
        on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Stateful<Div> {
        let theme = &look.theme;
        let border = mix(theme.background, theme.active, 55);
        let chevron = if collapsed {
            "icons/chevron-right.svg"
        } else {
            "icons/chevron-down.svg"
        };
        div()
            .id(id)
            .debug_selector(move || id.into())
            .px(px(if compact { 12. } else { 20. }))
            .py(px(6.))
            .bg(rgb(theme.surface))
            .hover(|style| style.bg(rgb(theme.active)))
            .border_b_1()
            .border_color(rgb(border))
            .row()
            .items_center()
            .gap(px(6.))
            .cursor_pointer()
            .text_size(look.tiny())
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(rgb(theme.muted))
            .child(look.icon(chevron, 12., theme.muted))
            .child(title)
            .child(
                div()
                    .text_font(&look.mono)
                    .font_weight(FontWeight::NORMAL)
                    .child(format!("· {count}")),
            )
            .child(div().flex_1())
            .when(!compact, |bar| {
                bar.children(hint.map(|hint| {
                    div()
                        .font_weight(FontWeight::NORMAL)
                        .text_color(rgb(mix(theme.background, theme.muted, 78)))
                        .child(hint)
                }))
            })
            .on_click(on_click)
    }

    fn local_ports_header(
        &self,
        counts: Option<ScopeCounts>,
        look: &Look,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = &look.theme;
        let search = &self.local_ports_search;
        search.input.update(cx, |input, cx| {
            input.set_appearance(look.ui.clone(), look.theme.clone(), cx);
        });
        let focused = search.input.read(cx).focus.is_focused(window);
        let typed = search.active();
        let search_field = look
            .search_frame("local-ports-search", focused)
            .debug_selector(|| "local-ports-search".into())
            .min_w(px(140.))
            .max_w(px(260.))
            .child(div().flex_1().min_w_0().child(search.input.clone()))
            .when(typed, |field| {
                field.child(
                    look.icon_button(
                        "local-ports-search-clear",
                        "icons/close.svg",
                        fl!("local-ports-search-clear"),
                    )
                    .debug_selector(|| "local-ports-search-clear".into())
                    .on_click(cx.listener(|this, _, window, cx| {
                        let input = this.local_ports_search.input.clone();
                        input.update(cx, |input, cx| input.clear(cx));
                        window.focus(&input.read(cx).focus.clone(), cx);
                    })),
                )
            });

        let summary = counts.map(|counts| {
            fl!(
                "local-ports-summary",
                dev = counts.dev,
                total = counts.total
            )
        });

        let top_row = div()
            .row()
            .flex_wrap()
            .items_center()
            .gap_3()
            .child(
                div()
                    .text_size(px(look.ui.size + 3.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(fl!("local-ports-title")),
            )
            .children(summary.map(|summary| {
                div()
                    .text_size(look.small())
                    .text_color(rgb(theme.muted))
                    .child(summary)
            }))
            .child(div().flex_1())
            .when(SUPPORTED, |row| row.child(search_field))
            .when(SUPPORTED, |row| {
                row.child(
                    self.local_ports_button(
                        "local-ports-refresh".into(),
                        fl!("local-ports-refresh").into(),
                    )
                    .child(look.icon("icons/refresh.svg", 12., theme.subtext()))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.local_ports.retry();
                        cx.notify();
                    })),
                )
            });

        let tabs = counts.map(|counts| {
            let mut row = div().row().flex_wrap().items_center().gap_1();
            for scope in Scope::ALL {
                let on = self.local_ports.scope == scope;
                let key = scope.key();
                let selector = format!("local-ports-scope-{key}");
                let count = counts.of(scope);
                row = row.child(
                    div()
                        .id(SharedString::from(selector.clone()))
                        .debug_selector(move || selector.clone())
                        .h(px(26.))
                        .px(px(9.))
                        .rounded(px(corners::CONTROL))
                        .border_1()
                        .border_color(rgb(if on { theme.active } else { theme.background }))
                        .when(on, |tab| tab.bg(rgb(theme.surface)))
                        .hover(|style| style.bg(rgb(theme.surface)))
                        .row()
                        .items_center()
                        .gap(px(6.))
                        .cursor_pointer()
                        .text_size(look.small())
                        .when(on, |tab| {
                            tab.font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(theme.foreground))
                        })
                        .when(!on, |tab| tab.text_color(rgb(theme.subtext())))
                        .whitespace_nowrap()
                        .child(scope.label())
                        .child(
                            div()
                                .px(px(5.))
                                .rounded_full()
                                .bg(rgb(if on { theme.background } else { theme.surface }))
                                .text_font(&look.mono)
                                .text_size(look.tiny())
                                .text_color(rgb(if on { theme.foreground } else { theme.muted }))
                                .child(count.to_string()),
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.local_ports.scope = scope;
                            cx.notify();
                        })),
                );
            }
            row
        });

        div()
            .debug_selector(|| "local-ports-header".into())
            .flex_none()
            .px_5()
            .py_3()
            .flex()
            .flex_col()
            .gap_2()
            .border_b_1()
            .border_color(rgb(theme.active))
            .child(top_row)
            .children(tabs)
    }

    fn local_ports_table_header(&self, compact: bool, look: &Look, cx: &mut Context<Self>) -> Div {
        let theme = &look.theme;
        let sort_header = |sort: Sort, key: &'static str, label: String, right: bool| {
            let on = self.local_ports.sort == sort;
            let selector = format!("local-ports-sort-{key}");
            div()
                .id(SharedString::from(selector.clone()))
                .debug_selector(move || selector.clone())
                .row()
                .items_center()
                .when(right, |el| el.justify_end())
                .gap(px(3.))
                .cursor_pointer()
                .text_color(rgb(if on { theme.foreground } else { theme.muted }))
                .hover(|style| style.text_color(rgb(theme.foreground)))
                .child(label)
                .when(on, |el| {
                    el.child(look.icon("icons/chevron-down.svg", 10., theme.foreground))
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.local_ports.sort = sort;
                    cx.notify();
                }))
        };

        div()
            .debug_selector(|| "local-ports-thead".into())
            .flex_none()
            .px(px(if compact { 12. } else { 20. }))
            .py(px(6.))
            .bg(rgb(theme.surface))
            .border_b_1()
            .border_color(rgb(theme.active))
            .row()
            .items_center()
            .gap(px(if compact { 6. } else { 10. }))
            .text_size(look.tiny())
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(rgb(theme.muted))
            .child(
                div()
                    .flex_none()
                    .w(px(if compact {
                        look.column(PORT_COMPACT_W)
                    } else {
                        look.column(PORT_W)
                    }))
                    .child(sort_header(
                        Sort::Port,
                        "port",
                        fl!("local-ports-sort-port"),
                        false,
                    )),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(fl!("local-ports-column-process")),
            )
            .when(!compact, |row| {
                row.child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(fl!("local-ports-column-context")),
                )
            })
            .child(
                div()
                    .flex_none()
                    .row()
                    .items_center()
                    .gap(px(if compact { 6. } else { 10. }))
                    .child(
                        div()
                            .flex_none()
                            .w(px(if compact {
                                look.column(CPU_COMPACT_W)
                            } else {
                                look.column(CPU_W)
                            }))
                            .child(sort_header(
                                Sort::Cpu,
                                "cpu",
                                fl!("local-ports-sort-cpu"),
                                true,
                            )),
                    )
                    .child(
                        div()
                            .flex_none()
                            .w(px(if compact {
                                look.column(MEM_COMPACT_W)
                            } else {
                                look.column(MEM_W)
                            }))
                            .child(sort_header(
                                Sort::Memory,
                                "memory",
                                fl!("local-ports-sort-memory"),
                                true,
                            )),
                    ),
            )
            .when(!compact, |row| {
                row.child(
                    div()
                        .flex_none()
                        .w(px(look.column(UPTIME_W)))
                        .row()
                        .justify_end()
                        .child(fl!("local-ports-column-uptime")),
                )
            })
            .child(
                div()
                    .flex_none()
                    .w(px(if compact {
                        ACTIONS_COMPACT_W
                    } else {
                        ACTIONS_W
                    }))
                    .row()
                    .justify_end()
                    .child(fl!("local-ports-column-actions")),
            )
    }

    pub(super) fn local_ports_button(
        &self,
        id: SharedString,
        label: SharedString,
    ) -> Stateful<Div> {
        self.local_ports_button_in(id, label, self.theme.active)
    }

    pub(super) fn local_ports_button_in(
        &self,
        id: SharedString,
        label: SharedString,
        hover_bg: u32,
    ) -> Stateful<Div> {
        let theme = &self.theme;
        let selector = id.to_string();
        div()
            .id(id)
            .debug_selector(move || selector.clone())
            .flex_none()
            .px(px(10.))
            .h(px(26.))
            .row()
            .items_center()
            .gap(px(5.))
            .rounded(px(corners::CONTROL))
            .border_1()
            .border_color(rgb(theme.active))
            .cursor_pointer()
            .hover(move |style| style.bg(rgb(hover_bg)))
            .text_size(px(self.config.ui.size - 1.))
            .whitespace_nowrap()
            .child(label)
    }
}
