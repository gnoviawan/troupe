use serde_json::json;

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
    assert_eq!(word(TurnState::Running), "Working");
    assert_eq!(word(TurnState::Done), "Done");
    assert_eq!(word(TurnState::Failed), "Didn't work");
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
        "no_free_place",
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
        "went_in_circles",
        "a_reason_from_next_year",
    ] {
        let words = words(reason);
        assert!(words.ends_with('.') && !words.contains('_'), "{reason}: {words}");
    }
    assert_eq!(words("host_stopped"), "Troupe stopped while Raka was working. Check Raka's chat before you try again.");
    assert_eq!(words("a_reason_from_next_year"), "Something went wrong while Raka was working.");
}

#[test]
fn a_turn_that_went_in_circles_says_how_often_when_the_host_does() {
    let words = |fields: serde_json::Value| {
        let mut turn = json!({"id": "t1", "memberName": "Raka", "state": "failed", "reason": "went_in_circles"});
        turn.as_object_mut().expect("a turn").extend(fields.as_object().expect("fields").clone());
        failure_words(&serde_json::from_value(turn).expect("a turn"), None)
    };
    assert_eq!(words(json!({"times": 5})), "Raka stopped. The same step gave the same answer 5\u{a0}times.");
    for silent in [json!({}), json!({"times": null}), json!({"times": "five"})] {
        assert_eq!(words(silent), "Raka stopped. The same step gave the same answer again and again.");
    }
    assert_eq!(words(json!({"times": 5, "reason": "turn_failed"})), "Something went wrong while Raka was working.");
}

/// A group's work is in no chat a person has with the member.
#[test]
fn a_groups_turn_does_not_send_the_user_to_the_members_own_chat() {
    let words = |reason: &str| {
        failure_words(&Turn { reason: Some(reason.into()), group_id: Some("shop".into()), ..turn() }, None)
    };
    assert_eq!(words("still_working"), "Raka is still working after 2 hours. The answer comes as a new message.");
    assert_eq!(words("host_stopped"), "Troupe stopped while Raka was working. Check Raka's work before you try again.");
}

#[test]
fn a_turn_that_ended_a_command_says_so() {
    let told: Turn = serde_json::from_value(serde_json::json!({"id": "t", "memberName": "Raka", "commandsStopped": true})).expect("a turn");
    assert_eq!(stopped_words(&told).as_deref(), Some("What Raka still had running in the background was stopped."));
    assert_eq!(stopped_words(&turn()), None);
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
    let start = "Nothing was sent: Raka's AI couldn't be set to ask you first.";
    let shop = Some("Shop team");
    assert_eq!(words(true, None), format!("{start} Give Raka another AI, or let Raka act without asking."));
    assert_eq!(words(true, shop), format!("{start} Give Raka another AI, or let Raka and Shop team act without asking."));
    assert_eq!(words(false, shop), format!("{start} Give Raka another AI, or let Shop team act without asking."));
    assert_eq!(words(false, None), format!("{start} Raka may still have work running for a group that asks. Try again when it is done."));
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
    let group = |id: &str| (id == "shop-team").then_some("Shop team");
    let queued = |waiting| Turn { state: TurnState::Queued, waiting, group_id: Some("launch".into()), ..turn() };
    let said = |turn: &Turn, paused| waiting_words(turn, group, Waiter { paused, needs_you: false });
    let words = |waiting| said(&queued(waiting), false).words;
    assert_eq!(words(Some(Waiting::Paused)), "Waiting, the crew is paused.");
    assert_eq!(words(None), "Raka is next.");
    assert_eq!(said(&queued(Some(Waiting::Paused)), true).words, "Waiting, Raka is paused.");
    // An older host says no more than that they are busy, or that the computer is.
    assert_eq!(words(Some(Waiting::Busy)), "Raka is on another job. Starts after that.");
    let host = |working| said(&Turn { waits_for: Some(WaitsFor::Host), working, ..queued(Some(Waiting::Busy)) }, false).words;
    assert_eq!(host(Some(6)), "Waiting, 6 jobs run already. Starts when one is done.");
    assert_eq!(host(Some(1)), "Waiting, 1 job runs already. Starts when it is done.");
    for unknown in [None, Some(0)] {
        assert_eq!(host(unknown), "Waiting. Starts when another job is done.");
    }
}

#[test]
fn a_waiting_turn_says_where_its_member_works() {
    let group = |id: &str| (id == "shop-team").then_some("Shop team");
    let said = |place, needs_you| {
        let waits_for = Some(WaitsFor::Place(place));
        let turn = Turn { state: TurnState::Queued, waiting: Some(Waiting::Busy), waits_for, group_id: Some("launch".into()), ..turn() };
        waiting_words(&turn, group, Waiter { paused: false, needs_you })
    };
    let in_group = |id: &str| Some(CrewPlace::Group { id: id.into() });
    for (place, works, needs) in [
        (in_group("shop-team"), "is working in Shop team.", "needs your answer in Shop team first."),
        (in_group("launch"), "is still on something here.", "needs your answer here first."),
        (in_group("gone"), "is working in another chat.", "needs your answer in another chat first."),
        (None, "is working in another chat.", "needs your answer in another chat first."),
        (Some(CrewPlace::Personal), "is working in the chat with you.", "needs your answer in the chat with you first."),
        (Some(CrewPlace::Teammates), "is working for a teammate.", "needs your answer in another chat first."),
        (Some(CrewPlace::Initiative), "is working on an idea.", "needs your answer in another chat first."),
    ] {
        let way_there = if place == in_group("shop-team") {
            Some((BusyIn::Group("shop-team".into()), "Shop team"))
        } else if place == Some(CrewPlace::Personal) {
            Some((BusyIn::Own, "the chat with you"))
        } else if place.is_some() && place != in_group("launch") {
            Some((BusyIn::Other, "another chat"))
        } else {
            None
        };
        for (needs_you, words) in [(false, works), (true, needs)] {
            let said = said(place.clone(), needs_you);
            assert_eq!(said.words, format!("Waiting, Raka {words}"));
            let way = said.way.as_ref().map(|(way, at)| (way.clone(), &said.words[at.clone()]));
            // Work for a teammate or on an idea names no chat.
            assert_eq!(way, way_there.clone().filter(|(_, name)| words.contains(name)), "{words}");
        }
    }
}

