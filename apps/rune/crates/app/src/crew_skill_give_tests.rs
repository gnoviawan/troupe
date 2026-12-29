//! "Give to a teammate…": who is asked for, what the host is asked, and what the person hears of each.

use client::ws::Output;
use rune::Runtime;
use serde_json::{Value, json};
use troupe_protocol::ws::{DeviceAccess, WsError};

use crate::crew::skill_only_in_group;
use crate::crew_groups_tests::{disabled, live, says, tells};
use crate::crew_routines_tests::{answer, calls};
use crate::sync::CLOSED;
use crate::tests::{present, runtime_with, tap, tap_settled};
use crate::{State, crew};

const DESKTOP: (f32, f32) = (1440.0, 900.0);
const PHONE: (f32, f32) = (390.0, 844.0);
const GIVE: &str = "crew_skill_give";
const PAGE: &str = "crew-skill-give-who";
const GO: &str = "crew-skill-give-go";
const ITEM: &str = "crew-skill-menu-item1";

fn drawn(scene: fn(&mut State), size: (f32, f32)) -> Runtime<State> {
    runtime_with(live(scene), size)
}

fn update(rt: &mut Runtime<State>, change: impl FnOnce(&mut State)) {
    rt.update_if(|s, _| {
        change(s);
        true
    });
    rt.frame(1.0);
    rt.frame(1.016);
}

fn reply(rt: &mut Runtime<State>, result: Result<Value, (&str, &str)>) {
    update(rt, |s| answer(s, GIVE, result));
}

fn gifts(gifts: &[(&str, &str)]) -> Value {
    let gifts = gifts.iter().map(|(id, state)| json!({"memberId": id, "state": state, "skillId": "skill-9"}));
    json!({"gifts": gifts.collect::<Vec<_>>()})
}

fn sent(rt: &Runtime<State>) -> Value {
    calls(&rt.state, GIVE).last().expect("a request on the wire").1.clone()
}

#[test]
fn the_menu_of_a_skill_gives_it_to_those_with_a_tick() {
    for size in [DESKTOP, PHONE] {
        let mut rt = drawn(crew::skill_sheet_scene, size);
        tap_settled(&mut rt, "crew-skill-more");
        assert!(says(&rt, "Give to a teammate…"));
        tap_settled(&mut rt, ITEM);
        assert!(present(&rt, PAGE) && says(&rt, "Monthly invoices"));
        assert!(!present(&rt, "crew-skill-give-to-bima"), "nobody gives to themselves");
        assert!(disabled(&rt, GO), "nobody is picked yet");
        for id in ["mia", "raka", "leo", "mia"] {
            tap(&mut rt, &format!("crew-skill-give-to-{id}"));
        }
        tap(&mut rt, GO);
        assert_eq!(sent(&rt), json!({"memberId": "bima", "skillId": "invoices", "to": ["leo", "raka"]}));
        assert!(says(&rt, "Giving…") && disabled(&rt, GO));
        assert!(!says(&rt, "Has it too"), "the host has not said so");
        reply(&mut rt, Ok(gifts(&[("leo", "given"), ("raka", "given")])));
        assert!(says(&rt, "Leo and Raka have it too."));
        assert!(!present(&rt, PAGE) && says(&rt, "Bima's skill"), "back at the skill");
    }
}

#[test]
fn a_skill_with_that_name_is_a_question_and_the_person_picks() {
    for (press, on_same) in [("replace", "replace"), ("both", "both")] {
        let mut rt = drawn(crew::skill_give_scene, DESKTOP);
        tap(&mut rt, GO);
        assert_eq!(sent(&rt).get("onSame"), None);
        reply(&mut rt, Ok(gifts(&[("mia", "given"), ("raka", "sameName")])));
        assert!(says(&rt, "Raka already has Monthly invoices. Replace it?"));
        assert!(says(&rt, "Has it too") && disabled(&rt, GO), "Mia is done, and Raka has a question");
        tap(&mut rt, &format!("crew-skill-give-{press}-raka"));
        assert_eq!(sent(&rt), json!({"memberId": "bima", "skillId": "invoices", "to": ["raka"], "onSame": on_same}));
        reply(&mut rt, Ok(gifts(&[("raka", "given")])));
        assert!(says(&rt, "Mia and Raka have it too.") && !present(&rt, PAGE));
    }
}

