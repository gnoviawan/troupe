//! Routines that belong to a group, where the routines of the whole crew are listed: whose they are,
//! that nobody answers in a group, and the way to the answer in its conversation.

use model::crew::CrewPage;
use model::crew_routines::Missed;
use rune::Runtime;
use serde_json::{Value, json};

use crate::crew::routines::RunsOf;
use crate::crew_rooms_tests::{rect, room_delta, says, scene, turn, update};
use crate::crew_routines_tests::{answer, calls, routine};
use crate::tests::{present, runtime_with, tap, tap_settled};
use crate::{State, crew};

const DESKTOP: (f32, f32) = (1440.0, 1400.0);
const PHONE: (f32, f32) = (390.0, 2400.0);

fn live(draw: fn(&mut State)) -> State {
    let mut s = scene(draw);
    s.session.status = client::link::Status::Live;
    s
}

/// What the row whose key begins with `key` is called.
fn label(rt: &Runtime<State>, key: &str) -> String {
    let found = rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref().is_some_and(|k| k.starts_with(key)));
    found.and_then(|e| e.label).unwrap_or_else(|| panic!("no row {key}")).to_string()
}

fn times(rt: &Runtime<State>, words: &str) -> usize {
    rt.elements().iter().filter(|e| !e.exiting && e.text.as_deref() == Some(words)).count()
}

fn text(rt: &Runtime<State>, key: &str) -> String {
    let found = rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key));
    found.and_then(|e| e.text).unwrap_or_else(|| panic!("no words {key}")).to_string()
}

fn picked(rt: &Runtime<State>) -> Option<&str> {
    rt.state.crew_ui.routines.dialog.as_ref().and_then(|draft| draft.routine.as_deref())
}

const PLAN: &str = "crew-schedule-slot-plan";
const CLOSE: &str = "crew-schedule-slot-close";
const BEANS: &str = "crew-schedule-daily-beans";

#[test]
fn the_week_says_which_group_and_where_nobody_answers() {
    for size in [DESKTOP, PHONE] {
        let mut rt = runtime_with(live(crew::schedule_group_scene), size);
        assert!(label(&rt, PLAN).starts_with("09:00, Plan for the week, Shop team, "), "{}", label(&rt, PLAN));
        assert!(label(&rt, BEANS).ends_with("Shop team, Tomorrow"), "{}", label(&rt, BEANS));
        assert!(label(&rt, CLOSE).ends_with("Month-end, Nobody answers"), "{}", label(&rt, CLOSE));
        assert!(!present(&rt, "crew-schedule-pick-plan"), "its leader answers");
        tap_settled(&mut rt, "crew-schedule-pick-close");
        assert_eq!(picked(&rt), Some("close"), "{size:?}");
    }
}

/// The one picked for a routine answers, else the leader. Nobody else does when they can't.
#[test]
fn a_routine_waits_for_the_one_who_answers_it() {
    fn pause(s: &mut State, id: &str) {
        s.crew.members.iter_mut().find(|m| m.id == id).expect("a teammate").paused = true;
    }
    let with = |change: fn(&mut State)| {
        let mut s = live(crew::schedule_group_scene);
        change(&mut s);
        runtime_with(s, DESKTOP)
    };
    let rt = with(|s| pause(s, "raka"));
    assert!(label(&rt, PLAN).ends_with("Paused") && label(&rt, BEANS).ends_with("Tomorrow"));
    let rt = with(|s| pause(s, "bima"));
    assert!(!label(&rt, PLAN).ends_with("Paused") && label(&rt, BEANS).ends_with("Paused"));
    // Bima was picked and is in the group no more. Raka, who leads it, does not take over.
    let rt = with(|s| s.crew.groups[0].members.retain(|id| id != "bima"));
    assert!(label(&rt, BEANS).ends_with("Nobody answers") && present(&rt, "crew-schedule-pick-beans"));
    // Raka was let go. The group still names him.
    let rt = with(|s| s.crew.members.retain(|m| m.id != "raka"));
    assert!(label(&rt, PLAN).ends_with("Nobody answers"));
}

#[test]
fn an_archived_group_is_paused_and_has_nothing_to_pick() {
    let mut s = live(crew::schedule_group_scene);
    for group in &mut s.crew.groups {
        group.archived = true;
    }
    let rt = runtime_with(s, DESKTOP);
    for row in [PLAN, BEANS, CLOSE] {
        assert!(label(&rt, row).ends_with("Paused"), "{}", label(&rt, row));
    }
    assert!(!present(&rt, "crew-schedule-pick-close"));
}

