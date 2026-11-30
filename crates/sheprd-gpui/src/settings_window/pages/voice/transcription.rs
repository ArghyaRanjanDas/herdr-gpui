//! Settings > Voice > Transcription: the cloud provider that writes down
//! what is said in voice mode. The desktop has no recognizer of its own,
//! so without a saved one the speaking voice's provider serves when it
//! also transcribes.
use super::*;
use crate::voice::transcribe::{self, TranscriptionAccount, TranscriptionProvider};

pub(in crate::settings_window) struct Transcription {
    pub(super) provider: TranscriptionProvider,
    pub(super) saved: Option<TranscriptionAccount>,
    key: Entity<SearchInput>,
    model: Entity<SearchInput>,
    address: Entity<SearchInput>,
    pub(super) notice: String,
}

impl Transcription {
    pub(super) fn new(cx: &mut Context<SettingsWindow>) -> Self {
        let key = cx.new(|cx| {
            let mut key = SearchInput::new(cx);
            key.set_masked(true, cx);
            key.set_placeholder(&fl!("settings-voice-api-key"), cx);
            key
        });
        let address = cx.new(|cx| {
            let mut address = SearchInput::new(cx);
            address.set_placeholder_with(|| fl!("settings-voice-transcription-address-hint"), cx);
            address
        });
        Self {
            provider: TranscriptionProvider::OpenAI,
            saved: None,
            key,
            model: cx.new(SearchInput::new),
            address,
            notice: String::new(),
        }
    }

    pub(super) fn clear(&self, cx: &mut Context<SettingsWindow>) {
        self.key.update(cx, |field, cx| field.clear(cx));
    }
}

fn icon(provider: TranscriptionProvider) -> &'static str {
    match provider {
        TranscriptionProvider::OpenAI | TranscriptionProvider::Compatible => "codex",
        TranscriptionProvider::Groq => "groq",
        TranscriptionProvider::Deepgram => "deepgram",
        TranscriptionProvider::ElevenLabs => "elevenlabs",
        TranscriptionProvider::Mistral => "mistral",
        TranscriptionProvider::Google => "vertexai",
    }
}

impl SettingsWindow {
    /// The account voice mode would use when none is saved.
    fn derived_transcription(&self) -> Option<TranscriptionAccount> {
        self.voice.saved.as_ref().and_then(transcribe::derived)
    }