#[test]
fn what_gave_way_to_a_gift_comes_back_with_undo() {
    const UNDO: &str = "crew_skill_undo";
    let mut rt = drawn(crew::skill_give_scene, DESKTOP);
    tap(&mut rt, GO);
    reply(&mut rt, Ok(gifts(&[("mia", "given"), ("raka", "sameName")])));
    tap(&mut rt, "crew-skill-give-replace-raka");
    let gift = json!({"memberId": "raka", "state": "given", "skillId": "skill-8", "on": false, "changeId": "change-8"});
    reply(&mut rt, Ok(json!({"gifts": [gift]})));
    let title = "Raka has “Monthly invoices” too, in place of the old one.";
    let titles: Vec<String> = rt.state.toasts.visible().iter().map(|t| t.title.clone()).collect();
    assert_eq!(titles, ["Mia has it too.", title], "each is named once");
    assert!(says(&rt, title) && says(&rt, "It is switched off."), "the one with Undo is not under the other");
    let notice = |rt: &Runtime<State>, title: &str| rt.state.toasts.visible().iter().find(|t| t.title == title).map(|t| (t.id, t.action.clone()));
    let (toast, action) = notice(&rt, title).expect("the notice");
    assert_eq!(action.as_deref(), Some("Undo"));

    update(&mut rt, |s| s.run_replaced_undo(toast));
    assert_eq!(calls(&rt.state, UNDO)[0].1, json!({"changeId": "change-8", "undone": true}));
    update(&mut rt, |s| answer(s, UNDO, Err((CLOSED, ""))));
    let failed = "Could not bring Raka's old “Monthly invoices” back";
    assert!(says(&rt, failed) && says(&rt, "Your computer did not answer."));
    let (toast, action) = notice(&rt, failed).expect("the notice");
    assert_eq!(action.as_deref(), Some("Try again"), "the way back is still there");
    assert!(notice(&rt, title).is_none(), "one notice says both");
    update(&mut rt, |s| s.run_replaced_undo(toast));
    let sent = calls(&rt.state, UNDO);
    assert_eq!(sent[0].2, sent[1].2, "the host does it once");
    let from = json!({"by": "user", "at": 1});
    let change = json!({"id": "change-8", "rev": 2, "memberId": "raka", "skillId": "skill-8", "name": "Monthly invoices", "kind": "changed",
                        "added": [], "removed": [], "from": from, "undone": true, "canUndo": true});
    update(&mut rt, |s| answer(s, UNDO, Ok(change)));
    assert!(says(&rt, "Raka has the old “Monthly invoices” again."));
    assert!(notice(&rt, title).is_none() && notice(&rt, failed).is_none());
}

#[test]
fn one_who_cannot_have_it_says_why_and_can_be_asked_again() {
    let mut rt = drawn(crew::skill_give_scene, PHONE);
    tap(&mut rt, GO);
    let full = json!({"memberId": "raka", "state": "refused", "reason": "full"});
    let mut came = gifts(&[("mia", "given")]);
    came["gifts"].as_array_mut().expect("a list").push(full);
    reply(&mut rt, Ok(came));
    assert!(says(&rt, "Raka has no room for another skill. Delete one first.") && says(&rt, "Has it too"));
    tap(&mut rt, GO);
    assert_eq!(sent(&rt)["to"], json!(["raka"]), "Mia is not asked twice");
}

