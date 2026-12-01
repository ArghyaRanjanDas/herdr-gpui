//! Chat: how agent chats draw (layout, width, scrolling), where tab strips
//! start them, and how their code blocks start out. Every row needs ACP chats, which General turns on.
// i18n: migrated
use super::{SettingsWindow, on_value, ui};
use crate::settings_window::inputs::NumberField;
use crate::{
    config::{ChatLauncher, ChatLayoutMode, HtmlRender, preferences::Preference},
    i18n::fl,
};
use gpui::{prelude::*, *};
use sheprd_chat_protocol::Agent;

impl SettingsWindow {
    pub(in crate::settings_window) fn render_chat(&self, cx: &mut Context<Self>) -> Div {
        let theme = &self.theme;
        let page = div().flex().flex_col();
        let voice_drill = self.drill_row(
            "chat-drill-voice",
            super::super::Section::Voice,
            None,
            false,
            cx,
        );
        let shortcuts_drill = self.drill_row(
            "chat-drill-text-shortcuts",
            super::super::Section::TextShortcuts,
            None,
            true,
            cx,
        );
        let drill_section = div()
            .flex()
            .flex_col()
            .child(ui::section(theme, &fl!("settings-drill-agents-more"), None))
            .child(ui::card(theme).child(voice_drill).child(shortcuts_drill));
        if !self.config.features.acp_chats {
            return page
                .child(
                    div()
                        .debug_selector(|| "chat-off".into())
                        .child(self.control_note(fl!("settings-chat-off"))),
                )
                .child(drill_section);
        }
        let enabled = !self.quitting && self.closing.is_none();
        let chat = &self.config.chat;
        let layouts: Vec<_> = ChatLayoutMode::ALL
            .iter()
            .map(|&mode| (mode, mode.label()))
            .collect();
        let launchers: Vec<_> = ChatLauncher::ALL
            .iter()
            .map(|&launcher| (launcher, launcher.label()))
            .collect();
        let renders: Vec<_> = HtmlRender::ALL
            .iter()
            .map(|&mode| (mode, mode.label()))
            .collect();
        let view_card = ui::card(theme)
            .child(
                ui::row(theme, "chat-layout", fl!("settings-chat-layout"))
                    .description(fl!("settings-chat-layout-description"))
                    .stacked()
                    .control(ui::segmented(
                        theme,
                        "chat-layout-control",
                        &layouts,
                        Some(chat.layout),
                        enabled,
                        on_value(cx, |this, mode, _, cx| {
                            this.save_preference(Preference::ChatLayout(mode), cx)
                        }),
                    )),
            )
            .child(self.chat_width_controls(cx))
            .child(
                ui::row(theme, "chat-launcher", fl!("settings-chat-launcher"))
                    .description(fl!("settings-chat-launcher-description"))
                    .stacked()
                    .control(ui::segmented(
                        theme,
                        "chat-launcher-control",
                        &launchers,
                        Some(chat.launcher),
                        enabled,
                        on_value(cx, |this, launcher, _, cx| {
                            this.save_preference(Preference::ChatLauncher(launcher), cx)
                        }),
                    )),
            )
            .child(
                ui::row(
                    theme,
                    "chat-auto-convert",
                    fl!("settings-chat-auto-convert"),
                )
                .description(fl!("settings-chat-auto-convert-description"))
                .switch(self.preference_toggle(
                    "chat-auto-convert-toggle",
                    chat.auto_convert,
                    Preference::ChatAutoConvert(!chat.auto_convert),
                    cx,
                )),
            )
            .child(
                ui::row(theme, "chat-glide", fl!("settings-chat-glide"))
                    .description(fl!("settings-chat-glide-description"))
                    .switch(self.preference_toggle(
                        "chat-glide-toggle",
                        chat.glide,
                        Preference::ChatGlide(!chat.glide),
                        cx,
                    )),
            )
            .child(
                ui::row(
                    theme,
                    "chat-message-effects",
                    fl!("settings-chat-message-effects"),
                )
                .description(fl!("settings-chat-message-effects-description"))
                .switch(self.preference_toggle(
                    "chat-message-effects-toggle",
                    chat.message_effects,
                    Preference::ChatMessageEffects(!chat.message_effects),
                    cx,
                )),
            )
            .child(
                ui::row(
                    theme,
                    "chat-agent-modals",
                    fl!("settings-chat-agent-modals"),
                )
                .description(fl!("settings-chat-agent-modals-description"))
                .switch(self.preference_toggle(
                    "chat-agent-modals-toggle",
                    chat.agent_modals,
                    Preference::ChatAgentModals(!chat.agent_modals),
                    cx,
                )),
            )
            .child(
                ui::row(
                    theme,
                    "chat-global-modals",
                    fl!("settings-chat-global-modals"),
                )
                .description(fl!("settings-chat-global-modals-description"))
                .switch(self.preference_toggle(
                    "chat-global-modals-toggle",
                    chat.global_modals,
                    Preference::ChatGlobalModals(!chat.global_modals),
                    cx,
                )),
            )
            .child(
                ui::row(
                    theme,
                    "chat-progress-pill",
                    fl!("settings-chat-progress-pill"),
                )
                .description(fl!("settings-chat-progress-pill-description"))
                .last()
                .switch(self.preference_toggle(
                    "chat-progress-pill-toggle",
                    chat.progress_pill,
                    Preference::ChatProgressPill(!chat.progress_pill),
                    cx,
                )),
            );

        let code_card = ui::card(theme)
            .child(
                ui::row(theme, "chat-wrap-code", fl!("settings-chat-wrap-code"))
                    .description(fl!("settings-chat-wrap-code-description"))
                    .switch(self.preference_toggle(
                        "chat-wrap-code-toggle",
                        chat.wrap_code,
                        Preference::ChatWrapCode(!chat.wrap_code),
                        cx,
                    )),
            )
            .child(
                ui::row(
                    theme,
                    "chat-code-line-numbers",
                    fl!("settings-chat-code-line-numbers"),
                )
                .description(fl!("settings-chat-code-line-numbers-description"))
                .switch(self.preference_toggle(
                    "chat-code-line-numbers-toggle",
                    chat.code_line_numbers,
                    Preference::ChatCodeLineNumbers(!chat.code_line_numbers),
                    cx,
                )),
            )
            .child(
                ui::row(
                    theme,
                    "chat-code-stripes",
                    fl!("settings-chat-code-stripes"),
                )
                .description(fl!("settings-chat-code-stripes-description"))
                .switch(self.preference_toggle(
                    "chat-code-stripes-toggle",
                    chat.code_stripes,
                    Preference::ChatCodeStripes(!chat.code_stripes),
                    cx,
                )),
            )
            .child(
                ui::row(theme, "chat-render-html", fl!("settings-chat-render-html"))
                    .description(fl!("settings-chat-render-html-description"))
                    .last()
                    .control(ui::segmented(
                        theme,
                        "chat-render-html-control",
                        &renders,
                        Some(chat.render_html),
                        enabled,
                        on_value(cx, |this, mode, _, cx| {
                            this.save_preference(Preference::ChatRenderHtml(mode), cx)
                        }),
                    )),
            );

        page.child(ui::section(theme, &fl!("settings-chat-section-view"), None))
            .child(view_card)
            .child(self.chat_agent_controls(enabled, cx))
            .child(ui::section(theme, &fl!("settings-chat-section-code"), None))
            .child(code_card)
            .child(self.long_text_controls(cx))
            .child(drill_section)
            .children(self.render_chat_env_controls(cx))
    }

