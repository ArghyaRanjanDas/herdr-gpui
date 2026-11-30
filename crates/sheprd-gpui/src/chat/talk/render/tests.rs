use super::{SAID, clock, spoken};

#[test]
fn the_clock_and_the_spoken_caption() {
    assert_eq!(clock(0), "0:00");
    assert_eq!(clock(42), "0:42");
    assert_eq!(clock(3 * 60 + 5), "3:05");
    let (earlier, now) = spoken("Almost. Lint passed.", "Lint passed.");
    assert_eq!(
        (earlier.as_str(), now.as_str()),
        ("Almost.", "Lint passed.")
    );
    let long = "a".repeat(400);
    let (earlier, _) = spoken(&long, "");
    assert_eq!(earlier.chars().count(), SAID);
}