#[test]
fn who_has_one_with_this_name_is_said_before_the_press() {
    const HAS_ONE: &str = "Has one with this name";
    for size in [DESKTOP, PHONE] {
        let mut rt = drawn(crew::skill_give_has_one_scene, size);
        let said = |rt: &Runtime<State>| rt.elements().iter().filter(|e| e.text.as_deref() == Some(HAS_ONE)).count();
        assert_eq!(said(&rt), 1, "Raka, and nobody else");
        let raka = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("crew-skill-give-to-raka")).and_then(|e| e.label);
        assert!(raka.is_some_and(|label| label.ends_with(HAS_ONE)), "a screen reader hears it too");
        tap(&mut rt, GO);
        reply(&mut rt, Ok(gifts(&[("mia", "given"), ("raka", "sameName")])));
        assert_eq!(said(&rt), 0, "the question stands there now");
    }
}

#[test]
fn a_tick_outlives_the_answer_to_a_question() {
    let mut rt = drawn(crew::skill_give_scene, DESKTOP);
    tap(&mut rt, GO);
    reply(&mut rt, Ok(gifts(&[("mia", "given"), ("raka", "sameName")])));
    tap(&mut rt, "crew-skill-give-to-leo");
    tap(&mut rt, "crew-skill-give-both-raka");
    reply(&mut rt, Ok(gifts(&[("raka", "given")])));
    assert!(present(&rt, PAGE) && !disabled(&rt, GO), "Leo has a tick and nothing yet");
    tap(&mut rt, GO);
    assert_eq!(sent(&rt)["to"], json!(["leo"]));
    reply(&mut rt, Ok(gifts(&[("leo", "given")])));
    assert!(!present(&rt, PAGE) && says(&rt, "Leo, Mia and Raka have it too."));
}

#[test]
fn who_has_it_switched_off_is_told_as_such() {
    let off = || json!({"gifts": [
        {"memberId": "mia", "state": "given", "skillId": "skill-9", "on": true},
        {"memberId": "raka", "state": "given", "skillId": "skill-8", "on": false},
    ]});
    let mut rt = drawn(crew::skill_give_scene, DESKTOP);
    tap(&mut rt, GO);
    reply(&mut rt, Ok(off()));
    assert!(says(&rt, "Mia and Raka have it too.") && says(&rt, "Raka has it switched off."));

    // Somebody else has no room, so the page stays.
    let mut rt = drawn(crew::skill_give_scene, DESKTOP);
    tap(&mut rt, "crew-skill-give-to-leo");
    tap(&mut rt, GO);
    let mut came = off();
    came["gifts"].as_array_mut().expect("a list").push(json!({"memberId": "leo", "state": "refused", "reason": "full"}));
    reply(&mut rt, Ok(came));
    assert!(says(&rt, "Has it too") && says(&rt, "Has it, switched off"));
}

/// Leo is let go: the host says so in the answer, or the crew does before it.
#[test]
fn one_who_was_let_go_has_no_tick_and_the_page_says_so() {
    let let_go = |s: &mut State| {
        s.crew.members.retain(|m| m.id != "leo");
        s.skill_giving_tick();
    };
    for is_known in [false, true] {
        let mut rt = drawn(crew::skill_give_scene, DESKTOP);
        update(&mut rt, |s| s.crew.loaded = true);
        tap(&mut rt, "crew-skill-give-to-leo");
        tap(&mut rt, GO);
        if is_known {
            update(&mut rt, let_go);
        }
        let mut came = gifts(&[("mia", "given"), ("raka", "given")]);
        came["gifts"].as_array_mut().expect("a list").push(json!({"memberId": "leo", "state": "refused", "reason": "memberIsGone"}));
        reply(&mut rt, Ok(came));
        update(&mut rt, let_go);
        assert!(present(&rt, PAGE) && says(&rt, "One of them isn't in your crew any more."), "known first: {is_known}");
        assert!(!present(&rt, "crew-skill-give-to-leo") && disabled(&rt, GO), "nobody has a tick that nobody sees");
    }

    let mut rt = drawn(crew::skill_give_scene, DESKTOP);
    update(&mut rt, |s| {
        s.crew.loaded = true;
        s.crew.members.retain(|m| m.id != "mia" && m.id != "raka");
        s.skill_giving_tick();
    });
    assert!(disabled(&rt, GO), "both that had a tick are gone before the press");
}