#[test]
fn a_device_that_only_looks_is_offered_no_edit() {
    let mut s = live(crew::schedule_group_scene);
    s.crew.read_only = true;
    let rt = runtime_with(s, DESKTOP);
    assert!(label(&rt, CLOSE).ends_with("Nobody answers") && !present(&rt, "crew-schedule-pick-close"));
}

#[test]
fn all_routines_has_the_groups_after_the_teammates() {
    for size in [DESKTOP, PHONE] {
        let mut rt = runtime_with(live(crew::schedule_group_all_scene), size);
        let tops = ["crew-schedule-of-bima", "crew-schedule-of-group-shop-team", "crew-schedule-of-group-month-end"].map(|key| rect(&rt, key)[1]);
        assert!(tops.is_sorted(), "{tops:?}");
        assert_eq!(times(&rt, "Nobody answers in Month-end"), 1, "{size:?}");
        let line = text(&rt, "crew-routine-line-close");
        assert!(!line.contains("Nobody"), "said once: {line}");
        tap_settled(&mut rt, "crew-routine-failing-close-fix");
        assert_eq!(picked(&rt), Some("close"), "{size:?}");
    }
}

/// Schedule reads everyone's runs, and a group's are among them.
#[test]
fn all_routines_says_why_a_groups_run_failed() {
    let mut plan = routine("plan");
    plan.as_object_mut().expect("a routine").remove("memberId");
    plan["groupId"] = json!("shop-team");
    plan["lastRun"] = json!({"runId": "g4", "status": "failed", "finishedAt": crate::ids::now_ms() as i64});
    let run = json!({"runId": "g4", "routineId": "plan", "groupId": "shop-team", "status": "failed", "stopReason": "turn_failed"});
    let mut s = live(crew::schedule_group_all_scene);
    s.crew_routines_watched(&json!({"routines": [], "groupRoutines": [plan]}));
    s.crew_ui.routines.fill(RunsOf::Week, &json!({"runs": [run]}));
    let line = text(&runtime_with(s, DESKTOP), "crew-routine-line-plan");
    assert!(line.ends_with("Failed today: The teammate couldn't finish it"), "{line}");
}

/// An older host says nothing of routines for groups, and no row does.
#[test]
fn without_routines_for_groups_the_pages_stay_as_they_were() {
    let mut s = live(crew::schedule_all_scene);
    s.crew.groups = scene(crew::schedule_group_scene).crew.groups;
    let rt = runtime_with(s, DESKTOP);
    assert!(!rt.state.crew_ui.routines.list.for_groups());
    assert!(present(&rt, "crew-schedule-of-leo") && !present(&rt, "crew-schedule-of-group-shop-team"));
}

#[test]
fn activity_tells_what_a_group_did_and_not_what_it_keeps() {
    for size in [DESKTOP, PHONE] {
        let mut rt = runtime_with(live(crew::activity_group_scene), size);
        assert!(says(&rt, "Shop team finished “Plan for the week”"));
        assert_eq!(text(&rt, "crew-activity-detail-g1"), "Three posts, and the market on Saturday");
        assert!(says(&rt, "Month-end finished “Close the books”") && !present(&rt, "crew-activity-detail-g3"));
        assert_eq!(text(&rt, "crew-activity-detail-g2"), "Nobody answers in Month-end");
        tap_settled(&mut rt, "crew-activity-do-g2");
        assert_eq!(picked(&rt), Some("close"), "{size:?}");
    }
    // Raka answered in the group. It is not in the list of what he did himself.
    let mut s = live(crew::activity_group_scene);
    s.crew_ui.feeds.member = Some("raka".into());
    assert!(!present(&runtime_with(s, DESKTOP), "crew-activity-g1"));
    let mut s = live(crew::activity_group_scene);
    s.crew.groups.clear();
    assert!(says(&runtime_with(s, DESKTOP), "A past group finished “Plan for the week”"));
}

fn message(id: &str, seq: i64, words: &str) -> Value {
    json!({"kind": "message", "id": id, "seq": seq, "rev": seq, "at": seq, "text": words, "mentions": []})
}

fn much_else(from: i64) -> impl Iterator<Item = Value> {
    (from..from + 60).map(|seq| message(&format!("late-{seq}"), seq, &format!("Something else, number {seq}.")))
}

