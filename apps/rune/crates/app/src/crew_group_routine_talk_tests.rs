//! A group with routines of its own: "Routines here", what a routine posted in the conversation, one
//! that a teammate suggests there, what deleting and archiving say, and the notice of a run that ended.

use model::crew::CrewPage;
use model::crew_routines::Whose;
use model::notify::Target;
use rune::Runtime;
use serde_json::{Value, json};

use crate::State;
use crate::crew::routines::talk_scenes as scenes;
use crate::crew_rooms_tests::{rect, says, scene, update};
use crate::crew_routines_tests::{answer, calls};
use crate::tests::{present, runtime_with, tap_settled};

const DESKTOP: (f32, f32) = (1440.0, 900.0);
const PHONE: (f32, f32) = (390.0, 844.0);
/// All of the group's settings page at once.
const LONG_PHONE: (f32, f32) = (390.0, 2600.0);
const SENTENCE: &str = "Say which days, and what each post is about.";
const MARKER: &str = "crew-routine-marker-m1";

fn live(draw: fn(&mut State)) -> State {
    let mut s = scene(draw);
    s.session.status = client::link::Status::Live;
    s
}

fn form_is_for(s: &State) -> Option<&Whose> {
    s.crew_ui.routines.dialog.as_ref().map(|form| &form.whose)
}

fn label(rt: &Runtime<State>, key: &str) -> String {
    let found = rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key));
    found.unwrap_or_else(|| panic!("no element keyed {key}")).label.unwrap_or_default().to_string()
}

#[test]
fn the_panel_beside_the_talk_has_the_routines_of_the_group() {
    let mut rt = runtime_with(live(scenes::talk_scene), DESKTOP);
    assert!(says(&rt, "Routines here"));
    assert!(says(&rt, "Mon 09:00 · Nina") && says(&rt, "Daily 17:00 · Bima"));
    tap_settled(&mut rt, "crew-routine-here-plan");
    assert_eq!(rt.state.crew_ui.routines.panel.as_deref(), Some("plan"));
    update(&mut rt, |s| s.crew_ui.routines.panel = None);
    tap_settled(&mut rt, "crew-group-side-routine-add");
    let shop = Whose::Group("shop-team".into());
    assert_eq!(form_is_for(&rt.state), Some(&shop));
    assert!(says(&rt, "for Shop team") && !present(&rt, "crew-routine-who-pick"));
}

#[test]
fn a_row_says_what_waits_for_the_person() {
    let rt = runtime_with(live(scenes::light_scene), DESKTOP);
    for words in ["Check before it's on", "Daily 08:00 · Nobody answers", "Daily 08:00 · Failed last time", "Daily 08:00 · Paused"] {
        assert!(says(&rt, words), "{words}");
    }
}

/// A question about a price is no failure, also from a computer that counts its run as one.
#[test]
fn a_row_says_that_its_routine_asks_for_the_price() {
    let mut s = live(scenes::talk_scene);
    let mut asks = crate::crew_page_routines_tests::stopped("page_price_unclear");
    asks.as_object_mut().expect("a routine").remove("memberId");
    asks["groupId"] = json!("shop-team");
    asks["unseenFailures"] = json!(1);
    s.crew_routines_watched(&json!({"watchesPages": true, "routines": [], "groupRoutines": [asks]}));
    let rt = runtime_with(s, DESKTOP);
    assert!(says(&rt, "Check the price") && !says(&rt, "Failed last time"));
}

/// The list comes after the page, and an older computer has none for groups.
#[test]
fn nothing_moves_when_the_routines_come_and_an_older_computer_names_none() {
    let mut rt = runtime_with(live(crate::crew::group_chat_scene), DESKTOP);
    let rest = rect(&rt, "crew-group-about");
    let list = |of_groups: Option<&str>| {
        let mut out = json!({"routines": []});
        if let Some(name) = of_groups {
            let mut routine = crate::crew_routines_tests::routine("plan");
            routine.as_object_mut().expect("a routine").remove("memberId");
            routine["groupId"] = json!("shop-team");
            routine["name"] = json!(name);
            out["groupRoutines"] = json!([routine]);
        }
        out
    };
    update(&mut rt, |s| s.crew_routines_watched(&list(None)));
    assert!(!says(&rt, "Routines here"));
    update(&mut rt, |s| s.crew_routines_watched(&list(Some("Plan for the week"))));
    assert!(says(&rt, "Routines here") && present(&rt, "crew-routine-here-plan"));
    assert_eq!(rect(&rt, "crew-group-about"), rest);
    update(&mut rt, |s| {
        s.open_group_about("shop-team");
        s.crew_routines_watched(&list(None));
    });
    assert!(!says(&rt, "Routines here"));
}

