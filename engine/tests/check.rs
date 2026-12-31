//! What the checker does with whole sentences.
use engine::check::Checker;

fn found(english: &str, text: &str, words: &[&str]) -> Vec<(String, String, bool)> {
    let words: Vec<String> = words.iter().map(|w| w.to_string()).collect();
    let mut checker = Checker::new(english);
    let list = checker.check(text, &words);
    let units: Vec<u16> = text.encode_utf16().collect();
    for f in &list {
        // The window cuts the note at these places, so they must be exact.
        assert_eq!(String::from_utf16(&units[f.s..f.e]).unwrap(), f.from);
    }
    list.into_iter().map(|f| (f.from, f.to, f.sure)).collect()
}

fn one(text: &str, from: &str, to: &str, sure: bool) {
    assert_eq!(
        found("in", text, &[]),
        [(from.into(), to.into(), sure)],
        "{text}"
    );
}

#[test]
fn clear_typos_are_sure() {
    one("The temperture is high", "temperture", "temperature", true);
    one("Send it befor Friday", "befor", "before", true);
}

#[test]
fn grammar_is_only_ever_asked_about() {
    one("He have two books", "have", "has", false);
    one("I have went to the office", "went", "gone", false);
    one("I could of gone", "could of", "could have", false);
    one(
        "We discussed about the plan",
        "discussed about",
        "discussed",
        false,
    );
}

#[test]
fn correct_notes_are_left_alone() {
    for text in [
        "Priya and Anil will meet Suresh at Koramangala.",
        "Buy atta, paneer and jeera from the kirana shop.",
        "Mail ravi@example.com or see example.com/adress or teh_file.",
        "Milk, eggs and bread.\nTomatoes, onions, coriander.\nMedicine for Dad.",
        "Website launch moved from 20 March to 3 April. Budget is 4.5 lakh.",
        "He could of course come later.",
        "Naïve café 😀 plan with a colour printer.",
        "नमस्ते, call me tomorrow.",
        "",
    ] {
        assert_eq!(found("in", text, &[]), [], "{text}");
    }
}

#[test]
fn places_are_right_after_an_emoji() {
    one("😀👍🏽 see the temperture", "temperture", "temperature", true);
}

#[test]
fn a_word_with_a_wrong_letter_is_asked_about_not_changed() {
    for text in [
        "buy zista and milk",
        "the chappar is new",
        "a nice gulaf plant",
    ] {
        assert!(found("in", text, &[]).iter().all(|f| !f.2), "{text}");
    }
    assert_eq!(found("in", "pista, gulab, chappal and wifi", &[]), []);
}

#[test]
fn my_words_are_never_touched() {
    assert_eq!(found("in", "The temperture is high", &["Temperture"]), []);
}

#[test]
fn spelling_follows_the_chosen_english() {
    let to = |english, text| found(english, text, &[]).first().map(|f| f.1.clone());
    assert_eq!(to("in", "a nice color here").as_deref(), Some("colour"));
    assert_eq!(to("gb", "a nice color here").as_deref(), Some("colour"));
    assert_eq!(to("us", "a nice colour here").as_deref(), Some("color"));
    assert_eq!(to("us", "a nice color here"), None);
}

#[test]
fn a_two_page_note_is_checked_quickly() {
    let page = "Ravi said the website launch is moved because the payment page is not ready. ";
    let text = page.repeat(80);
    let mut checker = Checker::new("in");
    checker.check(&text, &[]);
    let start = std::time::Instant::now();
    checker.check(&text, &[]);
    assert!(start.elapsed().as_millis() < 1500);
}

#[test]
fn short_and_joined_words_are_asked_about() {
    one("I need tp go home", "tp", "to", false);
    one("Call me if yu can", "yu", "you", false);
    one("I am here when iam free", "iam", "I am", false);
    assert_eq!(found("in", "The tv and ac in my flat are on", &[]), []);
}

#[test]
fn a_name_at_the_start_of_a_sentence_is_never_asked_about() {
    assert_eq!(
        found("in", "Deepthi came. Ishaan left. Zoya slept", &[]),
        []
    );
}