/// Shop team's conversation, where a routine posted before much else was said. `end` is how the turn
/// ended that it asked for.
fn conversation_where(end: &Value, later: impl IntoIterator<Item = Value>) -> State {
    let mut s = live(crew::group_chat_scene);
    let mut posted = message("m9", 40, "Write the plan for the week.");
    posted["routine"] = json!({"id": "plan", "name": "Plan for the week", "runId": "g1"});
    let mut answer = turn("t-plan", 41, end);
    answer["requestId"] = json!("m9");
    answer["finishedAt"] = json!(41);
    let entries = [posted, answer].into_iter().chain(much_else(42)).chain(later);
    s.apply(room_delta(&Value::Array(entries.collect())));
    s
}

fn conversation() -> State {
    conversation_where(&json!({"state": "done", "text": "Three posts, and the market on Saturday."}), [])
}

fn plan_ran(s: &mut State, of: RunsOf) {
    let now = crate::ids::now_ms() as i64;
    let run = json!({
        "runId": "g1", "routineId": "plan", "groupId": "shop-team", "routineName": "Plan for the week", "status": "succeeded",
        "scheduledFor": now, "startedAt": now, "finishedAt": now, "chatId": "crew-raka", "summary": "Three posts",
    });
    // It was deleted since, and the crew has another one.
    s.crew_routines_watched(&json!({"routines": [routine("other")], "groupRoutines": []}));
    s.crew_ui.routines.fill(of, &json!({"runs": [run]}));
}

fn shop() -> CrewPage {
    CrewPage::Group { id: "shop-team".into() }
}

/// Presses `row` on `page` after the plan ran, and looks for `answer` in the group.
fn opens(mut s: State, page: CrewPage, of: RunsOf, row: &str, answer: &str) {
    let entries = s.crew_ui.rooms.group("shop-team").expect("the room").room.clone();
    plan_ran(&mut s, of);
    s.open_crew_page(page);
    let mut rt = runtime_with(s, (1440.0, 900.0));
    tap(&mut rt, row);
    assert_eq!(rt.state.crew.crew_page, shop(), "{row}");
    update(&mut rt, |s| {
        s.crew_ui.rooms.group_mut("shop-team").room = entries;
    });
    for _ in 0..3 {
        rt.update_if(|s, tx| s.crew_activity_poll(tx));
        rt.frame(0.016);
    }
    let [_, top, _, height] = rect(&rt, answer);
    assert!(top >= 0.0 && top + height <= 900.0, "{row}: the answer is on screen: {top} and {height} high");
}

#[test]
fn a_run_opens_its_answer_in_the_group() {
    for (page, of, row) in [
        (CrewPage::Activity, RunsOf::Week, "crew-activity-open-g1"),
        (CrewPage::Schedule, RunsOf::Week, "crew-schedule-run-g1"),
        (CrewPage::Today, RunsOf::Today, "crew-today-done-g1"),
    ] {
        opens(conversation(), page, of, row, "crew-group-turn-t-plan");
    }
}

/// The host stops waiting after 2 hours, and Raka goes on. What he says then is the answer.
#[test]
fn a_run_that_took_too_long_opens_what_came_of_it() {
    let late = turn("t-late", 110, &json!({
        "requestId": "m9", "follows": "t-plan", "state": "done", "startedAt": 110, "finishedAt": 111, "text": "Three posts, after all.",
    }));
    let s = conversation_where(&json!({"state": "failed", "reason": "still_working"}), std::iter::once(late).chain(much_else(112)));
    opens(s, CrewPage::Activity, RunsOf::Week, "crew-activity-open-g1", "crew-group-turn-t-late");
    // Something else that came of an answer is not the answer.
    let helper = turn("t-late", 110, &json!({
        "requestId": "m9", "follows": "t-plan", "state": "done", "startedAt": 110, "finishedAt": 111, "text": "The pictures are there too.",
    }));
    let s = conversation_where(&json!({"state": "done", "text": "Three posts."}), std::iter::once(helper).chain(much_else(112)));
    opens(s, CrewPage::Activity, RunsOf::Week, "crew-activity-open-g1", "crew-group-turn-t-plan");
}

