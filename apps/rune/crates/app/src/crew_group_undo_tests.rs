//! What a wrong press costs in a group: a filled form asks before it closes, Remove and Archive
//! can be taken back, Delete says what stops, and a lost link loses no words.

use model::crew_groups::Change;
use rune::{Key, KeyEvent, Mods, Runtime, TextEdit};
use serde_json::{Value, json};

use crate::crew_groups_tests::{about, disabled, filled, frame, live, says, shop, tells, update, view};
use crate::crew_routines_tests::{answer, calls};
use crate::sync::CLOSED;
use crate::tests::{present, runtime_with, tap, tap_settled};
use crate::{State, crew};

const DESKTOP: (f32, f32) = (1440.0, 900.0);
const PHONE: (f32, f32) = (390.0, 844.0);
const UPSERT: &str = "crew_group_upsert";
const QUESTION: &str = "crew-group-throw-away-dialog";
const NOTE: &str = "For this group only. A teammate set to Ask me first still asks.";
const AT_ONCE: &str = "Teammates set to Without asking start at once, also on things that can't be undone.";

fn escape(rt: &mut Runtime<State>) {
    rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
}

fn press_beside(rt: &mut Runtime<State>) {
    rt.pointer_down(6.0, 6.0);
    rt.pointer_up(6.0, 6.0);
}

fn back(rt: &mut Runtime<State>) {
    update(rt, |s| assert!(s.close_crew_sheet()));
}

fn settle(rt: &mut Runtime<State>) {
    rt.frame(0.1);
    rt.settle_all();
    rt.frame(0.2);
}

/// The newest notice: its title, what it adds and its button.
fn notice(s: &State) -> (String, Option<String>, Option<String>) {
    let shown = s.toasts.visible();
    let last = shown.last().expect("a notice");
    (last.title.clone(), last.description.clone(), last.action.clone())
}

fn undo_offered(s: &State) -> bool {
    s.toasts.visible().iter().any(|toast| toast.action.as_deref() == Some("Undo"))
}

fn sent(s: &State, n: usize) -> Value {
    calls(s, UPSERT)[n].1["group"].clone()
}

#[test]
fn a_filled_form_asks_before_it_closes() {
    let ways: [(&str, fn(&mut Runtime<State>)); 3] = [("Escape", escape), ("a press beside it", press_beside), ("Back", back)];
    for (way, leave) in ways {
        for size in [DESKTOP, PHONE] {
            let mut rt = runtime_with(filled(), size);
            settle(&mut rt);
            leave(&mut rt);
            settle(&mut rt);
            assert!(present(&rt, QUESTION) && says(&rt, "Throw this away?"), "{way}");
            tap(&mut rt, "cancel");
            settle(&mut rt);
            assert!(!present(&rt, QUESTION), "{way}");
            let draft = rt.state.crew_ui.groups.draft.as_ref().expect("the form stays");
            assert_eq!((draft.name.text.as_str(), draft.picked.len()), ("  Shop team ", 2), "{way}");
            leave(&mut rt);
            settle(&mut rt);
            tap(&mut rt, "confirm");
            assert!(rt.state.crew_ui.groups.draft.is_none() && rt.state.crew_ui.throw_away.is_none(), "{way}");
        }
    }
}

#[test]
fn back_over_the_question_goes_on_writing() {
    let mut rt = runtime_with(filled(), PHONE);
    back(&mut rt);
    assert!(rt.state.crew_ui.throw_away.is_some());
    back(&mut rt);
    assert!(rt.state.crew_ui.throw_away.is_none() && rt.state.crew_ui.groups.draft.is_some());
}

#[test]
fn an_empty_form_closes_at_once() {
    let mut s = live(crew::group_empty_rail_scene);
    s.new_group();
    let mut rt = runtime_with(s, DESKTOP);
    settle(&mut rt);
    escape(&mut rt);
    settle(&mut rt);
    assert!(rt.state.crew_ui.groups.draft.is_none() && !present(&rt, QUESTION));
}

#[test]
fn a_group_that_landed_after_all_takes_the_question_with_it() {
    let mut s = filled();
    s.crew_create_group();
    answer(&mut s, UPSERT, Err((CLOSED, "")));
    assert!(s.close_crew_sheet() && s.crew_ui.throw_away.is_some());
    frame(&mut s, &json!([shop(json!({"members": ["raka", "mia"], "lead": "raka"}))]));
    assert!(s.crew_ui.groups.draft.is_none() && s.crew_ui.throw_away.is_none());
}

