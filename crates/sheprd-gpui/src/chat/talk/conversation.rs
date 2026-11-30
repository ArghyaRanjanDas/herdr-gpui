//! Talking with a chat's agent: listen until the person pauses, have what
//! they said written down, send it as a spoken prompt, read the answer
//! aloud as it streams in, then listen again. The chat keeps every word as
//! text. The phone's `Conversation.swift` behaves the same way.
//!
//! Pure state: each step returns the [`Action`]s the window carries out
//! (the microphone, the transcription request, the prompt, the voice), and
//! the window reports back what came of them, so every transition is
//! tested without a device or a provider.

use super::turn::SpokenTurn;
use crate::voice::{listen::Heard, transcribe::Wav};
use sheprd_chat_protocol::{EntryId, Transcript};
use std::collections::VecDeque;

/// Level reports averaged for the waves: about a sixth of a second.
const LEVELS: usize = 4;

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub(crate) enum Phase {
    /// The microphone is opening.
    Starting,
    Listening,
    /// What was said is being written down or is on its way, or the agent
    /// works and has said nothing yet.
    Working,
    Speaking,
    /// The microphone is off until the person turns it back on.
    Muted,
    /// The microphone or the prompt failed; the message says why.
    Failed(String),
}

/// What the window does for the conversation.
#[derive(Debug, PartialEq)]
pub(crate) enum Action {
    /// Opens the microphone, closing any listener first.
    Listen,
    StopListening,
    /// Ends the utterance now, without waiting for a pause.
    SendNow,
    /// Writes down what was said, answered through
    /// [`Conversation::transcribed`] with the same `ask`.
    Transcribe {
        ask: u64,
        audio: Wav,
    },
    /// Sends the words to the agent as a spoken prompt.
    Prompt(String),
    /// Ends the agent's running turn.
    Cancel,
    BeginReply,
    /// The answer so far, to read aloud as it grows.
    FeedReply(String),
    /// The whole answer.
    FinishReply(String),
    StopReply,
}

#[derive(Debug)]
pub(crate) struct Conversation {
    phase: Phase,
    /// What was last written down of what the person said.
    heard: String,
    /// Whether speech started since the microphone opened, so there is
    /// something to send now.
    speech: bool,
    levels: VecDeque<f32>,
    /// What the agent does while it has said nothing yet.
    doing: Option<String>,
    /// Why what was said last could not be written down.
    notice: Option<String>,
    /// The answer to the prompt sent, followed in the transcript.
    turn: Option<SpokenTurn>,
    last_entry: Option<EntryId>,
    /// Whether the answer is being read aloud.
    answering: bool,
    /// The latest transcription asked for, while it is awaited.
    asked: u64,
    transcribing: bool,
    ended: bool,
}

impl Conversation {
    /// A conversation over a chat whose transcript is `transcript` now; it
    /// starts with [`Self::listen`].
    pub(crate) fn new(transcript: &Transcript) -> Self {
        Self {
            phase: Phase::Starting,
            heard: String::new(),
            speech: false,
            levels: VecDeque::with_capacity(LEVELS),
            doing: None,
            notice: None,
            turn: None,
            last_entry: transcript.last_entry_id(),
            answering: false,
            asked: 0,
            transcribing: false,
            ended: false,
        }
    }

    pub(crate) fn phase(&self) -> &Phase {
        &self.phase
    }

    pub(crate) fn heard(&self) -> &str {
        &self.heard
    }

    pub(crate) fn doing(&self) -> Option<&str> {
        self.doing.as_deref()
    }

    pub(crate) fn notice(&self) -> Option<&str> {
        self.notice.as_deref()
    }

    /// Whether there is speech to send before the pause ends it.
    pub(crate) fn can_send_now(&self) -> bool {
        self.phase == Phase::Listening && self.speech
    }

    /// How far the waves swing, from 0 to 1: with the voice while
    /// listening, steady while speaking, low while the agent works.
    pub(crate) fn amplitude(&self) -> f32 {
        match self.phase {
            Phase::Listening => {
                let sum: f32 = self.levels.iter().sum();
                let level = sum / self.levels.len().max(1) as f32;
                0.15 + 0.85 * level.clamp(0., 1.)
            }
            Phase::Speaking => 0.9,
            Phase::Working => 0.22,
            Phase::Starting => 0.1,
            Phase::Muted | Phase::Failed(_) => 0.04,
        }
    }

    pub(crate) fn listen(&mut self) -> Vec<Action> {
        if self.ended {
            return Vec::new();
        }
        self.phase = Phase::Starting;
        self.heard.clear();
        self.doing = None;
        self.speech = false;
        self.levels.clear();
        self.transcribing = false;
        vec![Action::Listen]
    }

