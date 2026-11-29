//! General: everyday interface defaults, clipboard feedback, merged worktrees,
//! the browser skill, launch at login (Windows), and the update channel.
//! Feature flags live in Labs (or Cloud & VMs for cloud providers).
// i18n: migrated
use super::{
    CLIPBOARD_POSITIONS, SettingsWindow, on_off, on_off_choices, position_name, position_names, ui,
};
use crate::settings_window::inputs::DropdownField;
use crate::{
    agent_skill::{AgentSkill, Choice},
    config::{ClipboardToast, UpdateChannel, preferences::Preference},
    herdr_settings::Edit,
    i18n::fl,
};
use gpui::{prelude::*, *};

impl SettingsWindow {
    pub(in crate::settings_window) fn render_general(&self, cx: &mut Context<Self>) -> Div {
        let theme = &self.theme;
        let ready = self.controls_shared_ready();
        let copy = self
            .shared
            .as_ref()
            .is_none_or(|shared| shared.copy_on_select);
        let base = self.shared.as_ref().map_or_else(
            || {
                let default = ClipboardToast::default();
                (default.enabled, default.position)
            },
            |shared| (shared.clipboard.enabled, shared.clipboard.position),
        );
        let overrides = self.config.clipboard_overrides;
        let position = overrides
            .position()
            .and_then(|p| CLIPBOARD_POSITIONS.iter().position(|(c, _)| *c == p));
        let position_names = position_names(&CLIPBOARD_POSITIONS);
        let base_position = position_name(&CLIPBOARD_POSITIONS, &base.1);
        let merged = self.config.remove_merged_worktrees;
        let beta = self.config.updates.channel == UpdateChannel::Beta;
        let installed = AgentSkill::choice(cx) == Some(Choice::Installed);
        let (skill_id, skill_label, choice) = if installed {
            (
                "general-browser-skill-remove",
                fl!("settings-general-browser-skill-remove"),
                Choice::Declined,
            )
        } else {
            (
                "general-browser-skill-install",
                fl!("settings-general-browser-skill-install"),
                Choice::Installed,
            )
        };
        let has_extra_window_rows = crate::menus::IN_WINDOW || cfg!(target_os = "linux");
        let interface_card = ui::card(theme)
            .child(self.language_row(cx))
            .child(
                ui::row(theme, "general-ports", fl!("settings-general-ports"))
                    .description(fl!("settings-general-ports-description"))
                    .switch(self.preference_toggle(
                        "general-ports-toggle",
                        self.config.show_listening_ports,
                        Preference::ShowListeningPorts(!self.config.show_listening_ports),
                        cx,
                    )),
            )
            .child(
                ui::row(
                    theme,
                    "general-checkpoints",
                    fl!("settings-general-checkpoints"),
                )
                .description(fl!("settings-general-checkpoints-description"))
                .switch(self.preference_toggle(
                    "general-checkpoints-toggle",
                    self.config.agent_checkpoints,
                    Preference::AgentCheckpoints(!self.config.agent_checkpoints),
                    cx,
                )),
            )
            .child(
                ui::row(
                    theme,
                    "general-smooth-scroll",
                    fl!("settings-general-smooth-scroll"),
                )
                .description(fl!("settings-general-smooth-scroll-description"))
                .when(!has_extra_window_rows, ui::Row::last)
                .switch(self.preference_toggle(
                    "general-smooth-scroll-toggle",
                    self.config.smooth_scroll,
                    Preference::SmoothScroll(!self.config.smooth_scroll),
                    cx,
                )),
            )
            .when(crate::menus::IN_WINDOW, |card| {
                card.child(
                    ui::row(theme, "general-menu-bar", fl!("settings-general-menu-bar"))
                        .description(fl!("settings-general-menu-bar-description"))
                        .when(!cfg!(target_os = "linux"), ui::Row::last)
                        .switch(self.preference_toggle(
                            "general-menu-bar-toggle",
                            self.config.show_menu_bar,
                            Preference::ShowMenuBar(!self.config.show_menu_bar),
                            cx,
                        )),
                )
            })
            .when(cfg!(target_os = "linux"), |card| {
                card.child(
                    ui::row(
                        theme,
                        "general-window-controls",
                        fl!("settings-general-window-controls"),
                    )
                    .description(fl!("settings-general-window-controls-description"))
                    .last()
                    .switch(self.preference_toggle(
                        "general-window-controls-toggle",
                        self.config.show_window_controls,
                        Preference::ShowWindowControls(!self.config.show_window_controls),
                        cx,
                    )),
                )
            });

        let clipboard_card = ui::card(theme)
            .child(
                self.gate_shared(
                    ui::row(
                        theme,
                        "general-copy-on-select",
                        fl!("settings-general-copy-on-select"),
                    )
                    .tag(ui::Source::Herdr)
                    .description(fl!("settings-general-copy-on-select-description")),
                )
                .switch(
                    ui::toggle(theme, "general-copy-on-select-toggle", copy, ready).when(
                        ready,
                        |toggle| {
                            toggle.on_click(cx.listener(move |this, _, _, cx| {
                                this.save_shared(Edit::CopyOnSelect(!copy), cx)
                            }))
                        },
                    ),
                ),
            )
            .child(
                ui::row(
                    theme,
                    "general-copied-toast",
                    fl!("settings-general-copied-toast"),
                )
                .tag(ui::Source::Sheprd)
                .control(self.override_dropdown(
                    DropdownField::ClipboardEnabled,
                    &on_off(base.0),
                    &on_off_choices(),
                    overrides.enabled().map(|on| usize::from(!on)),
                    cx,
                )),
            )
            .child(
                ui::row(
                    theme,
                    "general-clipboard-position",
                    fl!("settings-general-clipboard-position"),
                )
                .tag(ui::Source::Sheprd)
                .last()
                .control(self.override_dropdown(
                    DropdownField::ClipboardPosition,
                    &base_position,
                    &position_names,
                    position,
                    cx,
                )),
            );

        let worktrees_card = ui::card(theme).child(
            ui::row(
                theme,
                "general-merged-worktrees",
                fl!("settings-general-merged-worktrees"),
            )
            .description(fl!("settings-general-merged-worktrees-description"))
            .last()
            .switch(self.preference_toggle(
                "general-merged-worktrees-toggle",
                merged,
                Preference::RemoveMergedWorktrees(!merged),
                cx,
            )),
        );

        let skill_card = ui::card(theme).child(
            ui::row(
                theme,
                "general-browser-skill",
                fl!("settings-general-browser-skill"),
            )
            .description(if installed {
                fl!("settings-general-browser-skill-description")
            } else {
                fl!("settings-general-browser-skill-missing")
            })
            .last()
            .control(
                ui::button(theme, skill_id, skill_label, true)
                    .on_click(cx.listener(move |this, _, _, cx| this.save_skill(choice, cx))),
            ),
        );

        let updates_card = ui::card(theme).child(
            ui::row(
                theme,
                "general-update-beta",
                fl!("settings-general-update-beta"),
            )
            .description(fl!("settings-general-update-beta-description"))
            .last()
            .switch(self.preference_toggle(
                "general-update-beta-toggle",
                beta,
                Preference::UpdateChannel(if beta {
                    UpdateChannel::Stable
                } else {
                    UpdateChannel::Beta
                }),
                cx,
            )),
        );

        div()
            .flex()
            .flex_col()
            .child(ui::section(
                theme,
                &fl!("settings-general-section-interface"),
                None,
            ))
            .child(interface_card)
            .child(ui::section(
                theme,
                &fl!("settings-general-section-clipboard"),
                None,
            ))
            .child(clipboard_card)
            .child(ui::section(
                theme,
                &fl!("settings-general-section-worktrees"),
                None,
            ))
            .child(worktrees_card)
            .child(ui::section(
                theme,
                &fl!("settings-general-section-browser-skill"),
                None,
            ))
            .child(skill_card)
            .children(self.startup_rows(cx))
            .child(ui::section(
                theme,
                &fl!("settings-general-section-updates"),
                None,
            ))
            .child(updates_card)
    }

    /// Windows' **Launch at login**; other platforms have no such setting yet.
    fn startup_rows(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        #[cfg(windows)]
        return self.launch_at_login_rows(cx);
        #[cfg(not(windows))]
        {
            let _ = cx;
            Vec::new()
        }
    }

    pub(in crate::settings_window) fn save_skill(
        &mut self,
        choice: Choice,
        cx: &mut Context<Self>,
    ) {
        self.save_skill_with(
            choice,
            move || {
                let home = crate::config::home()?;
                match choice {
                    Choice::Installed => {
                        let text =
                            crate::agent_skill::text(crate::agent_skill::executable().as_deref());
                        crate::agent_skill::install(&home, &text)?;
                    }
                    Choice::Declined => {
                        crate::agent_skill::remove(&home)?;
                    }
                }
                Ok(())
            },
            self.loader(cx),
            cx,
        );
    }

    pub(in crate::settings_window) fn save_skill_with(
        &mut self,
        choice: Choice,
        operation: impl FnOnce() -> crate::Result<()> + Send + 'static,
        load: impl FnOnce() -> crate::Result<super::super::Loaded> + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        self.save_with_completion(
            operation,
            load,
            false,
            move |cx| AgentSkill::choose(choice, cx),
            cx,
        );
    }
}