    /// A switch for each agent chats may be offered with. The last one on
    /// cannot be turned off, as a list of none would offer no chat.
    fn chat_agent_controls(&self, enabled: bool, cx: &mut Context<Self>) -> Div {
        let theme = &self.theme;
        let agents = &self.config.chat.agents;
        let mut card = ui::card(theme).child(
            ui::row(theme, "chat-agents", fl!("settings-chat-agents"))
                .description(fl!("settings-chat-agents-description")),
        );
        let count = Agent::ALL.len();
        for (index, &agent) in Agent::ALL.iter().enumerate() {
            let on = agents.allows(agent);
            let next = agents.toggled(agent);
            // Unchanged when this is the last agent on.
            let can = enabled && next != *agents;
            let mut switch = ui::toggle(
                theme,
                format!("chat-agents-{}-toggle", agent.name()),
                on,
                can,
            );
            if can {
                switch = switch.on_click(cx.listener(move |this, _, _, cx| {
                    this.save_preference(Preference::ChatAgents(next.clone()), cx)
                }));
            }
            let mut row = ui::row(
                theme,
                format!("chat-agents-{}", agent.name()),
                agent.display_name(),
            );
            if index + 1 == count {
                row = row.last();
            }
            card = card.child(row.switch(switch));
        }
        div()
            .child(ui::section(
                theme,
                &fl!("settings-chat-section-agents"),
                None,
            ))
            .child(card)
    }