#[test]
fn the_settings_page_has_them_too() {
    for size in [(1440.0, 1900.0), LONG_PHONE] {
        let mut rt = runtime_with(live(scenes::about_scene), size);
        assert!(says(&rt, "Routines here") && says(&rt, "Mon 09:00 · Nina"), "{size:?}");
        let [list, delete] = ["crew-group-routines-card", "crew-group-delete"].map(|key| rect(&rt, key));
        assert!(list[1] + list[3] <= delete[1], "they stand over the ways to put the group away");
        tap_settled(&mut rt, "crew-group-routine-add");
        assert_eq!(form_is_for(&rt.state), Some(&Whose::Group("shop-team".into())));
        // An archived group takes no message.
        update(&mut rt, |s| {
            s.crew_ui.routines.dialog = None;
            s.crew.groups.iter_mut().filter(|group| group.id == "shop-team").for_each(|group| group.archived = true);
        });
        assert!(says(&rt, "Mon 09:00 · Paused") && !present(&rt, "crew-group-routine-add"));
    }
}

#[test]
fn what_a_routine_posted_is_a_line_and_not_the_persons_words() {
    for draw in [scenes::talk_scene as fn(&mut State), scenes::code_scene] {
        for size in [DESKTOP, PHONE] {
            let mut rt = runtime_with(live(draw), size);
            assert!(present(&rt, MARKER) && says(&rt, "Plan for the week"), "{size:?}");
            assert!(!says(&rt, SENTENCE) && !says(&rt, "Show the instructions"), "Simple has no use for them");
            update(&mut rt, |s| s.crew.detailed = true);
            assert!(!says(&rt, SENTENCE));
            tap_settled(&mut rt, "crew-routine-marker-body-m1-open");
            assert!(says(&rt, SENTENCE) && says(&rt, "Hide the instructions"));
        }
    }
}

/// Shop team while nobody has read the newest message yet. A routine posted it, or the person wrote it.
fn unread(by_routine: bool) -> Value {
    let mut message = json!({"kind": "message", "id": "m1", "seq": 1, "rev": 1, "groupId": "shop-team", "at": 1, "text": "Plan the week.", "mentions": []});
    if by_routine {
        message["routine"] = json!({"id": "plan", "name": "Plan for the week", "runId": "g1"});
    }
    let turn = json!({
        "kind": "turn", "id": "t1", "seq": 2, "rev": 2, "groupId": "shop-team", "requestId": "m1", "memberId": "nina", "memberName": "Nina",
        "cause": "message", "state": "queued", "createdAt": 1,
    });
    json!({"groupId": "shop-team", "entries": [message, turn], "hasMore": false, "canTakeBack": true})
}

#[test]
fn what_a_routine_posted_is_not_there_to_take_back() {
    for by_routine in [false, true] {
        let mut s = live(crate::crew::group_chat_scene);
        s.crew_room_watched("group:shop-team", &unread(by_routine), false);
        let rt = runtime_with(s, DESKTOP);
        assert_eq!(says(&rt, model::crew_box_words::TAKE_BACK), !by_routine);
        assert_eq!(label(&rt, "crew-group-stop-all") == "Stop what they are doing", by_routine);
    }
}

#[test]
fn a_suggestion_in_a_group_says_whose_it_would_be() {
    for size in [DESKTOP, PHONE] {
        let mut rt = runtime_with(live(scenes::offer_scene), size);
        assert!(says(&rt, "Mondays at 09:00 · for Shop team"), "{size:?}");
        tap_settled(&mut rt, "crew-suggested-check-plan");
        assert_eq!(form_is_for(&rt.state), Some(&Whose::Group("shop-team".into())));
        assert!(says(&rt, "Nina suggests this routine, for Shop team"));
    }
}