    /// What the microphone reported.
    pub(crate) fn hear(&mut self, heard: Heard) -> Vec<Action> {
        if self.ended || !matches!(self.phase, Phase::Starting | Phase::Listening) {
            return Vec::new();
        }
        match heard {
            Heard::Level(level) => {
                self.phase = Phase::Listening;
                if self.levels.len() == LEVELS {
                    self.levels.pop_front();
                }
                self.levels.push_back(level);
                Vec::new()
            }
            Heard::Speaking => {
                self.phase = Phase::Listening;
                self.speech = true;
                Vec::new()
            }
            Heard::Utterance(audio) => {
                // The microphone closes, so it never hears the answer.
                self.phase = Phase::Working;
                self.asked += 1;
                self.transcribing = true;
                vec![
                    Action::StopListening,
                    Action::Transcribe {
                        ask: self.asked,
                        audio,
                    },
                ]
            }
            Heard::Failed(problem) => {
                self.phase = Phase::Failed(problem);
                vec![Action::StopListening]
            }
        }
    }

    /// What came of transcription `ask`. A failure shows a notice and the
    /// microphone opens again: the desktop has nothing to fall back on.
    pub(crate) fn transcribed(
        &mut self,
        ask: u64,
        words: Result<String, crate::voice::Error>,
    ) -> Vec<Action> {
        if self.ended || !self.transcribing || ask != self.asked {
            return Vec::new();
        }
        self.transcribing = false;
        let words = match words {
            Ok(words) => words.trim().to_owned(),
            Err(error) => {
                self.notice = Some(error.to_string());
                return self.listen();
            }
        };
        if words.is_empty() {
            return self.listen();
        }
        self.notice = None;
        self.heard.clone_from(&words);
        self.turn = Some(SpokenTurn::new(self.last_entry));
        self.answering = false;
        vec![Action::Prompt(words)]
    }

    /// The prompt could not be sent.
    pub(crate) fn send_failed(&mut self, problem: String) {
        self.turn = None;
        self.phase = Phase::Failed(problem);
    }

    /// Follows the answer in the chat's transcript as it changes.
    pub(crate) fn update(&mut self, transcript: &Transcript) -> Vec<Action> {
        self.last_entry = transcript.last_entry_id();
        let Some(turn) = self.turn.as_mut() else {
            return Vec::new();
        };
        turn.update(transcript);
        if !turn.arrived() && !turn.over() {
            return Vec::new();
        }
        let mut actions = Vec::with_capacity(2);
        if !self.answering {
            self.answering = true;
            actions.push(Action::BeginReply);
        }
        let answer = turn.answer();
        self.doing = if answer.is_empty() {
            turn.doing().map(str::to_owned)
        } else {
            None
        };
        if turn.over() {
            self.turn = None;
            actions.push(Action::FinishReply(answer));
        } else {
            actions.push(Action::FeedReply(answer));
        }
        actions
    }

    /// How reading the answer aloud goes: once it has been read to its
    /// end, the microphone opens again.
    pub(crate) fn reply(&mut self, speaking: bool, done: bool) -> Vec<Action> {
        if self.ended || !self.answering {
            return Vec::new();
        }
        if done {
            self.answering = false;
            self.turn = None;
            return self.listen();
        }
        if speaking && self.phase == Phase::Working {
            self.phase = Phase::Speaking;
        }
        Vec::new()
    }

    /// Stops the answer being read and listens at once.
    pub(crate) fn interrupt(&mut self) -> Vec<Action> {
        self.turn = None;
        self.answering = false;
        let mut actions = vec![Action::StopReply];
        actions.extend(self.listen());
        actions
    }

    /// Stops the agent's turn, if a prompt went, then listens.
    pub(crate) fn stop_agent(&mut self) -> Vec<Action> {
        let sent = self.turn.is_some();
        let mut actions = self.interrupt();
        if sent {
            actions.insert(0, Action::Cancel);
        }
        actions
    }

    pub(crate) fn toggle_mute(&mut self) -> Vec<Action> {
        match self.phase {
            Phase::Muted => self.listen(),
            Phase::Starting | Phase::Listening => {
                self.phase = Phase::Muted;
                self.speech = false;
                self.levels.clear();
                vec![Action::StopListening]
            }
            _ => Vec::new(),
        }
    }

    pub(crate) fn send_now(&mut self) -> Vec<Action> {
        if self.can_send_now() {
            vec![Action::SendNow]
        } else {
            Vec::new()
        }
    }

    /// Listens again after a failure.
    pub(crate) fn retry(&mut self) -> Vec<Action> {
        if matches!(self.phase, Phase::Failed(_)) {
            self.listen()
        } else {
            Vec::new()
        }
    }

    pub(crate) fn end(&mut self) -> Vec<Action> {
        self.ended = true;
        self.turn = None;
        self.answering = false;
        self.transcribing = false;
        vec![Action::StopReply, Action::StopListening]
    }
}

#[cfg(test)]
mod tests;
