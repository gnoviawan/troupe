use super::*;

const GUIDE: &str = "`read_cards_guide`";

#[test]
fn an_agent_that_was_told_nothing_gets_the_whole_contract_once() {
    let first = note(Told::Nothing, true).expect("a first note");
    for needle in ["`set_session_title`", "`plan`", "`ask_user`", GUIDE] {
        assert!(first.contains(needle), "missing {needle}");
    }
    assert_eq!(note(Told::Contract { cards: true }, true), None);
    assert!(!contract(false).contains(GUIDE));
}

#[test]
fn a_running_chat_hears_only_what_changed() {
    let on = note(Told::Contract { cards: false }, true).expect("cards went on");
    assert!(on.contains(GUIDE) && !on.contains("`set_session_title`"));
    let off = note(Told::Contract { cards: true }, false).expect("cards went off");
    assert!(off.contains("Cards are off") && !off.contains("`set_session_title`"));
}

#[test]
fn a_reopened_chat_hears_whether_cards_are_on() {
    assert!(note(Told::Reopened, true).expect("a note").contains(GUIDE));
    assert!(note(Told::Reopened, false)
        .expect("a note")
        .contains("Cards are off"));
}

#[test]
fn a_title_made_from_a_prompt_ends_before_the_note() {
    let note = note(Told::Nothing, true).expect("a note");
    let cut: String = format!("Fix it{note}").chars().take(60).collect();
    assert_eq!(title_without_note(&cut).as_deref(), Some("Fix it"));
    assert_eq!(title_without_note("Fix it").as_deref(), Some("Fix it"));
    let joined = cut.split_whitespace().collect::<Vec<_>>().join(" ");
    assert_eq!(title_without_note(&joined).as_deref(), Some("Fix it"));
    let dots = format!("{}...", &joined[..40]);
    assert_eq!(title_without_note(&dots).as_deref(), Some("Fix it"));
    assert_eq!(title_without_note(&note), None);
    let tag = "Drop <troupe-context> from titles";
    assert_eq!(title_without_note(tag).as_deref(), Some(tag));
}

#[test]
fn a_replayed_message_loses_the_notes_and_nothing_else() {
    let note = note(Told::Nothing, true).expect("a note");
    assert_eq!(without_notes(&format!("Fix it{note}")), "Fix it");
    assert_eq!(without_notes(&format!("One{note}Two{note}")), "OneTwo");
    let tag = "See <troupe-context> here";
    assert_eq!(without_notes(tag), tag);
    assert_eq!(without_notes(&format!("{tag}{note}")), tag);
}

#[test]
fn a_title_cut_inside_the_tag_loses_the_rest_of_it() {
    for cut in ["Fix it <t", "Fix it <tro", "Fix it <troupe-conte"] {
        assert_eq!(title_without_note(cut).as_deref(), Some("Fix it"));
    }
    assert_eq!(title_without_note("Use <table").as_deref(), Some("Use <table"));
}
