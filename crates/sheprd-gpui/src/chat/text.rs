//! Durations and turn summaries a chat shows, written from the typed values
//! herdr-chat-protocol keeps. Its `display` helpers write them in English
//! for herdr-acp's own view; the window writes them in its language.

use crate::i18n::fl;
use chrono::{DateTime, Local};
use sheprd_chat_protocol::{TurnEnd, TurnSummary, display};

/// `950ms`, `12s`, `3m 4s`, or `1h 2m`.
pub(crate) fn duration(ms: u64) -> String {
    let seconds = ms / 1000;
    match seconds {
        0 => fl!("chat-text-milliseconds", ms = ms),
        1..60 => fl!("chat-text-seconds", seconds = seconds),
        60..3600 => fl!(
            "chat-text-minutes",
            minutes = seconds / 60,
            seconds = seconds % 60
        ),
        _ => fl!(
            "chat-text-hours",
            hours = seconds / 3600,
            minutes = seconds % 3600 / 60
        ),
    }
}

/// The divider where another agent took over the conversation.
pub(crate) fn handoff(handoff: &sheprd_chat_protocol::HandedOver) -> String {
    let agent = handoff.to.display_name();
    let line = if handoff.resumed {
        fl!("chat-handoff-resumed", agent = agent, kept = handoff.kept)
    } else {
        fl!("chat-handoff-fresh", agent = agent, kept = handoff.kept)
    };
    if handoff.omitted == 0 {
        return line;
    }
    fl!(
        "chat-handoff-omitted",
        line = line,
        omitted = handoff.omitted
    )
}

const MINUTE_MS: u64 = 60_000;

/// One deadline shared by the turn dividers drawn in a window. Only rendering
/// an age arms it, so a hidden transcript stops requesting refreshes.
#[derive(Default)]
pub(super) struct AgeClock {
    next_ms: std::cell::Cell<Option<u64>>,
}

impl AgeClock {
    pub(super) fn label(&self, ended_ms: Option<u64>, now_ms: u64) -> Option<String> {
        let ended_ms = ended_ms?;
        finished_at(ended_ms)?;
        let elapsed = now_ms.saturating_sub(ended_ms);
        let minutes = elapsed / MINUTE_MS;
        let next = now_ms
            .max(ended_ms)
            .saturating_add(MINUTE_MS - elapsed % MINUTE_MS);
        self.next_ms
            .set(Some(self.next_ms.get().map_or(next, |old| old.min(next))));
        Some(match minutes {
            0 => fl!("ago-now"),
            1..60 => fl!("ago-minutes", count = minutes),
            _ => fl!(
                "chat-text-hours-ago",
                hours = minutes / 60,
                minutes = format!("{:02}", minutes % 60)
            ),
        })
    }

    pub(super) fn refresh_due(&self, now_ms: u64) -> bool {
        if self.next_ms.get().is_some_and(|at| now_ms >= at) {
            self.next_ms.set(None);
            return true;
        }
        false
    }
}

fn finished_at(ms: u64) -> Option<DateTime<chrono::Utc>> {
    DateTime::from_timestamp_millis(i64::try_from(ms).ok()?)
}

/// The turn divider includes the local finish time when the transcript records it.
pub(crate) fn turn(summary: &TurnSummary) -> String {
    let duration = duration(summary.duration_ms);
    let ended = match summary.end {
        TurnEnd::Done => fl!("chat-text-turn-done", duration = duration),
        TurnEnd::Cancelled => fl!("chat-text-turn-cancelled", duration = duration),
        TurnEnd::Limit => fl!("chat-text-turn-limit", duration = duration),
        TurnEnd::Refused => fl!("chat-text-turn-refused", duration = duration),
        TurnEnd::Failed => fl!("chat-text-turn-failed", duration = duration),
        TurnEnd::Other => fl!("chat-text-turn-other", duration = duration),
    };
    let ended = match summary.ended_ms.and_then(finished_at) {
        Some(at) => fl!(
            "chat-text-turn-time",
            turn = ended,
            time = at.with_timezone(&Local).format("%H:%M").to_string()
        ),
        None => ended,
    };
    let Some(tokens) = &summary.tokens else {
        return ended;
    };
    // Token counts in the protocol's short form: `950`, `18.6k`, `1.2M`.
    let (input, output) = (
        display::tokens(tokens.input),
        display::tokens(tokens.output),
    );
    if tokens.thought > 0 {
        fl!(
            "chat-text-turn-tokens-thinking",
            turn = ended,
            input = input,
            output = output,
            thought = display::tokens(tokens.thought)
        )
    } else {
        fl!(
            "chat-text-turn-tokens",
            turn = ended,
            input = input,
            output = output
        )
    }
}

#[cfg(test)]
mod tests;
