//! Making and changing a routine of a group: who it is for and who answers it in the form, its panel,
//! the question before a delete, and the sentence for one on Schedule.

use model::crew::CrewPage;
use model::crew_routines::Whose;
use rune::{Runtime, TextEdit};
use serde_json::{Value, json};

use crate::crew::routine_draft::{Field, Start};
use crate::crew::routines::group_scenes as scenes;
use crate::crew::routines::Then;
use crate::crew_rooms_tests::{rect, says, scene, update};
use crate::crew_routines_tests::{answer, calls, dialog, routine};
use crate::tests::{present, runtime_with, tap_settled};
use crate::{State, crew};

const DESKTOP: (f32, f32) = (1440.0, 900.0);
const PHONE: (f32, f32) = (390.0, 844.0);
const SIZES: [(f32, f32); 2] = [DESKTOP, PHONE];
/// High enough that no list has a row under the fold.
const TALL: [(f32, f32); 2] = [(1440.0, 1600.0), (390.0, 1600.0)];
/// Leo, Raka and Bima come first, then a line, then the groups.
const SHOP: &str = "crew-routine-who-item4";
const MONTH_END: &str = "crew-routine-who-item5";

fn live(draw: fn(&mut State)) -> State {
    let mut s = scene(draw);
    s.session.status = client::link::Status::Live;
    s
}

/// Schedule with the routines of two groups, and a new one for Leo with its words typed.
fn new_for_leo() -> State {
    let mut s = live(crew::schedule_group_scene);
    s.new_routine("leo");
    let form = s.crew_ui.routines.dialog.as_mut().expect("the form");
    form.message = TextEdit::new("Plan the posts for this week.");
    form.message_changed();
    s
}

fn give_to(rt: &mut Runtime<State>, item: &str) {
    tap_settled(rt, "crew-routine-who-pick");
    tap_settled(rt, item);
}

fn text(rt: &Runtime<State>, key: &str) -> String {
    let found = rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key));
    found.and_then(|e| e.text).unwrap_or_else(|| panic!("no words {key}")).to_string()
}

/// What the picker of who answers is called: "Who answers: Raka, as the lead".
fn answers(rt: &Runtime<State>) -> String {
    let found = rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some("crew-routine-answers-pick"));
    found.and_then(|e| e.label).expect("the row of who answers").to_string()
}

/// A routine of Shop team, as the host lists it.
fn shops(id: &str, fields: &Value) -> Value {
    let mut out = routine(id);
    out.as_object_mut().expect("a routine").remove("memberId");
    out["groupId"] = json!("shop-team");
    for (key, field) in fields.as_object().expect("fields") {
        out[key] = field.clone();
    }
    out
}

fn list(s: &mut State, of_groups: &[Value]) {
    s.crew_routines_watched(&json!({"routines": [], "groupRoutines": of_groups}));
}

#[test]
fn a_new_routine_goes_to_a_group_and_nothing_moves() {
    for size in SIZES {
        let mut rt = runtime_with(new_for_leo(), size);
        tap_settled(&mut rt, "crew-routine-who-pick");
        assert!(present(&rt, SHOP) && present(&rt, MONTH_END) && says(&rt, "Month-end"));
        tap_settled(&mut rt, "crew-routine-who-item0");
        assert!(present(&rt, "crew-routine-start/0"));
        let [head, what] = ["crew-routine-head", "crew-routine-what-row"].map(|key| rect(&rt, key));
        give_to(&mut rt, SHOP);
        for (key, before) in [("crew-routine-head", head), ("crew-routine-what-row", what)] {
            let now = rect(&rt, key);
            assert!(before.iter().zip(now).all(|(was, now)| (was - now).abs() < 1.0), "{size:?} {key}: {before:?} {now:?}");
        }
        assert!(!present(&rt, "crew-routine-start/0"), "a group has no apps to start it");
        assert_eq!(answers(&rt), "Who answers: Raka, as the lead");
        tap_settled(&mut rt, "crew-routine-save");
        let sent = &calls(&rt.state, "crew_routine_save")[0].1;
        assert_eq!(sent["groupId"], "shop-team");
        assert!(sent.get("memberId").is_none() && sent.get("answers").is_none(), "{sent}");
    }
}