#[test]
fn delete_says_what_stops_and_who_works_now() {
    let rest = "Work under way here stops. The conversation and what each teammate did for it are deleted. Their own chats stay.";
    let mut s = live(crew::group_chat_scene);
    s.open_group_about("shop-team");
    s.crew_ui.groups.delete = Some("shop-team".into());
    let rt = runtime_with(s, DESKTOP);
    assert!(says(&rt, &format!("Mia is working in it now. {rest}")));
    // The rail knows that somebody works before the conversation is read.
    let mut s = about();
    s.crew_rooms_activity(&json!({"groups": [{"groupId": "shop-team", "running": 1, "lastAt": 1}], "handoffsRev": 1}));
    s.crew_ui.groups.delete = Some("shop-team".into());
    let rt = runtime_with(s, PHONE);
    assert!(says(&rt, &format!("Somebody is working in it now. {rest}")));
}

#[test]
fn removing_the_lead_says_so_and_undo_brings_the_lead_back() {
    let mut rt = runtime_with(about(), DESKTOP);
    tap_settled(&mut rt, "crew-group-more-nina");
    tap_settled(&mut rt, "crew-group-member-menu-item3");
    let words = ("Nina left Shop team".to_owned(), Some("Nobody leads it now.".to_owned()), Some("Undo".to_owned()));
    assert_eq!(notice(&rt.state), words);
    let left = json!([shop(json!({"members": ["raka", "mia", "bima"], "lead": null}))]);
    let saved = view(&rt.state, &left);
    update(&mut rt, |s| answer(s, UPSERT, Ok(saved)));
    assert!(undo_offered(&rt.state), "her leaving is saved now, and can still be taken back");
    settle(&mut rt);
    tap(&mut rt, "action");
    let group = sent(&rt.state, 1);
    assert_eq!((&group["members"], &group["lead"]), (&json!(["nina", "raka", "mia", "bima"]), &json!("nina")));
    assert!(!undo_offered(&rt.state));
}

#[test]
fn undo_waits_for_the_change_it_takes_back() {
    let mut s = about();
    s.remove_from_group("shop-team", "mia");
    assert_eq!(notice(&s).1, None, "Nina still leads");
    let toast = s.toasts.visible().last().expect("the notice").id;
    s.run_group_undo(toast);
    assert_eq!(calls(&s, UPSERT).len(), 1, "one save at a time");
    assert_eq!(s.open_group().expect("the group").members, ["nina", "raka", "mia", "bima"], "it shows at once");
    let saved = view(&s, &json!([shop(json!({"members": ["nina", "raka", "bima"]}))]));
    answer(&mut s, UPSERT, Ok(saved));
    assert_eq!(sent(&s, 1)["members"], json!(["nina", "raka", "mia", "bima"]));
}

#[test]
fn undo_comes_back_when_the_link_dropped_with_it() {
    let without = |s: &State| view(s, &json!([shop(json!({"members": ["nina", "raka", "bima"]}))]));
    let press = |s: &mut State| {
        let toast = s.toasts.visible().iter().find(|t| t.action.is_some()).expect("the notice").id;
        s.run_group_undo(toast);
        assert!(!undo_offered(s));
    };
    let offered: (String, Option<String>, _) = ("Mia left Shop team".to_owned(), None, Some("Undo".to_owned()));
    // The removal is saved, and the link is gone when Undo is pressed.
    let removed = || {
        let mut s = about();
        s.remove_from_group("shop-team", "mia");
        let saved = without(&s);
        answer(&mut s, UPSERT, Ok(saved));
        press(&mut s);
        answer(&mut s, UPSERT, Err((CLOSED, "")));
        assert_eq!(notice(&s), offered);
        s
    };
    let mut s = removed();
    press(&mut s);
    assert_eq!(sent(&s, 2)["members"], json!(["nina", "raka", "mia", "bima"]), "it can be pressed again");

    let mut s = removed();
    frame(&mut s, &json!([shop(json!({}))]));
    assert!(!undo_offered(&s), "it had come through");

    // Both presses went with the link: the next list says that she left after all.
    let mut s = about();
    s.remove_from_group("shop-team", "mia");
    press(&mut s);
    answer(&mut s, UPSERT, Err((CLOSED, "")));
    assert!(!undo_offered(&s), "she is still in the group as far as anybody knows");
    frame(&mut s, &json!([shop(json!({"members": ["nina", "raka", "bima"]}))]));
    assert_eq!(notice(&s), offered);

    // A refusal is an answer: what it says stands.
    let mut s = removed();
    press(&mut s);
    answer(&mut s, UPSERT, Err(("STORE_FAILED", "Disk full")));
    frame(&mut s, &json!([shop(json!({"members": ["nina", "raka", "bima"]}))]));
    assert!(!undo_offered(&s));
}

