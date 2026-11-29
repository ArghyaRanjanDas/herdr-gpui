//! A conversation's turns, with the window's side played by the test.
#![allow(clippy::unwrap_used)]
use super::*;
use sheprd_chat_protocol::{Entry, EntryKind, Status};

fn user(id: u64, text: &str) -> Entry {
    Entry {
        id: EntryId(id),
        kind: EntryKind::User {
            text: text.into(),
            files: 0,
            note: None,
            guest: None,
        },
    }
}

fn agent(id: u64, text: &str) -> Entry {
    Entry {
        id: EntryId(id),
        kind: EntryKind::Agent { text: text.into() },
    }
}

fn transcript(entries: Vec<Entry>, status: Status) -> Transcript {
    let mut transcript = Transcript::new("Claude");
    transcript.entries = entries;
    transcript.status = status;
    transcript
}

fn audio() -> Wav {
    Wav::new(16_000, vec![0; 160])
}

/// A conversation that heard one utterance and asked for it to be
/// written down; returns the ask.
fn heard_one(conversation: &mut Conversation) -> u64 {
    assert_eq!(conversation.listen(), vec![Action::Listen]);
    assert!(conversation.hear(Heard::Level(0.5)).is_empty());
    assert_eq!(conversation.phase(), &Phase::Listening);
    conversation.hear(Heard::Speaking);
    let actions = conversation.hear(Heard::Utterance(audio()));
    assert_eq!(conversation.phase(), &Phase::Working);
    match actions.as_slice() {
        [
            Action::StopListening,
            Action::Transcribe { ask, audio: heard },
        ] if *heard == audio() => *ask,
        other => panic!("stop and transcribe, got {other:?}"),
    }
}

#[test]
fn a_spoken_prompt_is_answered_aloud_then_it_listens_again() {
    let earlier = transcript(vec![agent(1, "Earlier.")], Status::Idle);
    let mut conversation = Conversation::new(&earlier);
    let ask = heard_one(&mut conversation);
    assert_eq!(
        conversation.transcribed(ask, Ok(" Did CI pass? ".into())),
        vec![Action::Prompt("Did CI pass?".into())]
    );
    assert_eq!(conversation.heard(), "Did CI pass?");

    // Nothing to read before the prompt reaches the chat.
    assert!(conversation.update(&earlier).is_empty());
    let asked = vec![agent(1, "Earlier."), user(2, "Did CI pass?")];
    assert_eq!(
        conversation.update(&transcript(asked.clone(), Status::Working)),
        vec![Action::BeginReply, Action::FeedReply(String::new())]
    );
    let mut answered = asked;
    answered.push(agent(3, "Almost."));
    assert_eq!(
        conversation.update(&transcript(answered.clone(), Status::Working)),
        vec![Action::FeedReply("Almost.".into())]
    );
    assert!(conversation.reply(true, false).is_empty());
    assert_eq!(conversation.phase(), &Phase::Speaking);
    assert_eq!(
        conversation.update(&transcript(answered, Status::Idle)),
        vec![Action::FinishReply("Almost.".into())]
    );
    assert!(conversation.reply(true, false).is_empty());
    assert_eq!(conversation.reply(false, true), vec![Action::Listen]);
    assert_eq!(conversation.phase(), &Phase::Starting);
}

#[test]
fn a_failed_transcription_shows_a_notice_and_listens_again() {
    let mut conversation = Conversation::new(&Transcript::default());
    let ask = heard_one(&mut conversation);
    let actions = conversation.transcribed(ask, Err(crate::voice::Error::TranscriptionStatus(401)));
    assert_eq!(actions, vec![Action::Listen]);
    assert!(conversation.notice().unwrap().contains("401"));
    // Silence written down is nothing to send either.
    let ask = heard_one(&mut conversation);
    assert_eq!(
        conversation.transcribed(ask, Ok("  ".into())),
        vec![Action::Listen]
    );
    // The notice stays until something is sent.
    assert!(conversation.notice().is_some());
    let ask = heard_one(&mut conversation);
    conversation.transcribed(ask, Ok("Hello".into()));
    assert_eq!(conversation.notice(), None);
}