/// The conversation says who answered, and else the chat it was in. Without both it stays open.
#[test]
fn why_a_run_failed_names_who_answered_and_never_the_group() {
    let now = crate::ids::now_ms() as i64;
    let failed = |run: &str, reason: &str, chat: Value| {
        json!({
            "runId": run, "routineId": "plan", "groupId": "shop-team", "routineName": "Plan for the week", "status": "failed",
            "stopReason": reason, "scheduledFor": now, "startedAt": now, "finishedAt": now, "chatId": chat,
        })
    };
    let runs = json!({"runs": [
        failed("g1", "member_gone", Value::Null),
        failed("g2", "turn_failed", json!("crew-nina")),
        failed("g3", "agent_not_installed", Value::Null),
    ]});
    let mut plan = routine("plan");
    plan.as_object_mut().expect("a routine").remove("memberId");
    plan["groupId"] = json!("shop-team");
    for size in [DESKTOP, PHONE] {
        let mut s = conversation();
        s.crew_routines_watched(&json!({"routines": [], "groupRoutines": [plan]}));
        s.crew_ui.routines.fill(RunsOf::Routine("plan".into()), &runs);
        s.crew_ui.routines.panel = Some("plan".into());
        let rt = runtime_with(s, size);
        for words in ["Raka isn't on the crew any more", "Nina couldn't finish it", "The teammate's AI isn't installed"] {
            assert!(says(&rt, words), "{size:?}: {words}");
        }
    }
    let mut s = conversation();
    s.crew_ui.routines.fill(RunsOf::Week, &json!({"runs": [failed("g1", "member_gone", Value::Null)]}));
    let room = s.crew_ui.rooms.group("shop-team").expect("the room").room.clone();
    s.open_crew_page(CrewPage::Activity);
    s.crew_ui.rooms.group_mut("shop-team").room = room;
    assert_eq!(text(&runtime_with(s, DESKTOP), "crew-activity-detail-g1"), "Raka isn't on the crew any more");
}

#[test]
fn a_change_that_needs_somebody_to_answer_says_so() {
    let mut s = live(crew::schedule_group_scene);
    let missed = s.crew_ui.routines.list.get("beans").expect("the beans").missed;
    s.set_routine_missed("beans", if missed == Missed::Skip { Missed::RunOnce } else { Missed::Skip });
    answer(&mut s, "crew_routine_save", Err(("VALIDATION_ERROR", "who answers has to be in the group")));
    let toast = s.toasts.visible().last().expect("why it is as it was").clone();
    assert_eq!((toast.title.as_str(), toast.description.as_deref()), ("Could not change the routine", Some("Pick who answers.")));
}

#[test]
fn today_has_a_groups_routine_in_both_lists() {
    for size in [DESKTOP, PHONE] {
        let rt = runtime_with(live(crew::today_group_routine_scene), size);
        assert!(label(&rt, "crew-today-slot-plan").starts_with("Shop team: Plan for the week, "));
        assert!(label(&rt, "crew-today-done-g1").starts_with("Shop team: Plan for the week, "));
    }
}

#[test]
fn today_says_why_nothing_comes_up() {
    let mut s = live(crew::today_group_routine_scene);
    let plan = scene(crew::schedule_group_scene).crew_ui.routines.list.get("plan").expect("the plan").upcoming.clone();
    let mut only = routine("plan");
    only.as_object_mut().expect("a routine").remove("memberId");
    only["groupId"] = json!("shop-team");
    only["upcoming"] = json!(plan);
    s.crew_routines_watched(&json!({"routines": [], "groupRoutines": [only]}));
    s.crew.groups.iter_mut().find(|group| group.id == "shop-team").expect("Shop team").lead = None;
    assert!(says(&runtime_with(s, DESKTOP), "Nobody answers for the routines coming up."));
}

#[test]
fn the_tab_in_code_has_the_groups_routines_too() {
    for size in [DESKTOP, PHONE] {
        let mut rt = runtime_with(live(crew::code_automations_groups_scene), size);
        assert!(text(&rt, "code-routine-line-plan").starts_with("Ran 00:09 · next "), "{}", text(&rt, "code-routine-line-plan"));
        assert!(text(&rt, "code-routine-line-beans").starts_with("New · next "));
        assert_eq!(text(&rt, "code-routine-line-close"), "Failed yesterday · nobody answers");
        assert!(label(&rt, "code-routine-plan").contains("Shop team, "));
        tap_settled(&mut rt, "code-routine-pick-close");
        assert_eq!(picked(&rt), Some("close"), "{size:?}");
    }
}

/// The host takes a routine whole. One of a group goes back as the group's, with who answers it.
#[test]
fn a_change_from_a_list_keeps_whose_it_is() {
    let mut s = live(crew::schedule_group_scene);
    let missed = s.crew_ui.routines.list.get("beans").expect("the beans").missed;
    s.set_routine_missed("beans", if missed == Missed::Skip { Missed::RunOnce } else { Missed::Skip });
    let sent = &calls(&s, "crew_routine_save")[0].1;
    assert_eq!((&sent["groupId"], &sent["answers"]), (&json!("shop-team"), &json!("bima")));
    assert!(sent.get("memberId").is_none(), "the host takes one of the two");
}