#[test]
fn one_teammate_of_the_group_can_be_picked_to_answer() {
    for size in SIZES {
        let mut rt = runtime_with(new_for_leo(), size);
        give_to(&mut rt, SHOP);
        tap_settled(&mut rt, "crew-routine-answers-pick");
        // "Raka, as the lead", then the others of the group: Leo and Bima.
        assert!(!present(&rt, "crew-routine-answers-item3"), "Raka is in it once");
        tap_settled(&mut rt, "crew-routine-answers-item2");
        assert_eq!(answers(&rt), "Who answers: Bima");
        give_to(&mut rt, MONTH_END);
        assert_eq!(answers(&rt), "Who answers: Pick someone", "who answers in one group is not picked for another");
        give_to(&mut rt, SHOP);
        tap_settled(&mut rt, "crew-routine-answers-pick");
        tap_settled(&mut rt, "crew-routine-answers-item1");
        tap_settled(&mut rt, "crew-routine-save");
        assert_eq!(calls(&rt.state, "crew_routine_save")[0].1["answers"], "leo");
    }
}

#[test]
fn a_group_without_a_leader_asks_who_answers() {
    for size in SIZES {
        let mut rt = runtime_with(new_for_leo(), size);
        give_to(&mut rt, MONTH_END);
        for button in ["crew-routine-save", "crew-routine-try"] {
            tap_settled(&mut rt, button);
            assert!(calls(&rt.state, "crew_routine_save").is_empty(), "it would stop at every run");
            assert_eq!(text(&rt, "crew-routine-answers-error"), "Pick who answers.");
        }
        tap_settled(&mut rt, "crew-routine-answers-pick");
        tap_settled(&mut rt, "crew-routine-answers-item0");
        assert!(!present(&rt, "crew-routine-answers-error"));
        tap_settled(&mut rt, "crew-routine-save");
        let sent = &calls(&rt.state, "crew_routine_save")[0].1;
        assert_eq!((&sent["groupId"], &sent["answers"]), (&json!("month-end"), &json!("bima")));
    }
}

/// An older host has no routines for groups, and an archived group takes no message.
#[test]
fn only_a_group_that_can_have_one_is_offered() {
    let mut old = live(crew::schedule_all_scene);
    old.crew.groups = scene(crew::schedule_group_scene).crew.groups;
    let mut archived = new_for_leo();
    archived.crew_ui.routines.dialog = None;
    archived.crew.groups.iter_mut().for_each(|group| group.archived = true);
    for s in [old, archived] {
        let mut rt = runtime_with(s, DESKTOP);
        tap_settled(&mut rt, "crew-schedule-ask-member");
        assert!(present(&rt, "crew-schedule-whom-item0") && !present(&rt, "crew-schedule-whom-item4"));
        tap_settled(&mut rt, "crew-schedule-whom-item0");
        tap_settled(&mut rt, "crew-routine-new");
        tap_settled(&mut rt, "crew-routine-who-pick");
        assert!(present(&rt, "crew-routine-who-item0") && !present(&rt, SHOP));
    }
}

#[test]
fn an_app_and_a_page_wait_while_a_group_is_picked() {
    for start in [Start::App, Start::Page] {
        let mut s = new_for_leo();
        let form = s.crew_ui.routines.dialog.as_mut().expect("the form");
        form.set_start(start);
        form.set_whose(Whose::Group("shop-team".into()));
        assert!(form.start == Start::Clock && form.when_open, "it starts at a time, which is asked for");
        form.set_whose(Whose::Member("raka".into()));
        assert_eq!(form.start, start);
    }
}