#[test]
fn a_late_transcription_is_dropped() {
    let mut conversation = Conversation::new(&Transcript::default());
    let first = heard_one(&mut conversation);
    // Stopped while it was being written down, then said something else.
    conversation.stop_agent();
    let second = heard_one(&mut conversation);
    assert!(conversation.transcribed(first, Ok("old".into())).is_empty());
    assert_eq!(
        conversation.transcribed(second, Ok("new".into())),
        vec![Action::Prompt("new".into())]
    );
}

#[test]
fn interrupting_stops_the_voice_and_stopping_the_agent_cancels_its_turn() {
    let mut conversation = Conversation::new(&Transcript::default());
    let ask = heard_one(&mut conversation);
    conversation.transcribed(ask, Ok("Go".into()));
    assert_eq!(
        conversation.stop_agent(),
        vec![Action::Cancel, Action::StopReply, Action::Listen]
    );
    let ask = heard_one(&mut conversation);
    conversation.transcribed(ask, Ok("Again".into()));
    conversation.update(&transcript(
        vec![user(1, "Again"), agent(2, "Sure.")],
        Status::Working,
    ));
    conversation.reply(true, false);
    assert_eq!(
        conversation.interrupt(),
        vec![Action::StopReply, Action::Listen]
    );
    // The answer interrupted is no longer followed.
    assert!(
        conversation
            .update(&transcript(
                vec![user(1, "Again"), agent(2, "Sure. More.")],
                Status::Working,
            ))
            .is_empty()
    );
}

#[test]
fn muting_closes_the_microphone_until_unmuted() {
    let mut conversation = Conversation::new(&Transcript::default());
    conversation.listen();
    assert_eq!(conversation.toggle_mute(), vec![Action::StopListening]);
    assert_eq!(conversation.phase(), &Phase::Muted);
    assert!(conversation.hear(Heard::Speaking).is_empty());
    assert_eq!(conversation.phase(), &Phase::Muted);
    assert_eq!(conversation.toggle_mute(), vec![Action::Listen]);
    // Muting does nothing while the agent answers.
    heard_one(&mut conversation);
    assert!(conversation.toggle_mute().is_empty());
}

#[test]
fn send_now_needs_speech_and_failures_try_again() {
    let mut conversation = Conversation::new(&Transcript::default());
    conversation.listen();
    conversation.hear(Heard::Level(0.1));
    assert!(conversation.send_now().is_empty());
    conversation.hear(Heard::Speaking);
    assert_eq!(conversation.send_now(), vec![Action::SendNow]);

    assert_eq!(
        conversation.hear(Heard::Failed("No microphone is available.".into())),
        vec![Action::StopListening]
    );
    assert_eq!(
        conversation.phase(),
        &Phase::Failed("No microphone is available.".into())
    );
    assert_eq!(conversation.retry(), vec![Action::Listen]);
    assert!(conversation.retry().is_empty());

    let ask = heard_one(&mut conversation);
    conversation.transcribed(ask, Ok("Hi".into()));
    conversation.send_failed("Not attached.".into());
    assert_eq!(conversation.phase(), &Phase::Failed("Not attached.".into()));
}

#[test]
fn the_waves_follow_the_voice_and_the_phase() {
    let mut conversation = Conversation::new(&Transcript::default());
    conversation.listen();
    assert!((conversation.amplitude() - 0.1).abs() < 1e-6);
    for _ in 0..8 {
        conversation.hear(Heard::Level(1.));
    }
    assert!((conversation.amplitude() - 1.).abs() < 1e-6);
    conversation.hear(Heard::Level(0.));
    assert!(conversation.amplitude() < 1.);
    conversation.toggle_mute();
    assert!(conversation.amplitude() < 0.1);
}

#[test]
fn an_ended_conversation_does_nothing_more() {
    let mut conversation = Conversation::new(&Transcript::default());
    let ask = heard_one(&mut conversation);
    assert_eq!(
        conversation.end(),
        vec![Action::StopReply, Action::StopListening]
    );
    assert!(conversation.transcribed(ask, Ok("late".into())).is_empty());
    assert!(conversation.listen().is_empty());
    assert!(conversation.hear(Heard::Speaking).is_empty());
}
