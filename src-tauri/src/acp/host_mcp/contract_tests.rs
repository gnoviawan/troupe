use super::*;

#[test]
fn an_agent_that_was_told_nothing_gets_the_whole_contract_once() {
    let first = note(Told::Nothing, true).expect("a first note");
    for needle in [
        "`set_session_title`",
        "`plan`",
        "`ask_user`",
        "`read_cards_guide`",
    ] {
        assert!(first.contains(needle), "missing {needle}");
    }
    assert_eq!(note(Told::Contract { cards: true }, true), None);
    assert!(!note(Told::Nothing, false)
        .expect("a first note")
        .contains("openui"));
}

#[test]
fn a_running_chat_hears_only_what_changed() {
    let on = note(Told::Contract { cards: false }, true).expect("cards went on");
    assert!(on.contains("`read_cards_guide`") && !on.contains("`set_session_title`"));
    let off = note(Told::Contract { cards: true }, false).expect("cards went off");
    assert!(off.contains("turned cards off"));
}

#[test]
fn a_reopened_chat_hears_that_cards_are_on() {
    assert!(note(Told::Reopened, true)
        .expect("a note")
        .contains("`read_cards_guide`"));
    assert_eq!(note(Told::Reopened, false), None);
}

#[test]
fn a_replayed_message_loses_the_notes_and_nothing_else() {
    let note = note(Told::Nothing, true).expect("a note");
    assert_eq!(without_notes(&format!("Fix it{note}")), "Fix it");
    assert_eq!(without_notes(&format!("One{note}Two{note}")), "OneTwo");
    assert_eq!(
        without_notes("See <troupe-context> here"),
        "See <troupe-context> here"
    );
}