#[test]
fn deleting_and_archiving_say_what_becomes_of_the_routines() {
    let rt = runtime_with(live(scenes::delete_scene), DESKTOP);
    assert!(says(&rt, "The conversation, its 2 routines and what each teammate did for it are deleted. Their own chats stay."));

    let mut s = live(scenes::about_scene);
    s.archive_group("shop-team", true);
    let more = s.toasts.visible().last().and_then(|toast| toast.description.clone()).expect("what it means");
    assert!(more.ends_with("Its routines wait until you bring it back."), "{more}");
}

/// The form stays while the group's tab is on screen, and is put aside with it.
#[test]
fn in_code_the_form_stands_over_the_groups_tab() {
    for size in [DESKTOP, PHONE] {
        let mut s = live(scenes::code_new_scene);
        s.crew_code_tick();
        let rt = runtime_with(s, size);
        assert!(present(&rt, "crew-routine-answers-row") && says(&rt, "for Shop team"), "{size:?}");
        assert!(!present(&rt, "crew-routine-who-pick"));
    }
}

const RUN_AT: i64 = 1_797_700_000_000;

/// A frame of all groups. `ended` is how the last run of Shop team's routine ended.
fn groups(ended: Option<&str>, read: i64) -> Value {
    let mut shop = json!({"groupId": "shop-team", "running": 0, "lastAt": RUN_AT - 60_000, "readRev": read, "saidRev": 4});
    if let Some(how) = ended {
        shop["routineEnded"] = json!({"runId": "g7", "id": "plan", "name": "Plan for the week", "at": RUN_AT, "how": how});
    }
    json!({"groups": [shop], "handoffsRev": 1})
}

fn conversation(state: &str, said: &str) -> Value {
    let message = json!({
        "kind": "message", "id": "m7", "seq": 7, "rev": 7, "groupId": "shop-team", "at": RUN_AT - 60_000, "text": "Plan the week.", "mentions": [],
        "routine": {"id": "plan", "name": "Plan for the week", "runId": "g7"},
    });
    let turn = json!({
        "kind": "turn", "id": "t7", "seq": 8, "rev": 8, "groupId": "shop-team", "requestId": "m7", "memberId": "nina", "memberName": "Nina",
        "cause": "message", "state": state, "text": said, "chatId": "shop-nina", "chatTurnId": "crew-t7",
        "createdAt": RUN_AT - 60_000, "startedAt": RUN_AT - 60_000, "finishedAt": RUN_AT,
    });
    json!({"groupId": "shop-team", "entries": [message, turn], "hasMore": true})
}

const READ: &str = "crew_group_messages";

/// Today is on screen, and Shop team's routine is at work.
fn away() -> State {
    let mut s = live(scenes::talk_scene);
    s.open_crew_page(CrewPage::Today);
    s.crew_rooms_activity(&groups(None, 3));
    s
}

fn told(s: &State) -> Vec<(&str, &str)> {
    s.notify.sent.iter().map(|notice| (notice.title.as_str(), notice.body.as_str())).collect()
}

#[test]
fn a_run_that_ended_is_told_once_in_the_words_of_the_push() {
    let ends = |how: &str, said: &str, hides: bool| {
        let mut s = away();
        s.push.hide_content = hides;
        s.crew_rooms_activity(&groups(Some(how), 3));
        s.crew_rooms_activity(&groups(Some(how), 3));
        assert_eq!(calls(&s, READ).len(), 1, "one run is one notice");
        answer(&mut s, READ, Ok(conversation(how, said)));
        s
    };
    let s = ends("done", "**Tuesday:** the roast.\n\nThursday: the beans.", false);
    assert_eq!(told(&s), [("Shop team", "Plan for the week: Tuesday: the roast. Thursday: the beans.")]);
    assert_eq!(s.notify.sent[0].target, Some(Target::Chat("shop-nina".into())));
    assert_eq!(s.notify.sent[0].id.as_deref(), Some("routine-g7"), "the push has the same name");
    assert_eq!(told(&ends("done", "Tuesday: the roast.", true)), [("Troupe", "Nina answered.")]);
    assert_eq!(told(&ends("done", "", false)), [("Shop team", "Plan for the week: Nina is done.")]);
    assert_eq!(told(&ends("failed", "", false)), [("Shop team", "Plan for the week: Something went wrong while Nina was working.")]);
}

