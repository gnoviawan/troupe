use super::*;

fn turn() -> Turn {
    Turn {
        member_id: "raka".into(),
        member_name: "Raka".into(),
        from_member_id: Some("nina".into()),
        from_member_name: Some("Nina".into()),
        ..Turn::default()
    }
}

#[test]
fn every_state_has_a_word() {
    let word = |state| state_word(&Turn { state, ..turn() }, false);
    assert_eq!(word(TurnState::Queued), "Waiting");
    assert_eq!(word(TurnState::Running), "Writing");
    assert_eq!(word(TurnState::Done), "Done");
    assert_eq!(word(TurnState::Failed), "Didn't finish");
    assert_eq!(word(TurnState::Stopped), "Stopped");
    assert!(!word(TurnState::Refused).is_empty() && !word(TurnState::Other).is_empty());
    assert_eq!(state_word(&Turn { state: TurnState::Running, ..turn() }, true), "Needs you");
    let done = Turn { state: TurnState::Done, ..turn() };
    assert_eq!((state_word(&done, true), needs_words(&done).as_str()), ("Chat needs you", "Raka's chat needs you"));
    assert_eq!(needs_words(&Turn { state: TurnState::Running, ..turn() }), "Raka needs you");
}

#[test]
fn every_reason_has_words() {
    let words = |reason: &str| failure_words(&Turn { reason: Some(reason.into()), ..turn() }, None);
    for reason in [
        "member_gone",
        "waited_too_long",
        "still_working",
        "turn_failed",
        "host_stopped",
        "agent_not_installed",
        "agent_did_not_start",
        "chat_did_not_open",
        "chat_unavailable",
        "chat_refused_the_turn",
        "crew_unavailable",
        "group_deleted",
        "not_in_group",
        "account_move_failed",
        "cannot_ask_first",
        "a_reason_from_next_year",
    ] {
        let words = words(reason);
        assert!(words.ends_with('.') && !words.contains('_'), "{reason}: {words}");
    }
    assert_eq!(words("host_stopped"), "Troupe stopped while Raka was working. Check Raka's chat before you try again.");
    assert_eq!(words("a_reason_from_next_year"), "Something went wrong while Raka was working.");
}

#[test]
fn a_turn_in_a_new_chat_says_why() {
    let told = Turn { reason: Some("new_chat".into()), state: TurnState::Done, ..turn() };
    let words = "Raka's earlier chat didn't open any more, so Raka goes on in a new one.";
    assert_eq!(new_chat_words(&told).as_deref(), Some(words));
    assert_eq!(new_chat_words(&turn()), None);
}

#[test]
fn a_turn_that_could_not_ask_first_was_not_sent() {
    let refused = Turn { reason: Some("cannot_ask_first".into()), ..turn() };
    let words = |member: bool, group: Option<&str>| failure_words(&refused, Some(AskedBy { member, group }));
    let start = "Nothing was sent: Raka's agent couldn't be set to ask you first.";
    let shop = Some("Shop team");
    assert_eq!(words(true, None), format!("{start} Give Raka another agent, or set Raka to \"Just do it\"."));
    assert_eq!(words(true, shop), format!("{start} Give Raka another agent, or set Raka and Shop team to \"Just do it\"."));
    assert_eq!(words(false, shop), format!("{start} Give Raka another agent, or set Shop team to \"Just do it\"."));
    assert_eq!(words(false, None), format!("{start} A sub-agent of Raka may still work for a group that asks. Try again when it is done."));
    assert_eq!(failure_words(&refused, None), start, "a setting is not known");
}

#[test]
fn a_refused_hand_off_says_why() {
    let words = |reason: &str| refused_words(&Turn { reason: Some(reason.into()), ..turn() });
    assert_eq!(words("not_in_group"), "Tried to ask Raka · Raka isn't in this group");
    assert_eq!(words("not_teammate"), "Tried to ask Raka · Raka isn't Nina's teammate");
    for reason in ["hop_cap", "turn_cap", "request_cap", "new_rule"] {
        assert!(!words(reason).contains('_'), "{reason}");
    }
}

#[test]
fn a_waiting_turn_says_what_for() {
    let words = |waiting| waiting_words(&Turn { state: TurnState::Queued, waiting, ..turn() });
    assert_eq!(words(Some(Waiting::Busy)), "Raka is busy. Next up.");
    assert_eq!(words(Some(Waiting::Paused)), "Waiting, the crew is paused.");
    assert_eq!(words(None), "Raka is next.");
}

#[test]
fn the_header_says_for_whom() {
    let words = |cause, leads, detailed| cause_words(&Turn { cause, ..turn() }, leads, detailed);
    assert_eq!(words(Cause::Handoff, false, false).as_deref(), Some("for Nina"));
    assert_eq!(words(Cause::Cap, true, false).as_deref(), Some("leads"));
    assert_eq!(words(Cause::Cap, false, false), None);
    assert_eq!(words(Cause::Message, true, true), None);
    assert_eq!(words(Cause::Replies, false, false), None);
    for cause in [Cause::Replies, Cause::Cap, Cause::Continue, Cause::Other] {
        assert!(words(cause, false, true).is_some(), "{cause:?}");
    }
    // Their own earlier turn is nobody to answer to.
    let own = Turn { cause: Cause::Handoff, from_member_id: Some("raka".into()), ..turn() };
    assert_eq!(cause_words(&own, false, false), None);
}

#[test]
fn a_hand_off_without_a_title_uses_what_was_asked() {
    assert_eq!(title(&Turn { title: Some(" Check stock ".into()), ..turn() }), "Check stock");
    assert_eq!(title(&Turn { ask: Some("\nHow much is left?\nThanks".into()), ..turn() }), "How much is left?");
    assert_eq!(title(&turn()), "Nina asked Raka");
}

#[test]
fn times_and_limits_read_short() {
    let read: Vec<String> = [900, 41_200, 120_000, 130_000, 3_600_000, 3_900_000, -5].into_iter().map(duration).collect();
    assert_eq!(read, ["0.9s", "41s", "2m", "2m 10s", "1h", "1h 5m", "0.0s"]);
    assert_eq!(hop_words(&Turn { hop: 1, hop_cap: 3, ..turn() }).as_deref(), Some("hand-off 1 of 3"));
    assert_eq!(hop_words(&turn()), None);
    assert_eq!((more_words(1), more_words(3)), ("Let them try 1 more time".to_owned(), "Let them try 3 more times".to_owned()));
}

#[test]
fn the_foot_says_who_answers() {
    assert_eq!(foot(Some("Nina"), false), "Nina picks who answers unless you @mention someone");
    assert_eq!(foot(None, false), "@mention who should answer");
    assert_eq!(foot(Some("Nina"), true), "Hand-offs wait while your crew is paused.");
    assert_eq!(empty(Some("Nina")), "Say what you need. Nina picks who does it.");
}

#[test]
fn a_finished_hand_off_names_who_still_works_below_it() {
    let asked = Turn { member_id: "bima".into(), member_name: "Bima".into(), state: TurnState::Done, ..turn() };
    let raka = |state| Turn { member_id: "raka".into(), member_name: "Raka".into(), state, ..turn() };
    assert_eq!(below_words(&asked, &raka(TurnState::Running), false), "Raka is working");
    assert_eq!(below_words(&asked, &raka(TurnState::Queued), false), "Waiting for Raka");
    assert_eq!(below_words(&asked, &raka(TurnState::Running), true), "Raka needs you");
    let own = Turn { state: TurnState::Running, ..asked.clone() };
    assert_eq!(below_words(&asked, &own, false), "Writing");
}
