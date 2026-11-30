use crate::context::{Context, Facts, Prompts, Told, split};
use sheprd_chat_protocol::{Device, Origin, Via};

fn origin(spoken: bool) -> Origin {
    let mut origin = Origin::new(Device::PhoneApp, Via::Relay);
    origin.spoken = spoken;
    origin
}

#[test]
fn a_spoken_message_asks_for_an_answer_to_hear_and_says_so_in_its_tag() {
    let mut context = Context::new(Prompts::default(), Facts::default(), Told::default());
    let spoken = context.before_prompt(Some(origin(true)), "one").unwrap();
    assert!(spoken.contains("said this message aloud"));
    assert!(spoken.contains(" spoken=\"yes\""));
    // The tag stays part of a note Sheprd wrote, not words that look like one.
    assert_eq!(split(&spoken).unwrap().0, spoken);
    // Each message says it again, and a typed one after it does not.
    let again = context.before_prompt(Some(origin(true)), "two").unwrap();
    assert!(again.contains("said this message aloud"));
    let typed = context.before_prompt(Some(origin(false)), "three").unwrap();
    assert!(!typed.contains("aloud"));
    assert!(!typed.contains("spoken="));
}

#[test]
fn speaking_does_not_move_the_person() {
    let mut context = Context::new(Prompts::default(), Facts::default(), Told::default());
    let first = context.before_prompt(Some(origin(false)), "one").unwrap();
    assert!(first.contains("Their screen is small"));
    let spoken = context.before_prompt(Some(origin(true)), "two").unwrap();
    assert!(!spoken.contains("Their screen is small"));
}