/// The list of groups names the reason. An older computer has it only at the turn, or nowhere.
#[test]
fn a_run_that_went_in_circles_is_told_as_the_push_tells_it() {
    let told_with = |run: Value, turn: Value| {
        let mut s = away();
        s.push.hide_content = false;
        let mut frame = groups(Some("failed"), 3);
        let mut said = conversation("failed", "");
        for (into, fields) in [(&mut frame["groups"][0]["routineEnded"], run), (&mut said["entries"][1], turn)] {
            into.as_object_mut().expect("an entry").extend(fields.as_object().expect("fields").clone());
        }
        s.crew_rooms_activity(&frame);
        answer(&mut s, READ, Ok(said));
        s.notify.sent[0].body.clone()
    };
    let circles = || json!({"reason": "went_in_circles", "times": 5});
    let words = "Plan for the week: Nina stopped. The same step gave the same answer 5 times.";
    assert_eq!(told_with(circles(), json!({})), words);
    assert_eq!(told_with(json!({}), circles()), words);
    let other = "Plan for the week: Something went wrong while Nina was working.";
    assert_eq!(told_with(json!({"reason": "turn_failed"}), json!({"reason": "turn_failed"})), other);

    // Its answer is too far back to know whose it was.
    let mut s = away();
    s.push.hide_content = false;
    let mut frame = groups(Some("failed"), 3);
    frame["groups"][0]["routineEnded"].as_object_mut().expect("a run").extend(circles().as_object().expect("fields").clone());
    s.crew_rooms_activity(&frame);
    answer(&mut s, READ, Ok(json!({"groupId": "shop-team", "entries": [], "hasMore": true})));
    let words = "Plan for the week: Didn't finish. The same step gave the same answer 5 times.";
    assert_eq!(told(&s), [("Shop team", words)]);
}

/// The host stops waiting after 2 hours and tells the run when Nina is done.
#[test]
fn a_run_that_took_too_long_is_told_with_what_came_of_it() {
    let mut s = away();
    s.push.hide_content = false;
    s.crew_rooms_activity(&groups(Some("done"), 3));
    let mut said = conversation("failed", "");
    said["entries"][1]["reason"] = json!("still_working");
    let mut late = conversation("done", "Tuesday: the roast.")["entries"][1].clone();
    for (field, value) in [("id", json!("t9")), ("seq", json!(9)), ("rev", json!(9)), ("follows", json!("t7")), ("chatTurnId", json!("crew-t9"))] {
        late[field] = value;
    }
    said["entries"].as_array_mut().expect("entries").push(late);
    answer(&mut s, READ, Ok(said));
    assert_eq!(told(&s), [("Shop team", "Plan for the week: Tuesday: the roast.")]);
}

#[test]
fn a_run_is_told_also_when_the_clock_was_set_back() {
    let mut before = groups(Some("stopped"), 3);
    before["groups"][0]["routineEnded"]["runId"] = json!("g6");
    before["groups"][0]["routineEnded"]["at"] = json!(RUN_AT + 86_400_000);
    let mut s = away();
    s.push.hide_content = false;
    s.crew_rooms_activity(&before);
    s.crew_rooms_activity(&groups(Some("done"), 3));
    answer(&mut s, READ, Ok(conversation("done", "Tuesday: the roast.")));
    assert_eq!(told(&s), [("Shop team", "Plan for the week: Tuesday: the roast.")]);
}