#[test]
fn a_suggestion_for_a_group_says_whose_idea_it_is() {
    for size in SIZES {
        let mut rt = runtime_with(live(scenes::suggested_scene), size);
        assert!(says(&rt, "Raka suggests this routine, for"));
        tap_settled(&mut rt, "crew-routine-save");
        assert_eq!(calls(&rt.state, "crew_routine_approve")[0].1["routineId"], "plan");
    }
    // Who suggests it answers, unless that one leads the group.
    let mut s = live(scenes::suggested_scene);
    let routine_of = |fields: Value| shops("bimas", &fields);
    list(&mut s, &[routine_of(json!({"proposed": true, "proposedBy": "Bima", "answers": "bima"}))]);
    s.crew_ui.routines.dialog = None;
    s.open_routine("bimas");
    let rt = runtime_with(s, DESKTOP);
    assert!(says(&rt, "Bima suggests this routine, for"));
    assert_eq!(answers(&rt), "Who answers: Bima");
    // Given to a teammate it is a new routine of theirs, and the suggestion goes.
    let mut rt = runtime_with(live(scenes::suggested_scene), DESKTOP);
    give_to(&mut rt, "crew-routine-who-item0");
    let mut s = rt.state;
    s.submit_routine(Then::Close);
    let sent = &calls(&s, "crew_routine_save")[0].1;
    assert_eq!(sent["memberId"], "leo");
    assert!(sent.get("groupId").is_none() && sent.get("routineId").is_none(), "{sent}");
    let mut theirs = routine("new");
    theirs["memberId"] = json!("leo");
    answer(&mut s, "crew_routine_save", Ok(json!({ "routine": theirs })));
    assert_eq!(calls(&s, "crew_routine_delete")[0].1["routineId"], "plan");
}

#[test]
fn who_left_the_group_meanwhile_is_said_where_they_were_picked() {
    let mut s = new_for_leo();
    let form = s.crew_ui.routines.dialog.as_mut().expect("the form");
    form.set_whose(Whose::Group("shop-team".into()));
    form.set_answers(Some("bima".into()));
    s.submit_routine(Then::Close);
    answer(&mut s, "crew_routine_save", Err(("VALIDATION_ERROR", "who answers has to be in the group")));
    assert!(matches!(&dialog(&s).error, Some((Field::Who, why)) if why == "Pick who answers."));
}

#[test]
fn a_change_of_who_answers_from_another_device_is_taken_or_told() {
    let open = || {
        let mut s = live(crew::schedule_group_scene);
        list(&mut s, &[shops("a", &json!({}))]);
        s.edit_routine("a");
        s
    };
    let newer = [shops("a", &json!({"revision": 5, "answers": "bima"}))];
    let mut s = open();
    list(&mut s, &newer);
    assert_eq!(dialog(&s).answers.as_deref(), Some("bima"));
    let mut s = open();
    s.crew_ui.routines.dialog.as_mut().expect("the form").set_answers(Some("leo".into()));
    list(&mut s, &newer);
    assert_eq!(dialog(&s).answers.as_deref(), Some("leo"), "what a person picked here stays");
    assert!(matches!(&dialog(&s).error, Some((_, why)) if why.contains("under “Who answers”")));
}

#[test]
fn what_was_written_for_a_deleted_group_waits_for_the_next_one() {
    let mut s = new_for_leo();
    s.crew_ui.routines.dialog.as_mut().expect("the form").set_whose(Whose::Group("shop-team".into()));
    let (members, groups) = (s.crew.members.clone(), s.crew.groups.clone());
    s.crew.loaded = true;
    s.crew.groups.retain(|group| group.id != "shop-team");
    s.drop_gone_routines(&members, &groups);
    assert!(s.crew_ui.routines.dialog.is_none());
    assert_eq!(s.toasts.visible().last().map(|t| t.title.as_str()), Some("Shop team was deleted"));
    s.new_routine_for(Whose::Group("month-end".into()));
    assert_eq!(dialog(&s).message.text, "Plan the posts for this week.");
    assert_eq!(dialog(&s).whose.group(), Some("month-end"));
}