#[test]
fn undo_goes_when_there_is_nothing_to_take_back() {
    let mut s = about();
    s.remove_from_group("shop-team", "mia");
    answer(&mut s, UPSERT, Err(("STORE_FAILED", "Disk full")));
    assert!(!undo_offered(&s), "the host refused it, so Mia is still in the group");
    assert_eq!(notice(&s).0, "Could not change the group");

    let mut s = about();
    s.remove_from_group("shop-team", "mia");
    let saved = view(&s, &json!([shop(json!({"members": ["nina", "raka", "bima"]}))]));
    answer(&mut s, UPSERT, Ok(saved));
    assert!(undo_offered(&s));
    frame(&mut s, &json!([shop(json!({}))]));
    assert!(!undo_offered(&s), "another device brought her back");

    let mut s = about();
    s.remove_from_group("shop-team", "mia");
    s.leave_crew();
    assert!(!undo_offered(&s), "another computer has another crew");
}

#[test]
fn the_last_teammate_stays_and_nothing_is_said() {
    let mut s = about();
    frame(&mut s, &json!([shop(json!({"members": ["nina"]}))]));
    s.remove_from_group("shop-team", "nina");
    assert!(s.toasts.visible().is_empty());
}

#[test]
fn archiving_says_what_goes_on_and_undo_brings_the_group_back() {
    let mut rt = runtime_with(about(), DESKTOP);
    tap(&mut rt, "crew-group-archive");
    let more = Some("Work under way still finishes, but nobody can pass it on.".to_owned());
    assert_eq!(notice(&rt.state), ("Shop team is archived".to_owned(), more, Some("Undo".to_owned())));
    let archived = view(&rt.state, &json!([shop(json!({"archived": true}))]));
    update(&mut rt, |s| answer(s, UPSERT, Ok(archived)));
    settle(&mut rt);
    tap(&mut rt, "action");
    assert_eq!(sent(&rt.state, 1)["archived"], false);
    assert!(present(&rt, "crew-rail-group-shop-team") && !undo_offered(&rt.state));
}

#[test]
fn without_asking_says_what_it_does_in_the_form_and_on_the_page() {
    let mut rt = runtime_with(filled(), DESKTOP);
    settle(&mut rt);
    assert!(says(&rt, NOTE) && !tells(&rt, AT_ONCE));
    tap(&mut rt, "crew-group-new-acts-allow");
    assert!(says(&rt, NOTE) && tells(&rt, AT_ONCE));

    let mut rt = runtime_with(about(), PHONE);
    assert!(says(&rt, NOTE) && !tells(&rt, AT_ONCE));
    update(&mut rt, |s| s.change_group("shop-team", Change::JustDoIt(true)));
    assert!(says(&rt, NOTE) && tells(&rt, AT_ONCE));
}

#[test]
fn a_new_name_outlives_a_lost_link() {
    let mut s = about();
    s.rename_group("shop-team");
    s.crew_ui.groups.name.as_mut().expect("the field").edit = TextEdit::new("Front shop");
    let words = |s: &State| s.crew_ui.groups.name.as_ref().map(|name| name.edit.text.clone());
    let mut rt = runtime_with(s, DESKTOP);
    tap(&mut rt, "crew-group-rename-save");
    assert!(disabled(&rt, "crew-group-rename-save") && says(&rt, "Saving…"));
    update(&mut rt, |s| answer(s, UPSERT, Err((CLOSED, ""))));
    assert_eq!(words(&rt.state).as_deref(), Some("Front shop"));
    tap(&mut rt, "crew-group-rename-save");
    let sent = calls(&rt.state, UPSERT);
    assert_eq!((sent.len(), &sent[1].1), (2, &sent[0].1), "Save sends it again");
    update(&mut rt, |s| answer(s, UPSERT, Err((CLOSED, ""))));
    // It had landed after all.
    update(&mut rt, |s| frame(s, &json!([shop(json!({"name": "Front shop"}))])));
    assert!(words(&rt.state).is_none() && says(&rt, "About Front shop"));
}
