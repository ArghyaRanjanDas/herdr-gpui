//! Voice mode's view over its chat: who is talking in big waves, a live
//! caption, and call controls, as on the phone (`TalkScreen.swift`).

use super::{Setup, Talk, conversation::Phase};
use crate::{
    SheprdWindow,
    chat::{chats::ChatPane, view::Hues},
    config::{Theme, mix},
    i18n::fl,
    motion,
    notifications::safe_text,
};
use gpui::{prelude::*, *};

/// The phone's speaking colour, a warm terracotta.
const TERRACOTTA: u32 = 0xd9_78_57;
/// Characters of what was already read that the caption keeps.
const SAID: usize = 160;
/// Characters of the agent's text a caption line takes.
const MAX_CAPTION: usize = 600;
const WAVES_WIDTH: f32 = 640.;
const WAVES_HEIGHT: f32 = 200.;
const GLOW: f32 = 260.;
const CONTROL: f32 = 52.;
const END: f32 = 60.;

/// What the view shows for where the conversation is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Look {
    Starting,
    Listening,
    Working,
    Speaking,
    Muted,
    Failed,
    /// No provider writes down what is said.
    Unavailable,
}

impl Look {
    fn of(talk: &Talk) -> Self {
        match (&talk.setup, talk.conversation.phase()) {
            (Setup::Loading, _) => Self::Starting,
            (Setup::Unavailable(_), _) => Self::Unavailable,
            (Setup::Ready(_), Phase::Starting) => Self::Starting,
            (Setup::Ready(_), Phase::Listening) => Self::Listening,
            (Setup::Ready(_), Phase::Working) => Self::Working,
            (Setup::Ready(_), Phase::Speaking) => Self::Speaking,
            (Setup::Ready(_), Phase::Muted) => Self::Muted,
            (Setup::Ready(_), Phase::Failed(_)) => Self::Failed,
        }
    }

    /// Listening blue, working orange, speaking terracotta, muted grey,
    /// failed red: the theme's own where it has them.
    fn tint(self, theme: &Theme) -> u32 {
        let hues = Hues::of(theme);
        match self {
            Self::Starting | Self::Listening => hues.blue,
            Self::Working => mix(hues.yellow, hues.red, 35),
            Self::Speaking => theme.ink(TERRACOTTA),
            Self::Muted | Self::Unavailable => theme.muted,
            Self::Failed => hues.red,
        }
    }

    fn label(self) -> String {
        match self {
            Self::Starting => fl!("chat-voice-starting"),
            Self::Listening => fl!("chat-voice-listening"),
            Self::Working => fl!("chat-voice-working"),
            Self::Speaking => fl!("chat-voice-speaking"),
            Self::Muted => fl!("chat-voice-muted"),
            Self::Failed => fl!("chat-voice-failed"),
            Self::Unavailable => fl!("chat-voice-no-provider"),
        }
    }

    /// The swing the waves hold still at when motion is reduced.
    fn steady(self) -> f32 {
        match self {
            Self::Listening => 0.4,
            Self::Speaking => 0.9,
            Self::Working => 0.22,
            Self::Starting => 0.1,
            Self::Muted | Self::Failed | Self::Unavailable => 0.04,
        }
    }
}