    pub(super) fn show_transcribers(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let current = self
            .voice
            .transcription
            .saved
            .as_ref()
            .and_then(|a| {
                TranscriptionProvider::ALL
                    .iter()
                    .position(|p| *p == a.provider)
            })
            .unwrap_or(0);
        self.voice.visibility.set(true, crate::motion::now(), false);
        self.voice.sheet = Sheet::Transcribers(current);
        self.voice.transcription.notice.clear();
        self.dropdown = None;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// Opens `provider`'s editor with the saved account's details for it,
    /// else the speaking voice's key when it is an account with the same
    /// provider.
    pub(super) fn select_transcriber(
        &mut self,
        provider: TranscriptionProvider,
        cx: &mut Context<Self>,
    ) {
        let state = &mut self.voice.transcription;
        state.provider = provider;
        state.notice.clear();
        let saved = state.saved.clone().filter(|a| a.provider == provider);
        let (key, model, address) = match &saved {
            Some(saved) => (
                saved.key.expose().to_owned(),
                if saved.model == provider.default_model() {
                    String::new()
                } else {
                    saved.model.clone()
                },
                saved.address.clone().unwrap_or_default(),
            ),
            None => (
                self.voice
                    .saved
                    .as_ref()
                    .filter(|a| TranscriptionProvider::speaking(a.provider) == Some(provider))
                    .map(|a| a.key.expose().to_owned())
                    .unwrap_or_default(),
                String::new(),
                String::new(),
            ),
        };
        let state = &self.voice.transcription;
        state
            .key
            .update(cx, |field, cx| field.set_text_at(&key, key.len(), cx));
        state.model.update(cx, |field, cx| {
            field.set_label(&fl!("settings-voice-transcription-model"), cx);
            field.set_placeholder(provider.default_model(), cx);
            field.set_text_at(&model, model.len(), cx);
        });
        state.address.update(cx, |field, cx| {
            field.set_text_at(&address, address.len(), cx)
        });
        self.voice.sheet = Sheet::Transcriber;
        cx.notify();
    }

    /// The account the editor's fields describe.
    fn edited_transcription(&self, cx: &App) -> TranscriptionAccount {
        let state = &self.voice.transcription;
        let provider = state.provider;
        let model = state.model.read(cx).text().trim();
        TranscriptionAccount {
            provider,
            model: if model.is_empty() {
                provider.default_model().to_owned()
            } else {
                model.to_owned()
            },
            key: SecretString::from(state.key.read(cx).text().trim()).into(),
            address: provider
                .needs_address()
                .then(|| state.address.read(cx).text().trim().to_owned()),
        }
    }

    fn save_transcription(&mut self, disconnect: bool, cx: &mut Context<Self>) {
        let account = (!disconnect).then(|| self.edited_transcription(cx));
        if account.as_ref().is_some_and(|a| !a.valid()) {
            self.voice.transcription.notice = voice::Error::TranscriptionInvalid.to_string();
            cx.notify();
            return;
        }
        self.voice.busy = true;
        self.voice.transcription.notice.clear();
        cx.notify();
        let job = cx.background_executor().spawn(async move {
            transcribe::save(account.as_ref())?;
            Ok::<_, voice::Error>(account)
        });
        cx.spawn(async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, |this, cx| {
                this.voice.busy = false;
                match result {
                    Ok(account) => {
                        this.voice.transcription.saved = account;
                        this.dismiss_voice_sheet(cx);
                    }
                    Err(error) => this.voice.transcription.notice = error.to_string(),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The section's row on the page, below the speaking voice.
    pub(super) fn render_transcription(&self, cx: &mut Context<Self>) -> Div {
        let state = &self.voice.transcription;
        let active = match (&state.saved, self.derived_transcription()) {
            (Some(saved), _) => fl!(
                "settings-voice-transcription-active",
                provider = saved.provider.name()
            ),
            (None, Some(derived)) => fl!(
                "settings-voice-transcription-derived",
                provider = derived.provider.name()
            ),
            (None, None) => fl!("settings-voice-transcription-none"),
        };
        let idle = !self.voice.busy;
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(ui::section(
                &self.theme,
                &fl!("settings-voice-transcription"),
                None,
            ))
            .child(
                ui::row(
                    &self.theme,
                    "voice-transcription",
                    fl!("settings-voice-transcription-provider"),
                )
                .description(fl!("settings-voice-transcription-lead"))
                .control(div().child(active))
                .control(
                    ui::button(
                        &self.theme,
                        "voice-transcription-change",
                        fl!("settings-voice-change"),
                        idle,
                    )
                    .when(idle, |b| {
                        b.on_click(
                            cx.listener(|this, _, window, cx| this.show_transcribers(window, cx)),
                        )
                    }),
                ),
            )
            .when(
                !self.voice.visibility.is_open() && !state.notice.is_empty(),
                |p| p.child(self.control_note(state.notice.clone())),
            )
    }

    pub(super) fn transcription_list(&self, highlight: usize, cx: &mut Context<Self>) -> Div {
        let theme = &self.theme;
        div().children(
            TranscriptionProvider::ALL
                .into_iter()
                .enumerate()
                .map(|(i, provider)| {
                    let current = self
                        .voice
                        .transcription
                        .saved
                        .as_ref()
                        .is_some_and(|a| a.provider == provider);
                    div()
                        .id(("voice-transcriber", i))
                        .debug_selector(move || format!("voice-transcriber-{i}"))
                        .role(Role::Button)
                        .aria_label(provider.name())
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .gap(px(12.))
                        .mb(px(3.))
                        .p(px(9.))
                        .rounded(px(8.))
                        .when(highlight == i, |b| b.bg(rgb(theme.active)))
                        .hover(|s| s.bg(rgb(theme.active)))
                        .child(
                            svg()
                                .path(format!("icons/providers/{}.svg", icon(provider)))
                                .size(px(24.))
                                .text_color(rgb(theme.foreground)),
                        )
                        .child(div().flex_1().child(provider.name()).child(
                            div().text_color(rgb(theme.subtext())).child(
                                if provider.needs_address() {
                                    fl!("settings-voice-transcription-key-and-address")
                                } else {
                                    fl!("settings-voice-api-key")
                                },
                            ),
                        ))
                        .child(if current {
                            fl!("settings-voice-in-use")
                        } else {
                            "›".into()
                        })
                        .on_click(
                            cx.listener(move |this, _, _, cx| {
                                this.select_transcriber(provider, cx)
                            }),
                        )
                }),
        )
    }

    pub(super) fn transcription_editor(&self, cx: &mut Context<Self>) -> Div {
        let theme = &self.theme;
        let state = &self.voice.transcription;
        let provider = state.provider;
        let idle = !self.voice.busy;
        let can_disconnect = idle && state.saved.as_ref().is_some_and(|a| a.provider == provider);
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(
                ui::row(
                    theme,
                    "voice-transcription-key",
                    fl!("settings-voice-api-key"),
                )
                .control(div().w(px(220.)).child(state.key.clone())),
            )
            .when(provider == TranscriptionProvider::ElevenLabs, |page| {
                let id = voice::looks_like_elevenlabs_id(state.key.read(cx).text());
                page.when(id, |page| {
                    page.child(
                        div()
                            .text_color(rgb(theme.palette[3]))
                            .child(fl!("settings-voice-elevenlabs-not-id")),
                    )
                })
                .child(
                    self.control_note(fl!("settings-voice-transcription-elevenlabs-permissions")),
                )
            })
            .child(
                ui::row(
                    theme,
                    "voice-transcription-model",
                    fl!("settings-voice-transcription-model"),
                )
                .control(div().w(px(220.)).child(state.model.clone())),
            )
            .when(provider.needs_address(), |page| {
                page.child(
                    ui::row(
                        theme,
                        "voice-transcription-address",
                        fl!("settings-voice-transcription-address"),
                    )
                    .control(div().w(px(220.)).child(state.address.clone())),
                )
            })
            .child(self.control_note(fl!(
                "settings-voice-transcription-footer",
                provider = provider.name()
            )))
            .child(
                div()
                    .flex()
                    .gap(px(6.))
                    .child(
                        ui::button(
                            theme,
                            "voice-transcription-save",
                            fl!("settings-voice-transcription-save"),
                            idle,
                        )
                        .when(idle, |b| {
                            b.on_click(
                                cx.listener(|this, _, _, cx| this.save_transcription(false, cx)),
                            )
                        }),
                    )
                    .child(
                        ui::button(
                            theme,
                            "voice-transcription-disconnect",
                            fl!("settings-voice-disconnect"),
                            can_disconnect,
                        )
                        .when(can_disconnect, |b| {
                            b.on_click(
                                cx.listener(|this, _, _, cx| this.save_transcription(true, cx)),
                            )
                        }),
                    ),
            )
            .child(self.control_note(state.notice.clone()))
    }
}