/// From each list to the panel, on to the form, and the change is saved.
#[test]
fn a_groups_routine_is_changed_from_schedule_today_and_code() {
    for (draw, row) in [
        (crew::schedule_group_scene as fn(&mut State), "crew-schedule-daily-beans"),
        (crew::today_group_routine_scene, "crew-today-slot-plan"),
        (crew::code_automations_groups_scene, "code-routine-plan"),
    ] {
        for size in TALL {
            let mut rt = runtime_with(live(draw), size);
            // A row that comes up has its time in its key.
            let found = rt.elements().into_iter().filter_map(|e| e.key).find(|key| key.starts_with(row));
            tap_settled(&mut rt, &found.unwrap_or_else(|| panic!("no row {row} at {size:?}")));
            assert!(text(&rt, "crew-routine-panel-when").starts_with("Shop team · "), "{row} {size:?}");
            tap_settled(&mut rt, "crew-routine-panel-edit");
            tap_settled(&mut rt, "crew-routine-answers-pick");
            tap_settled(&mut rt, "crew-routine-answers-item1");
            tap_settled(&mut rt, "crew-routine-save");
            let id = row.rsplit('-').next().expect("the routine");
            let sent = &calls(&rt.state, "crew_routine_save")[0].1;
            assert_eq!((&sent["routineId"], &sent["groupId"]), (&json!(id), &json!("shop-team")), "{row} {size:?}");
            assert!(sent["answers"].is_string(), "{sent}");
        }
    }
}

/// "Edit" on a row that says "Nobody answers".
#[test]
fn who_answers_is_picked_where_a_row_says_that_nobody_does() {
    for size in TALL {
        let mut rt = runtime_with(live(crew::schedule_group_scene), size);
        tap_settled(&mut rt, "crew-schedule-pick-close");
        assert_eq!(answers(&rt), "Who answers: Pick someone");
        tap_settled(&mut rt, "crew-routine-answers-pick");
        tap_settled(&mut rt, "crew-routine-answers-item0");
        tap_settled(&mut rt, "crew-routine-save");
        let sent = &calls(&rt.state, "crew_routine_save")[0].1;
        assert_eq!((&sent["routineId"], &sent["answers"]), (&json!("close"), &json!("bima")), "{size:?}");
    }
}

#[test]
fn the_panel_says_which_group_and_who_answers() {
    for size in SIZES {
        let mut rt = runtime_with(live(scenes::panel_scene), size);
        let line = text(&rt, "crew-routine-panel-when");
        assert!(line.starts_with("Shop team · ") && line.contains("Raka answers, as the lead"), "{line}");
        tap_settled(&mut rt, "crew-routine-panel-run-p1");
        assert!(rt.state.crew_ui.routines.panel.is_none(), "{size:?}");
        assert_eq!(rt.state.crew.crew_page, CrewPage::Group { id: "shop-team".into() });

        let mut s = live(scenes::panel_scene);
        s.crew_ui.routines.panel = Some("beans".into());
        assert!(text(&runtime_with(s, size), "crew-routine-panel-when").contains("Bima answers"));

        let mut s = live(scenes::panel_scene);
        s.crew.groups[0].archived = true;
        assert!(says(&runtime_with(s, size), "Shop team is archived. Its routines wait until you bring it back."));

        let mut s = live(scenes::panel_scene);
        s.crew_ui.routines.panel = Some("close".into());
        let mut rt = runtime_with(s, size);
        assert!(!text(&rt, "crew-routine-panel-when").contains("answers"), "it is said over the buttons");
        assert!(says(&rt, "Nobody answers in Month-end") && !present(&rt, "crew-routine-panel-edit"));
        tap_settled(&mut rt, "crew-routine-panel-failing-fix");
        assert_eq!(answers(&rt), "Who answers: Pick someone");
    }
}