    /// Each long-text rule's switch, then its limits, which only take edits
    /// while the switch is on.
    fn long_text_controls(&self, cx: &mut Context<Self>) -> Div {
        let theme = &self.theme;
        let chat = &self.config.chat;
        let card = ui::card(theme)
            .child(
                ui::row(theme, "chat-long-paste", fl!("settings-chat-long-paste"))
                    .description(fl!("settings-chat-long-paste-description"))
                    .switch(self.preference_toggle(
                        "chat-long-paste-toggle",
                        chat.long_paste_as_file,
                        Preference::ChatLongPaste(!chat.long_paste_as_file),
                        cx,
                    )),
            )
            .child(self.long_text_limit(
                "chat-long-paste-chars",
                fl!("settings-chat-long-paste-chars"),
                fl!("settings-chat-long-paste-chars-description"),
                NumberField::LongPasteChars,
                (chat.long_paste_chars, chat.long_paste_as_file),
                cx,
            ))
            .child(self.long_text_limit(
                "chat-long-paste-lines",
                fl!("settings-chat-long-paste-lines"),
                fl!("settings-chat-long-paste-lines-description"),
                NumberField::LongPasteLines,
                (chat.long_paste_lines, chat.long_paste_as_file),
                cx,
            ))
            .child(
                ui::row(
                    theme,
                    "chat-long-message",
                    fl!("settings-chat-long-message"),
                )
                .description(fl!("settings-chat-long-message-description"))
                .switch(self.preference_toggle(
                    "chat-long-message-toggle",
                    chat.long_message_as_file,
                    Preference::ChatLongMessage(!chat.long_message_as_file),
                    cx,
                )),
            )
            .child(self.long_text_limit(
                "chat-long-message-chars",
                fl!("settings-chat-long-message-chars"),
                fl!("settings-chat-long-message-chars-description"),
                NumberField::LongMessageChars,
                (chat.long_message_chars, chat.long_message_as_file),
                cx,
            ))
            .child(
                self.long_text_limit(
                    "chat-long-message-lines",
                    fl!("settings-chat-long-message-lines"),
                    fl!("settings-chat-long-message-lines-description"),
                    NumberField::LongMessageLines,
                    (chat.long_message_lines, chat.long_message_as_file),
                    cx,
                )
                .last(),
            );
        div()
            .child(ui::section(
                theme,
                &fl!("settings-chat-section-long-text"),
                None,
            ))
            .child(card)
    }

    /// A limit's row: the `saved` count, editable only while its rule is `on`.
    fn long_text_limit(
        &self,
        id: &'static str,
        title: String,
        description: String,
        field: NumberField,
        (saved, on): (u32, bool),
        cx: &mut Context<Self>,
    ) -> ui::Row {
        let value = self.number_value(field, saved as f32);
        let view = cx.entity().downgrade();
        ui::row(&self.theme, id, title)
            .description(description)
            .control(ui::number(
                &self.theme,
                ui::Number {
                    id: field.selector(),
                    value,
                    range: field.range(),
                    unit: ui::Unit::None,
                    look: ui::Look::Steppers,
                    enabled: on && !self.quitting && self.closing.is_none(),
                },
                self.number_edit_for(field),
                on_value(cx, move |this, change, _, cx| {
                    this.commit_number(field, change, cx)
                }),
                move |window, cx| {
                    let _ = view.update(cx, |this, cx| {
                        this.begin_number_edit(field, value, window, cx)
                    });
                },
            ))
    }

    fn chat_width_controls(&self, cx: &mut Context<Self>) -> Div {
        let full = self.config.chat.max_width == 0;
        let field = NumberField::ChatMaxWidth;
        let value = self.number_value(field, f32::from(self.config.chat.max_width));
        let view = cx.entity().downgrade();
        div()
            .child(
                ui::row(
                    &self.theme,
                    "chat-full-width",
                    fl!("settings-chat-full-width"),
                )
                .description(fl!("settings-chat-full-width-description"))
                .switch(self.preference_toggle(
                    "chat-full-width-toggle",
                    full,
                    Preference::ChatMaxWidth(if full {
                        crate::config::chat::DEFAULT_MAX_WIDTH
                    } else {
                        0
                    }),
                    cx,
                )),
            )
            .when(!full, |controls| {
                controls.child(
                    ui::row(&self.theme, "chat-width", fl!("settings-chat-width"))
                        .description(fl!("settings-chat-width-description"))
                        .control(ui::number(
                            &self.theme,
                            ui::Number {
                                id: field.selector(),
                                value,
                                range: field.range(),
                                unit: ui::Unit::Pixels,
                                look: ui::Look::Slider,
                                enabled: !self.quitting && self.closing.is_none(),
                            },
                            self.number_edit_for(field),
                            on_value(cx, move |this, change, _, cx| {
                                this.commit_number(field, change, cx)
                            }),
                            move |window, cx| {
                                let _ = view.update(cx, |this, cx| {
                                    this.begin_number_edit(field, value, window, cx)
                                });
                            },
                        )),
                )
            })
    }
}