#[test]
fn a_waiting_turn_says_that_a_change_to_the_apps_waits() {
    let waits = |place, apps_wait, needs_you| {
        let turn = Turn {
            state: TurnState::Queued,
            waiting: Some(Waiting::Busy),
            waits_for: Some(WaitsFor::Place(Some(place))),
            apps_wait,
            group_id: Some("launch".into()),
            ..turn()
        };
        let said = waiting_words(&turn, |_| None, Waiter { paused: false, needs_you });
        assert_eq!(said.way, None);
        said.words
    };
    let here = || CrewPlace::Group { id: "launch".into() };
    assert_eq!(waits(here(), true, false), "Raka still runs something here, so the change to Raka's apps waits.");
    assert_eq!(waits(CrewPlace::Teammates, true, false), "Raka still runs something, so the change to Raka's apps waits.");
    assert_eq!(waits(here(), true, true), "Waiting, Raka needs your answer here first.");
    // What a client that does not know the reason goes on to say.
    assert_eq!(waits(here(), false, false), "Waiting, Raka is still on something here.");
}

/// The line under a group's talk has room for a few words. What follows the name there.
#[test]
fn a_waiting_line_says_why_in_a_few_words() {
    let group = |id: &str| (id == "shop-team").then_some("Shop team");
    let place = |place| Some(WaitsFor::Place(place));
    let in_group = |id: &str| place(Some(CrewPlace::Group { id: id.into() }));
    let said = |waiting, waits_for, member| {
        let turn = Turn { state: TurnState::Queued, waiting, waits_for, group_id: Some("launch".into()), ..turn() };
        waiting_short(&turn, group, member)
    };
    let member = |needs_you| Waiter { paused: false, needs_you };
    for (waits_for, works, needs) in [
        (in_group("shop-team"), "busy in Shop team", "needs your answer in Shop team first"),
        (in_group("launch"), "still on something here", "needs your answer here first"),
        (in_group("gone"), "busy in another chat", "needs your answer in another chat first"),
        (place(None), "busy in another chat", "needs your answer in another chat first"),
        (place(Some(CrewPlace::Personal)), "busy in the chat with you", "needs your answer in the chat with you first"),
        (place(Some(CrewPlace::Teammates)), "busy for a teammate", "needs your answer in another chat first"),
        (place(Some(CrewPlace::Initiative)), "busy with an idea", "needs your answer in another chat first"),
        (Some(WaitsFor::Host), "waits for another job to end", "waits for another job to end"),
        (None, "on another job", "on another job"),
    ] {
        assert_eq!(said(Some(Waiting::Busy), waits_for.clone(), member(false)), works);
        assert_eq!(said(Some(Waiting::Busy), waits_for, member(true)), needs);
    }
    assert_eq!(said(None, None, member(false)), "next");
    assert_eq!(said(Some(Waiting::Paused), None, member(false)), "waits, the crew is paused");
    assert_eq!(said(Some(Waiting::Paused), None, Waiter { paused: true, needs_you: false }), "paused");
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
    // The host goes on with a job by itself, so there are no replies.
    let round = Turn { cause: Cause::Replies, work_id: Some("beans".into()), ..turn() };
    assert_eq!(cause_words(&round, false, true), None);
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
    assert_eq!(read, ["1 s", "41 s", "2 min", "2 min", "1 h", "1 h 5 min", "1 s"]);
    let so_far: Vec<Option<String>> = [-5, 19_999, 20_000, 47_000, 65_000, 90_000_000].into_iter().map(so_far).collect();
    let said: Vec<Option<&str>> = so_far.iter().map(Option::as_deref).collect();
    assert_eq!(said, [None, None, Some("20 s"), Some("40 s"), Some("1 min"), None]);
    assert_eq!((limit_words(1), limit_words(3)), ("They asked each other once and stopped.".to_owned(), "They asked each other 3 times and stopped.".to_owned()));
    assert_eq!((more_words(1), more_words(3)), ("Let them try 1 more time".to_owned(), "Let them try 3 more times".to_owned()));
}

#[test]
fn an_empty_conversation_says_who_answers() {
    assert_eq!(empty(Hears::Lead("Nina")), "Say what you need. Nina picks who does it.");
    assert_eq!(empty(Hears::Everyone), "Say what you need. Whoever it fits answers.");
}

#[test]
fn a_finished_hand_off_names_who_still_works_below_it() {
    let asked = Turn { member_id: "bima".into(), member_name: "Bima".into(), state: TurnState::Done, ..turn() };
    let raka = |state| Turn { member_id: "raka".into(), member_name: "Raka".into(), state, ..turn() };
    assert_eq!(below_words(&asked, &raka(TurnState::Running), false), "Raka is working");
    assert_eq!(below_words(&asked, &raka(TurnState::Queued), false), "Waiting for Raka");
    assert_eq!(below_words(&asked, &raka(TurnState::Running), true), "Raka needs you");
    let own = Turn { state: TurnState::Running, ..asked.clone() };
    assert_eq!(below_words(&asked, &own, false), "Working");
}