#[test]
fn the_question_before_a_delete_names_the_group() {
    for size in SIZES {
        let mut rt = runtime_with(live(scenes::delete_scene), size);
        assert!(says(&rt, "Stops: this never starts again in Shop team."));
        assert!(says(&rt, "Stays: everything it already did, in Shop team."));
        tap_settled(&mut rt, "confirm");
        assert_eq!(calls(&rt.state, "crew_routine_delete")[0].1, json!({"routineId": "plan"}));
    }
}

#[test]
fn a_sentence_for_a_group_goes_to_its_leader_and_its_answer_opens() {
    for size in SIZES {
        let mut s = live(crew::schedule_group_scene);
        s.crew_ui.routines.ask = TextEdit::new("Every Monday, plan the posts");
        let last = s.crew.last_member.clone();
        let mut rt = runtime_with(s, size);
        tap_settled(&mut rt, "crew-schedule-ask-member");
        tap_settled(&mut rt, "crew-schedule-whom-item4");
        assert!(says(&rt, if size == DESKTOP { "Shop team · Raka sets it up" } else { "Raka, for Shop team" }));
        tap_settled(&mut rt, "crew-routine-ask-send");
        let sent = calls(&rt.state, "crew_routine_ask")[0].1.clone();
        assert_eq!(sent, json!({"memberId": "raka", "text": "Every Monday, plan the posts", "forGroup": "shop-team"}));
        assert_eq!(rt.state.crew.last_member, last, "a group is not a teammate that was used");
        update(&mut rt, |s| answer(s, "crew_routine_ask", Ok(json!({"chatId": "crew-raka"}))));
        let mut own = routine("own");
        own["memberId"] = json!("raka");
        own["proposed"] = json!(true);
        let theirs = shops("theirs", &json!({"proposed": true, "proposedBy": "Raka"}));
        update(&mut rt, |s| {
            s.crew_routines_watched(&json!({"routines": [own.clone()], "groupRoutines": []}));
            assert!(s.crew_ui.routines.dialog.is_none(), "an idea of Raka's own is not the answer");
            s.crew_routines_watched(&json!({"routines": [own], "groupRoutines": [theirs]}));
        });
        assert_eq!(dialog(&rt.state).routine.as_deref(), Some("theirs"));
        assert!(says(&rt, "Raka set this up from what you wrote, for"));
    }
}

/// The sentence and its answer stand in the leader's own chat, so a group that keeps to itself is
/// only in the form.
#[test]
fn a_group_that_keeps_to_itself_is_not_in_the_box() {
    let mut s = live(crew::schedule_group_scene);
    s.crew.groups[0].rest.insert("keepsToItself".into(), json!(true));
    let mut rt = runtime_with(s, DESKTOP);
    tap_settled(&mut rt, "crew-schedule-ask-member");
    assert!(present(&rt, "crew-schedule-whom-item4") && !present(&rt, "crew-schedule-whom-item5"));
    tap_settled(&mut rt, "crew-schedule-whom-item0");
    tap_settled(&mut rt, "crew-routine-new");
    tap_settled(&mut rt, "crew-routine-who-pick");
    assert!(present(&rt, SHOP) && present(&rt, MONTH_END));
}

#[test]
fn every_new_picture_draws_what_it_is_about() {
    let pictures: [(fn(&mut State), &str); 6] = [
        (scenes::who_scene, SHOP),
        (scenes::answers_scene, "crew-routine-answers-item1"),
        (scenes::nobody_scene, "crew-routine-answers-error"),
        (scenes::code_new_scene, "crew-routine-answers-row"),
        (scenes::code_panel_scene, "crew-routine-panel-when"),
        (scenes::asked_scene, "crew-routine-ask-note"),
    ];
    for (draw, key) in pictures {
        for size in SIZES {
            assert!(present(&runtime_with(live(draw), size), key), "{key} at {size:?}");
        }
    }
}