/// `m:ss` for a voice mode open `seconds`.
fn clock(seconds: u64) -> String {
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

/// What was read so far, its end only, and the piece being read.
fn spoken(said: &str, saying: &str) -> (String, String) {
    let said = said.strip_suffix(saying).unwrap_or(said).trim_end();
    let skip = said.chars().count().saturating_sub(SAID);
    let earlier: String = said.chars().skip(skip).collect();
    (safe_text(&earlier, SAID), safe_text(saying, MAX_CAPTION))
}

impl SheprdWindow {
    /// The composer's button that opens voice mode over its chat.
    pub(in crate::chat) fn render_chat_voice_button(
        &self,
        chat: &ChatPane,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = &self.theme;
        let pane_id = chat.target.pane_id.clone();
        self.chat_composer_action("chat-voice", "icons/waveform.svg", theme.subtext())
            .tooltip(self.chat_voice_hint(fl!("chat-voice-open")))
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                cx.stop_propagation();
                this.open_chat_voice(&pane_id, window, cx);
            }))
    }

    /// Voice mode over the chat, while it is open or fading out.
    pub(in crate::chat) fn render_chat_voice(
        &self,
        chat: &ChatPane,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let talk = chat.voice.as_deref()?;
        let theme = &self.theme;
        let look = Look::of(talk);
        let tint = look.tint(theme);
        let moving = !cx.reduce_motion() && !talk.closing;
        let amplitude = match look {
            _ if !moving => look.steady(),
            Look::Unavailable => look.steady(),
            _ => talk.conversation.amplitude(),
        };
        let header = div()
            .flex_none()
            .w_full()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(2.))
            .px(px(60.))
            .pt(px(14.))
            .child(
                div()
                    .max_w_full()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(safe_text(chat.session.agent(), 80)),
            )
            .child(
                div()
                    .debug_selector(|| "chat-voice-clock".into())
                    .text_size(self.chat_small_text())
                    .text_color(rgb(theme.subtext()))
                    .child(fl!(
                        "chat-voice-clock",
                        time = clock(talk.opened.elapsed().as_secs())
                    )),
            );
        let glow = div()
            .absolute()
            .size(px(GLOW))
            .rounded_full()
            .bg(rgba((tint << 8) | 0x1c));
        let waves = div()
            .relative()
            .w_full()
            .max_w(px(WAVES_WIDTH))
            .h(px(WAVES_HEIGHT))
            .flex()
            .items_center()
            .justify_center()
            .child(glow)
            .child(talk.waves.element(tint, amplitude, moving));
        let stage = div()
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .px(px(20.))
            .child(waves)
            .child(
                div()
                    .debug_selector(|| "chat-voice-phase".into())
                    .pt(px(8.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(tint))
                    .child(look.label()),
            )
            .child(
                div()
                    .debug_selector(|| "chat-voice-caption".into())
                    .w_full()
                    .max_w(px(560.))
                    .h(px(130.))
                    .pt(px(14.))
                    .overflow_hidden()
                    .flex()
                    .justify_center()
                    .text_center()
                    .text_size(px(self.chat_text_size() + 4.))
                    .when(!talk.captions && look != Look::Unavailable, |caption| {
                        caption.opacity(0.)
                    })
                    .child(self.render_chat_voice_caption(talk, look, cx)),
            )
            .children(self.render_chat_voice_notice(talk));
        let closing = talk.closing;
        let shown = move |k: f32| {
            let k = if cfg!(test) { 1. } else { k };
            if closing { 1. - k } else { k }
        };
        let pane_id = chat.target.pane_id.clone();
        let phase = if talk.closing { "out" } else { "in" };
        let length = if talk.closing {
            motion::LEAVE
        } else {
            motion::ENTER
        };
        let opened = talk.opened;
        Some(
            div()
                .id("chat-voice")
                .debug_selector(|| "chat-voice".into())
                .track_focus(talk.focus())
                .absolute()
                .inset_0()
                .occlude()
                .flex()
                .flex_col()
                .items_center()
                .bg(rgb(theme.background))
                .text_color(rgb(theme.foreground))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                        cx.stop_propagation();
                        let focus = this
                            .chats
                            .pane(&pane_id)
                            .and_then(|pane| pane.voice.as_ref())
                            .and_then(|talk| talk.open_focus().cloned());
                        if let Some(focus) = focus {
                            window.focus(&focus, cx);
                        }
                    }),
                )
                .on_scroll(|_, _, cx| cx.stop_propagation())
                .child(header)
                .child(stage)
                .child(self.render_chat_voice_controls(chat, talk, look, cx))
                .with_animation(
                    SharedString::from(format!("chat-voice-{opened:?}-{phase}")),
                    Animation::new(motion::duration(length)),
                    move |view, k| view.opacity(shown(k)),
                )
                .into_any_element(),
        )
    }

    /// What was heard, what the agent runs, or what is being read, with
    /// what was read before it dimmed.
    fn render_chat_voice_caption(
        &self,
        talk: &Talk,
        look: Look,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = &self.theme;
        let conversation = &talk.conversation;
        let quiet = |text: String| {
            div()
                .text_color(rgb(theme.subtext()))
                .child(text)
                .into_any_element()
        };
        match look {
            Look::Starting => quiet(String::new()),
            Look::Listening | Look::Muted if conversation.heard().is_empty() => {
                quiet(if look == Look::Listening {
                    fl!("chat-voice-hint")
                } else {
                    String::new()
                })
            }
            Look::Listening | Look::Muted => quiet(safe_text(conversation.heard(), MAX_CAPTION)),
            Look::Working => match conversation.doing() {
                Some(doing) => div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .text_color(rgb(theme.subtext()))
                    .child(
                        svg()
                            .flex_none()
                            .path("icons/terminal.svg")
                            .size(px(16.))
                            .text_color(rgb(theme.subtext())),
                    )
                    .child(div().min_w_0().truncate().child(safe_text(doing, 200)))
                    .into_any_element(),
                None => div()
                    .text_color(rgb(theme.muted))
                    .child(safe_text(conversation.heard(), MAX_CAPTION))
                    .into_any_element(),
            },
            Look::Speaking => {
                let saying = talk.reply.saying().unwrap_or_default();
                let (earlier, now) = spoken(&talk.reply.said(), &saying);
                let text = if earlier.is_empty() {
                    now.clone()
                } else {
                    format!("{earlier} {now}")
                };
                let dimmed = text.len() - now.len();
                div()
                    .text_color(rgb(theme.foreground))
                    .child(StyledText::new(text).with_highlights([(
                        0..dimmed,
                        HighlightStyle {
                            color: Some(rgb(theme.muted).into()),
                            ..Default::default()
                        },
                    )]))
                    .into_any_element()
            }
            Look::Failed => match conversation.phase() {
                Phase::Failed(problem) => quiet(safe_text(problem, MAX_CAPTION)),
                _ => quiet(String::new()),
            },
            Look::Unavailable => {
                let problem = match &talk.setup {
                    Setup::Unavailable(Some(problem)) => safe_text(problem, MAX_CAPTION),
                    _ => fl!("chat-voice-no-provider-detail"),
                };
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(14.))
                    .child(quiet(problem))
                    .child(
                        div()
                            .id("chat-voice-settings")
                            .debug_selector(|| "chat-voice-settings".into())
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .px(px(14.))
                            .py(px(8.))
                            .rounded_full()
                            .bg(rgb(theme.primary()))
                            .text_size(px(self.chat_text_size()))
                            .text_color(rgb(theme.text_on(theme.primary())))
                            .font_weight(FontWeight::MEDIUM)
                            .cursor_pointer()
                            .child(
                                svg()
                                    .path("icons/settings.svg")
                                    .size(px(14.))
                                    .text_color(rgb(theme.text_on(theme.primary()))),
                            )
                            .child(fl!("chat-voice-open-settings"))
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                cx.stop_propagation();
                                this.open_voice_settings(cx);
                            })),
                    )
                    .into_any_element()
            }
        }
    }

    /// Why what was said last was not sent, or why the system voice reads.
    fn render_chat_voice_notice(&self, talk: &Talk) -> Option<Div> {
        let notice = match (talk.conversation.notice(), talk.reply.problem()) {
            (Some(problem), _) => fl!("chat-voice-not-sent", problem = safe_text(problem, 300)),
            (None, Some(problem)) => {
                fl!(
                    "chat-voice-system-voice",
                    problem = safe_text(&problem, 300)
                )
            }
            (None, None) => return None,
        };
        Some(
            div()
                .debug_selector(|| "chat-voice-notice".into())
                .max_w(px(560.))
                .pt(px(6.))
                .text_center()
                .text_size(self.chat_small_text())
                .text_color(rgb(Hues::of(&self.theme).yellow))
                .child(notice),
        )
    }

    /// Mute, captions, the control for the moment, and the end button.
    fn render_chat_voice_controls(
        &self,
        chat: &ChatPane,
        talk: &Talk,
        look: Look,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = &self.theme;
        let pane = chat.target.pane_id.clone();
        let muted = look == Look::Muted;
        let mute = self
            .chat_voice_control(
                "chat-voice-mute",
                if muted {
                    "icons/mic-off.svg"
                } else {
                    "icons/mic.svg"
                },
                if muted {
                    fl!("chat-voice-unmute")
                } else {
                    fl!("chat-voice-mute")
                },
                matches!(look, Look::Listening | Look::Starting | Look::Muted)
                    && matches!(talk.setup, Setup::Ready(_)),
            )
            .on_click(cx.listener({
                let pane = pane.clone();
                move |this, _: &ClickEvent, _, cx| {
                    cx.stop_propagation();
                    this.chat_voice_step(&pane, |talk| talk.toggle_mute(), cx);
                }
            }));
        let captions = self
            .chat_voice_control(
                "chat-voice-captions",
                "icons/captions.svg",
                if talk.captions {
                    fl!("chat-voice-hide-captions")
                } else {
                    fl!("chat-voice-show-captions")
                },
                true,
            )
            .when(talk.captions, |button| button.bg(rgb(theme.active)))
            .on_click(cx.listener({
                let pane = pane.clone();
                move |this, _: &ClickEvent, _, cx| {
                    cx.stop_propagation();
                    if let Some(talk) = this
                        .chats
                        .pane_mut(&pane)
                        .and_then(|pane| pane.voice.as_deref_mut())
                    {
                        talk.captions = !talk.captions;
                        this.redraw_terminal(cx);
                        cx.notify();
                    }
                }
            }));
        let context = self.render_chat_voice_context(&pane, talk, look, cx);
        let end_ink = theme.text_on(Hues::of(theme).red);
        let end = div()
            .id("chat-voice-end")
            .debug_selector(|| "chat-voice-end".into())
            .flex_none()
            .size(px(END))
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .bg(rgb(Hues::of(theme).red))
            .cursor_pointer()
            .tooltip(self.chat_voice_hint(fl!("chat-voice-end")))
            .child(
                svg()
                    .path("icons/close.svg")
                    .size(px(20.))
                    .text_color(rgb(end_ink)),
            )
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                cx.stop_propagation();
                this.close_chat_voice(&pane, window, cx);
            }));
        div()
            .flex_none()
            .flex()
            .items_center()
            .gap(px(22.))
            .pt(px(12.))
            .pb(px(24.))
            .child(mute)
            .child(captions)
            .children(context)
            .child(end)
    }

    /// Send now while listening, interrupt while speaking, stop the agent
    /// while it works, try again after a failure.
    fn render_chat_voice_context(
        &self,
        pane: &str,
        talk: &Talk,
        look: Look,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let pane = pane.to_owned();
        let (id, icon, hint, enabled): (&'static str, &'static str, String, bool) = match look {
            Look::Speaking => (
                "chat-voice-interrupt",
                "icons/hand.svg",
                fl!("chat-voice-interrupt"),
                true,
            ),
            Look::Working => (
                "chat-voice-stop",
                "icons/stop.svg",
                fl!("chat-voice-stop"),
                true,
            ),
            Look::Failed => (
                "chat-voice-retry",
                "icons/refresh.svg",
                fl!("chat-voice-retry"),
                true,
            ),
            Look::Unavailable => return None,
            Look::Starting | Look::Listening | Look::Muted => (
                "chat-voice-send",
                "icons/arrow-up.svg",
                fl!("chat-voice-send"),
                talk.conversation.can_send_now(),
            ),
        };
        Some(
            self.chat_voice_control(id, icon, hint, enabled)
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    cx.stop_propagation();
                    if !enabled {
                        return;
                    }
                    this.chat_voice_step(
                        &pane,
                        |talk| match look {
                            Look::Speaking => talk.interrupt(),
                            Look::Working => talk.stop_agent(),
                            Look::Failed => talk.retry(),
                            _ => talk.send_now(),
                        },
                        cx,
                    );
                })),
        )
    }

    /// A round control with an icon, greyed out unless `enabled`.
    fn chat_voice_control(
        &self,
        id: &'static str,
        icon: &'static str,
        hint: String,
        enabled: bool,
    ) -> Stateful<Div> {
        let theme = &self.theme;
        let ink = if enabled {
            theme.foreground
        } else {
            theme.muted
        };
        div()
            .id(id)
            .debug_selector(move || id.into())
            .flex_none()
            .size(px(CONTROL))
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .border_1()
            .border_color(rgb(theme.active))
            .bg(rgb(theme.surface))
            .when(enabled, |button| {
                button
                    .cursor_pointer()
                    .hover(|button| button.bg(rgb(theme.active)))
            })
            .tooltip(self.chat_voice_hint(hint))
            .child(svg().path(icon).size(px(18.)).text_color(rgb(ink)))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
    }

    fn chat_voice_hint(&self, hint: String) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
        let hint = SharedString::from(hint);
        let (foreground, surface) = (self.theme.foreground, self.theme.surface);
        move |_, cx| {
            cx.new(|_| crate::menu::SettingsHint {
                text: hint.clone(),
                foreground,
                surface,
            })
            .into()
        }
    }
}

#[cfg(test)]
mod tests;
