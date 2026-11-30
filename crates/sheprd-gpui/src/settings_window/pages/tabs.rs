//! Tabs & panes: tab layout and bar, closing confirmations, pane focus and
//! session restore.
// i18n: migrated
use super::{SettingsWindow, on_value, ui};
use crate::{
    config::{TabLayoutMode, TerminalBackend, preferences::Preference},
    herdr_settings::{Edit, TabBarPosition},
    i18n::fl,
    settings_window::remote_history::HostState,
};
use gpui::{prelude::*, *};

/// The scrollback sizes offered for Herdr 2 terminals; the config file may
/// name any other within `config::HERDR_2_SCROLLBACK_RANGE`.
const SCROLLBACK_CHOICES: [u32; 4] = [1_000, 10_000, 50_000, 100_000];

impl SettingsWindow {
    pub(in crate::settings_window) fn render_tabs(&self, cx: &mut Context<Self>) -> Div {
        let theme = &self.theme;
        let ready = self.controls_shared_ready();
        let shared = self.shared.as_ref();
        let position = shared.map(|shared| shared.tab_bar_position);
        let hide = shared.is_some_and(|shared| shared.hide_tab_bar_when_single_tab);
        let history = shared.is_some_and(|shared| shared.pane_history);
        let layouts: Vec<_> = TabLayoutMode::ALL
            .iter()
            .map(|&mode| (mode, mode.label()))
            .collect();
        let open = !self.quitting && self.closing.is_none();
        let layout_card = ui::card(theme)
            .child(
                ui::row(theme, "tabs-layout", fl!("settings-tabs-layout"))
                    .description(fl!("settings-tabs-layout-description"))
                    .stacked()
                    .control(ui::segmented(
                        theme,
                        "tabs-layout-control",
                        &layouts,
                        Some(self.config.tab_layout),
                        open,
                        on_value(cx, |this, mode, _, cx| {
                            this.save_preference(Preference::TabLayout(mode), cx)
                        }),
                    )),
            )
            .child(
                ui::row(theme, "tabs-agent-title", fl!("settings-tabs-agent-title"))
                    .description(fl!("settings-tabs-agent-title-description"))
                    .switch(self.preference_toggle(
                        "tabs-agent-title-toggle",
                        self.config.tab_labels.agent_title,
                        Preference::TabAgentTitle(!self.config.tab_labels.agent_title),
                        cx,
                    )),
            )
            .child(
                ui::row(
                    theme,
                    "tabs-terminal-backend",
                    fl!("settings-tabs-terminal-backend"),
                )
                .control(ui::segmented(
                    theme,
                    "tabs-terminal-backend-control",
                    &[
                        (TerminalBackend::Herdr, fl!("settings-tabs-backend-herdr")),
                        (TerminalBackend::Core, fl!("settings-tabs-backend-core")),
                        #[cfg(feature = "tmux")]
                        (TerminalBackend::Tmux, fl!("settings-tabs-backend-tmux")),
                    ],
                    Some(self.config.terminal_backend),
                    open,
                    on_value(cx, |this, choice, _, cx| {
                        this.save_preference(Preference::TerminalBackend(choice), cx)
                    }),
                )),
            )
            .child(
                ui::row(
                    theme,
                    "tabs-herdr-2-scrollback",
                    fl!("settings-tabs-herdr-2-scrollback"),
                )
                .description(fl!("settings-tabs-herdr-2-scrollback-description"))
                .stacked()
                .last()
                .control(ui::segmented(
                    theme,
                    "tabs-herdr-2-scrollback-control",
                    &SCROLLBACK_CHOICES.map(|lines| {
                        (
                            lines,
                            fl!("settings-tabs-herdr-2-scrollback-lines", lines = lines),
                        )
                    }),
                    u32::try_from(self.config.herdr_2_scrollback)
                        .ok()
                        .filter(|lines| SCROLLBACK_CHOICES.contains(lines)),
                    open,
                    on_value(cx, |this, lines, _, cx| {
                        this.save_preference(Preference::Herdr2Scrollback(lines), cx)
                    }),
                )),
            );
        let tab_bar_card = ui::card(theme)
            .child(
                self.gate_shared(ui::row(
                    theme,
                    "tabs-position",
                    fl!("settings-tabs-position"),
                ))
                .control(ui::segmented(
                    theme,
                    "tabs-position-control",
                    &[
                        (TabBarPosition::Top, fl!("settings-tabs-position-top")),
                        (TabBarPosition::Bottom, fl!("settings-tabs-position-bottom")),
                    ],
                    position,
                    ready,
                    on_value(cx, |this, choice, _, cx| {
                        this.save_shared(Edit::TabBarPosition(choice), cx)
                    }),
                )),
            )
            .child(
                self.gate_shared(ui::row(
                    theme,
                    "tabs-hide-single",
                    fl!("settings-tabs-hide-single"),
                ))
                .last()
                .switch(
                    ui::toggle(theme, "tabs-hide-single-toggle", hide, ready).when(
                        ready,
                        |toggle| {
                            toggle.on_click(cx.listener(move |this, _, _, cx| {
                                this.save_shared(Edit::HideSingleTabBar(!hide), cx)
                            }))
                        },
                    ),
                ),
            );
        let closing_card = ui::card(theme)
            .child(
                ui::row(theme, "tabs-confirm-tab", fl!("settings-tabs-confirm-tab")).switch(
                    self.preference_toggle(
                        "tabs-confirm-tab-toggle",
                        self.config.confirm_close_tab,
                        Preference::ConfirmCloseTab(!self.config.confirm_close_tab),
                        cx,
                    ),
                ),
            )
            .child(
                ui::row(
                    theme,
                    "tabs-confirm-pane",
                    fl!("settings-tabs-confirm-pane"),
                )
                .switch(self.preference_toggle(
                    "tabs-confirm-pane-toggle",
                    self.config.confirm_close_pane,
                    Preference::ConfirmClosePane(!self.config.confirm_close_pane),
                    cx,
                )),
            )
            .child(
                ui::row(
                    theme,
                    "tabs-confirm-workspace",
                    fl!("settings-tabs-confirm-workspace"),
                )
                .switch(self.preference_toggle(
                    "tabs-confirm-workspace-toggle",
                    self.config.confirm_close_workspace,
                    Preference::ConfirmCloseWorkspace(!self.config.confirm_close_workspace),
                    cx,
                )),
            )
            .child(
                ui::row(theme, "tabs-undo-close", fl!("settings-tabs-undo-close"))
                    .description(fl!("settings-tabs-undo-close-description"))
                    .last()
                    .switch(self.preference_toggle(
                        "tabs-undo-close-toggle",
                        self.config.undo_close_tab.enabled,
                        Preference::UndoCloseTab(!self.config.undo_close_tab.enabled),
                        cx,
                    )),
            );
        let panes_card = ui::card(theme).child(
            ui::row(
                theme,
                "tabs-focus-follows-mouse",
                fl!("settings-tabs-focus-follows-mouse"),
            )
            .description(fl!("settings-tabs-focus-follows-mouse-description"))
            .last()
            .switch(self.preference_toggle(
                "tabs-focus-follows-mouse-toggle",
                self.config.focus_follows_mouse,
                Preference::FocusFollowsMouse(!self.config.focus_follows_mouse),
                cx,
            )),
        );
        let hosts = self.remote_history.hosts();
        let mut restore_card = ui::card(theme).child(
            self.gate_shared(
                ui::row(
                    theme,
                    "tabs-pane-history",
                    fl!("settings-tabs-pane-history"),
                )
                .tag(ui::Source::Herdr)
                .description(fl!("settings-tabs-pane-history-description")),
            )
            .when(hosts.is_empty(), ui::Row::last)
            .switch(
                ui::toggle(theme, "tabs-pane-history-toggle", history, ready).when(
                    ready,
                    |toggle| {
                        toggle.on_click(cx.listener(move |this, _, _, cx| {
                            this.save_shared(Edit::PaneHistory(!history), cx)
                        }))
                    },
                ),
            ),
        );
        let host_count = hosts.len();
        for (index, host) in hosts.iter().enumerate() {
            let (checked, settled) = match &host.state {
                HostState::Ready(history) => (history.enabled, true),
                HostState::Saving(history) => (history.enabled, false),
                HostState::Loading | HostState::Failed(_) => (false, false),
            };
            let enabled = open && settled;
            let target = host.target.clone();
            let note = match &host.state {
                HostState::Loading => fl!("settings-tabs-host-loading"),
                HostState::Saving(_) => fl!("settings-tabs-host-saving"),
                HostState::Failed(error) => {
                    fl!("settings-tabs-host-failed", error = error.to_string())
                }
                HostState::Ready(_) => fl!("settings-tabs-host-ready"),
            };
            let id = format!("tabs-pane-history-host-{index}");
            restore_card = restore_card.child(
                ui::row(theme, id.clone(), host.label.clone())
                    .description(note)
                    .when(index + 1 == host_count, ui::Row::last)
                    .switch(
                        ui::toggle(theme, format!("{id}-toggle"), checked, enabled).when(
                            enabled,
                            |toggle| {
                                toggle.on_click(cx.listener(move |this, _, _, cx| {
                                    this.save_remote_history(&target, !checked, cx);
                                }))
                            },
                        ),
                    ),
            );
        }
        div()
            .flex()
            .flex_col()
            .child(ui::section(
                theme,
                &fl!("settings-tabs-section-layout"),
                None,
            ))
            .child(layout_card)
            .child(ui::section(
                theme,
                &fl!("settings-tabs-section-tab-bar"),
                Some(ui::Source::Herdr),
            ))
            .child(tab_bar_card)
            .child(ui::section(
                theme,
                &fl!("settings-tabs-section-closing"),
                None,
            ))
            .child(closing_card)
            .child(ui::section(
                theme,
                &fl!("settings-tabs-section-panes"),
                None,
            ))
            .child(panes_card)
            .child(ui::section(
                theme,
                &fl!("settings-tabs-section-session-restore"),
                None,
            ))
            .child(restore_card)
    }
}