#[test]
fn a_skill_for_one_group_is_not_given_and_the_sheet_says_why() {
    let mut rt = drawn(crew::skill_give_only_in_group_scene, DESKTOP);
    assert!(says(&rt, "Bima uses this only for Board team.") && says(&rt, "Press “Use everywhere” first"));
    assert!(disabled(&rt, ITEM));

    // The group came to keep to itself while the page was open.
    let mut rt = drawn(crew::skill_give_scene, DESKTOP);
    assert!(present(&rt, GO));
    update(&mut rt, skill_only_in_group);
    assert!(tells(&rt, "Bima uses this only for Board team, which keeps to itself"));
    assert!(!present(&rt, GO) && !present(&rt, "crew-skill-give-to-raka"));
}

#[test]
fn a_lost_answer_keeps_the_ticks_and_the_same_request_goes_again() {
    let mut rt = drawn(crew::skill_give_scene, DESKTOP);
    tap(&mut rt, GO);
    reply(&mut rt, Err((CLOSED, "")));
    assert!(says(&rt, "Could not give it. Your computer did not answer."));
    tap(&mut rt, GO);
    let all = calls(&rt.state, GIVE);
    assert_eq!((all.len(), &all[0]), (2, &(all[0].0, all[1].1.clone(), all[1].2.clone())), "the host does it once");
}

#[test]
fn an_older_computer_says_what_to_do() {
    let mut rt = drawn(crew::skill_give_scene, DESKTOP);
    tap(&mut rt, GO);
    reply(&mut rt, Err(("not_implemented", "`crew_skill_give` is not implemented by this server")));
    assert!(says(&rt, "Your computer has an older Troupe. Update it to give skills."));
}

#[test]
fn an_answer_after_the_page_was_left_is_still_told() {
    let mut rt = drawn(crew::skill_give_scene, PHONE);
    tap(&mut rt, GO);
    update(&mut rt, |s| assert!(s.close_crew_sheet()));
    assert!(!present(&rt, PAGE) && says(&rt, "Bima's skill"), "back is the skill first");
    assert!(rt.state.crew_ui.skill_work.waits());
    reply(&mut rt, Ok(gifts(&[("mia", "given"), ("raka", "sameName")])));
    assert!(says(&rt, "Mia has “Monthly invoices” too."));
    assert!(says(&rt, "Not everyone got “Monthly invoices”") && says(&rt, "Raka already has a skill with this name."));
    assert!(!rt.state.crew_ui.skill_work.waits());
}

#[test]
fn nobody_gives_what_is_not_saved_or_from_a_device_that_only_looks() {
    let mut rt = drawn(crew::skill_sheet_scene, DESKTOP);
    update(&mut rt, |s| s.crew_ui.skill_work.sheets[0].name = rune::TextEdit::new("Invoices"));
    tap_settled(&mut rt, "crew-skill-more");
    assert!(disabled(&rt, ITEM));

    let mut rt = drawn(crew::skill_give_scene, DESKTOP);
    update(&mut rt, |s| s.device_trust.list.current_device_access = Some(DeviceAccess::ViewOnly));
    assert!(!present(&rt, PAGE) && !present(&rt, "crew-skill-more"));
}

/// A refusal of the whole request has the giver's reason.
#[test]
fn a_skill_that_became_private_first_says_so() {
    let mut rt = drawn(crew::skill_give_scene, DESKTOP);
    tap(&mut rt, GO);
    let call = calls(&rt.state, GIVE)[0].0;
    let error = WsError { code: "VALIDATION_ERROR".into(), message: String::new(), details: Some(json!({"reason": "onlyInGroup"})) };
    update(&mut rt, |s| s.apply(Output::Reply { call, result: Err(error) }));
    assert!(says(&rt, "Bima uses this one only for one group. Press “Use everywhere” in it first."));
}
