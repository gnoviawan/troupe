use super::*;

fn text(text: &str) -> Vec<ContentBlock> {
    vec![ContentBlock::Text(TextContent::new(text))]
}

#[test]
fn the_note_follows_the_users_words_until_the_agent_took_it() {
    let mut state = DriverState::default();
    state.note_opened("s", Told::Nothing);

    let mut failed = text("Fix it");
    assert!(state.brief_prompt("s", &mut failed, false).is_some());
    assert_eq!(failed.len(), 2);
    assert_eq!(failed[0], text("Fix it")[0]);

    let mut again = text("Fix it");
    let told = state
        .brief_prompt("s", &mut again, false)
        .expect("still due");
    state.note_heard("s", told);

    let mut next = text("And this");
    assert_eq!(state.brief_prompt("s", &mut next, false), None);
    assert_eq!(next, text("And this"));
}

#[test]
fn a_command_goes_out_as_typed() {
    let mut state = DriverState::default();
    state.note_opened("s", Told::Nothing);
    for typed in ["/compact", "\u{feff}/compact"] {
        let mut command = text(typed);
        assert_eq!(state.brief_prompt("s", &mut command, true), None);
        assert_eq!(command, text(typed));
    }
}

#[test]
fn a_session_without_host_tools_gets_no_note() {
    let mut state = DriverState::default();
    let mut content = text("Fix it");
    assert_eq!(state.brief_prompt("s", &mut content, true), None);
    state.note_opened("s", Told::Nothing);
    state.remove_session_root("s");
    assert_eq!(state.brief_prompt("s", &mut content, true), None);
    assert_eq!(content, text("Fix it"));
}

#[test]
fn a_session_opened_again_in_place_still_hears_that_cards_went_off() {
    let mut state = DriverState::default();
    state.note_opened("s", Told::Contract { cards: true });
    state.note_opened("s", Told::Reopened);
    let mut same = text("Fix it");
    assert_eq!(state.brief_prompt("s", &mut same, true), None);
    let mut off = text("Fix it");
    assert!(state.brief_prompt("s", &mut off, false).is_some());
}