/// Much was said since the routine posted.
#[test]
fn a_run_whose_answer_is_far_back_is_told_in_general_words() {
    let ends = |how: &str, hides: bool| {
        let mut s = away();
        s.push.hide_content = hides;
        s.crew_rooms_activity(&groups(Some(how), 3));
        answer(&mut s, READ, Ok(json!({"groupId": "shop-team", "entries": [], "hasMore": true})));
        s
    };
    assert_eq!(told(&ends("failed", false)), [("Shop team", "Plan for the week: Didn't finish.")]);
    assert_eq!(told(&ends("failed", true)), [("Troupe", "A teammate couldn't answer.")]);
    assert_eq!(told(&ends("done", true)), [("Troupe", "A teammate is done.")]);
    let mut s = ends("done", false);
    assert_eq!(told(&s), [("Shop team", "Plan for the week: Is done.")]);
    let notice = s.notify.sent[0].clone();
    assert_eq!(notice.id.as_deref(), Some("routine-g7"));
    s.notification_clicked(&notice.target.expect("a way there").encode());
    assert_eq!(s.crew.crew_page, CrewPage::Group { id: "shop-team".into() });
}

#[test]
fn a_run_is_not_told_to_who_has_seen_it_or_stopped_it() {
    let asks = |s: &State| calls(s, READ).len();
    let mut s = away();
    s.crew_rooms_activity(&groups(Some("stopped"), 3));
    assert_eq!(asks(&s), 0, "the person stopped it");

    let mut s = away();
    s.crew_rooms_activity(&groups(Some("done"), 4));
    assert_eq!(asks(&s), 0, "it was read on another device");

    let mut s = live(scenes::talk_scene);
    s.crew_rooms_activity(&groups(None, 3));
    s.crew_rooms_activity(&groups(Some("done"), 3));
    assert_eq!(asks(&s), 0, "the group is on screen");

    // The person opens the group before the answer is here.
    let mut s = away();
    s.crew_rooms_activity(&groups(Some("done"), 3));
    s.open_group_here("shop-team");
    answer(&mut s, READ, Ok(conversation("done", "Tuesday: the roast.")));
    assert!(s.notify.sent.is_empty());

    // The computer sends no push of these either.
    for (field, value) in [("reason", json!("host_stopped")), ("chatId", Value::Null)] {
        let mut s = away();
        s.crew_rooms_activity(&groups(Some("failed"), 3));
        let mut said = conversation("failed", "");
        said["entries"][1][field] = value;
        answer(&mut s, READ, Ok(said));
        assert!(s.notify.sent.is_empty(), "{field}");
    }

    // What had ended before the app looked.
    let mut s = State::default();
    s.crew_rooms_activity(&groups(Some("done"), 3));
    assert_eq!(asks(&s), 0);
}

/// The newest message of a group is a routine's, or the person's own. Neither is said in a list.
#[test]
fn a_list_of_groups_does_not_say_you_for_a_routine() {
    for draw in [scenes::talk_scene as fn(&mut State), scenes::code_scene] {
        for size in [DESKTOP, PHONE] {
            let mut rt = runtime_with(live(draw), size);
            let mut frame = groups(None, 3);
            frame["groups"][0]["last"] = json!({"memberId": null, "line": "Count the beans again.", "routine": true});
            update(&mut rt, |s| {
                s.crew_rooms_activity(&frame);
                s.open_crew_page(CrewPage::Today);
            });
            assert!(!says(&rt, "Count the beans again."), "{size:?}");
            assert!(!rt.elements().iter().any(|e| e.text.as_deref().is_some_and(|text| text == "You" || text.starts_with("You: "))), "{size:?}");
        }
    }
}

#[test]
fn every_new_picture_draws_what_it_is_about() {
    let pictures: [(fn(&mut State), &str); 9] = [
        (scenes::talk_scene, MARKER),
        (scenes::detailed_scene, "crew-routine-marker-body-m1"),
        (scenes::light_scene, MARKER),
        (scenes::none_scene, "crew-group-transcript"),
        (scenes::about_scene, "crew-group-about-page"),
        (scenes::offer_scene, "crew-suggested-row-plan"),
        (scenes::delete_scene, "confirm"),
        (scenes::code_scene, MARKER),
        (scenes::code_new_scene, "crew-routine-answers-row"),
    ];
    for (draw, key) in pictures {
        for size in [DESKTOP, PHONE] {
            assert!(present(&runtime_with(live(draw), size), key), "{key} at {size:?}");
        }
    }
}
