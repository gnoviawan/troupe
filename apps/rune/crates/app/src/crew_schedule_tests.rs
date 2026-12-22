//! Schedule and Activity: when they read, who gets a sentence, what the member picker saves, and
//! what each page says on a host that lacks half of it.

use model::crew::CrewPage;
use rune::TextEdit;
use serde_json::json;

use crate::crew::routine_ask::AskNote;
use crate::crew::routines::Then;
use crate::crew_routines_tests::{answer, calls, frame, proposal, routine, set_message, watches};
use crate::tests::{present, runtime_with, tap, tap_settled};
use crate::{State, crew};

const DESKTOP: (f32, f32) = (1440.0, 900.0);
const PHONE: (f32, f32) = (390.0, 844.0);

/// Mia and Leo on a live link, with `page` just opened.
fn on(page: CrewPage) -> State {
    let mut s = State::default();
    crew::members_scene(&mut s);
    s.session.status = client::link::Status::Live;
    s.open_crew_page(page);
    s
}

fn schedule(routines: &[serde_json::Value]) -> State {
    let mut s = on(CrewPage::Schedule);
    s.crew_routines_tick();
    frame(&mut s, routines);
    s.crew_routines_tick();
    s
}

fn says(rt: &rune::Runtime<State>, words: &str) -> bool {
    rt.elements().iter().any(|e| !e.exiting && e.text.as_deref() == Some(words))
}

fn asked_member(s: &State) -> Option<&str> {
    s.schedule_ask_member().map(|m| m.id.as_str())
}

#[test]
fn both_pages_read_the_week_when_they_open_and_not_before() {
    for page in [CrewPage::Schedule, CrewPage::Activity] {
        let mut s = on(page);
        assert_eq!(watches(&s), 0, "opening alone sends nothing until the next tick");
        s.crew_routines_tick();
        assert_eq!(watches(&s), 1);
        assert!(calls(&s, "crew_routine_runs").is_empty(), "runs wait for the routines");
        frame(&mut s, &[routine("a")]);
        s.crew_routines_tick();
        s.crew_routines_tick();
        let reads = calls(&s, "crew_routine_runs");
        assert_eq!(reads.len(), 1);
        assert_eq!(reads[0].1, json!({"limit": 100}));
    }
}

#[test]
fn the_box_starts_on_the_member_last_used_and_keeps_its_words_for_another() {
    let mut s = on(CrewPage::Today);
    s.crew.last_member = Some("leo".into());
    s.hold_ask_for("mia");
    s.crew_ui.routines.ask = TextEdit::new("typed for Mia");
    s.open_crew_page(CrewPage::Schedule);
    assert_eq!(asked_member(&s), Some("leo"));
    assert!(s.crew_ui.routines.ask.text.is_empty(), "words typed for Mia do not go to Leo");

    s.crew_ui.routines.ask = TextEdit::new("Every Friday, send me the sales");
    s.ask_someone_else("mia");
    assert_eq!(asked_member(&s), Some("mia"));
    s.open_crew_page(CrewPage::Schedule);
    assert_eq!(asked_member(&s), Some("mia"), "opening the page it is on changes nothing");
    s.ask_for_routine("mia");
    let sent = &calls(&s, "crew_routine_ask")[0].1;
    assert_eq!(sent, &json!({"memberId": "mia", "text": "Every Friday, send me the sales"}));
    s.ask_someone_else("leo");
    assert_eq!(asked_member(&s), Some("mia"), "a sentence on its way keeps its member");
}

#[test]
fn schedule_opens_only_the_answer_to_its_sentence() {
    let mut s = schedule(&[]);
    frame(&mut s, &[proposal("idea")]);
    assert!(s.crew_ui.routines.dialog.is_none(), "a member's own idea waits in the list");
    s.crew_ui.routines.ask = TextEdit::new("Every Friday, send me the sales");
    s.ask_someone_else("mia");
    s.ask_for_routine("mia");
    answer(&mut s, "crew_routine_ask", Ok(json!({"chatId": "crew-mia"})));
    assert_eq!(s.crew_ui.routines.ask_note, Some(AskNote::Sent));
    frame(&mut s, &[proposal("idea"), proposal("answer")]);
    let draft = s.crew_ui.routines.dialog.as_ref().expect("the answer opened");
    assert_eq!(draft.routine.as_deref(), Some("answer"));
}

#[test]
fn a_proposal_for_another_member_is_saved_as_theirs_and_the_first_one_goes() {
    let mut rt = runtime_with(schedule(&[proposal("p")]), DESKTOP);
    tap_settled(&mut rt, "crew-schedule-look-p");
    tap_settled(&mut rt, "crew-routine-who-pick");
    tap_settled(&mut rt, "crew-routine-who-item1");
    let mut s = rt.state;
    s.submit_routine(Then::Close);
    assert!(calls(&s, "crew_routine_approve").is_empty());
    let payload = &calls(&s, "crew_routine_save")[0].1;
    assert_eq!(payload["memberId"], "leo");
    assert_eq!(payload["enabled"], true);
    assert!(payload.get("routineId").is_none(), "the host never moves a routine between members");
    answer(&mut s, "crew_routine_save", Err(("VALIDATION_ERROR", "a member can have at most 50 routines")));
    assert!(calls(&s, "crew_routine_delete").is_empty(), "nothing goes until its copy is saved");
    s.submit_routine(Then::Close);
    let mut theirs = routine("new");
    theirs["memberId"] = json!("leo");
    answer(&mut s, "crew_routine_save", Ok(json!({ "routine": theirs })));
    assert!(s.crew_ui.routines.dialog.is_none());
    assert_eq!(calls(&s, "crew_routine_delete")[0].1, json!({"routineId": "p"}));
    answer(&mut s, "crew_routine_delete", Ok(json!({})));
    let left: Vec<&str> = s.crew_ui.routines.list.all().iter().map(|r| r.id.as_str()).collect();
    assert_eq!(left, ["new"]);
}

#[test]
fn a_new_routine_goes_to_the_member_picked_in_its_dialog() {
    let mut rt = runtime_with(schedule(&[routine("a")]), DESKTOP);
    tap_settled(&mut rt, "crew-routine-new");
    tap_settled(&mut rt, "crew-routine-who-pick");
    tap_settled(&mut rt, "crew-routine-who-item1");
    let mut s = rt.state;
    set_message(&mut s, "Sort the inbox.");
    s.submit_routine(Then::Close);
    assert_eq!(calls(&s, "crew_routine_save")[0].1["memberId"], "leo");
    answer(&mut s, "crew_routine_save", Ok(json!({ "routine": routine("b") })));
    assert!(calls(&s, "crew_routine_delete").is_empty(), "it took the place of nothing");
}

#[test]
fn a_routine_that_was_turned_on_stays_with_its_member() {
    let mut s = schedule(&[routine("a")]);
    s.edit_routine("a");
    let rt = runtime_with(s, DESKTOP);
    assert!(present(&rt, "crew-routine-dialog"));
    assert!(!present(&rt, "crew-routine-who-pick"));
}

#[test]
fn every_page_draws_on_a_desktop_and_a_phone() {
    let scenes: [(fn(&mut State), &str); 9] = [
        (crew::schedule_scene, "crew-schedule-run-r1"),
        (crew::schedule_scene, "crew-schedule-all-day-emails"),
        (crew::schedule_scene, "crew-schedule-proposal-friday"),
        (crew::schedule_scene, "crew-schedule-switch-chase"),
        (crew::schedule_all_scene, "crew-routine-sweep"),
        (crew::schedule_empty_scene, "crew-schedule-empty"),
        (crew::activity_scene, "crew-activity-open-ask-raka"),
        (crew::activity_needs_you_scene, "crew-activity-ask-raka"),
        (crew::activity_failed_scene, "crew-activity-open-r3"),
    ];
    for size in [DESKTOP, PHONE] {
        for (scene, key) in scenes {
            let mut s = State::default();
            scene(&mut s);
            assert!(present(&runtime_with(s, size), key), "{key} at {size:?}");
        }
    }
}

#[test]
fn a_phone_page_sits_between_the_shells_header_and_its_tab_bar() {
    let scenes: [(fn(&mut State), &str); 2] = [
        (crew::schedule_scene, "crew-schedule-scroll"),
        (crew::activity_scene, "crew-activity-scroll"),
    ];
    for (scene, page) in scenes {
        let mut s = State::default();
        scene(&mut s);
        s.crew.paused_until = Some(crate::ids::now_ms() as u64 + 86_400_000);
        let rt = runtime_with(s, PHONE);
        assert!(!present(&rt, "crew-top"), "{page}: one header, not two");
        let top = |key: &str| {
            rt.elements()
                .iter()
                .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
                .unwrap_or_else(|| panic!("{key} is on screen with {page}"))
                .rect[1]
        };
        let order = ["crew-phone-header", "crew-record-banner", page, "crew-phone-tabs"].map(top);
        assert!(order.is_sorted_by(|a, b| a < b), "{page}: {order:?}");
    }
}

#[test]
fn the_week_says_how_each_row_stands() {
    let mut s = State::default();
    crew::schedule_scene(&mut s);
    let rt = runtime_with(s, DESKTOP);
    for words in [
        "6 routines · 1 paused · 1 failed yesterday",
        "Today",
        "Done",
        "You stopped it",
        "6 times so far",
        "Tomorrow",
        "Daily",
        "Once",
        "Weekly",
        "1st, 15th",
    ] {
        assert!(says(&rt, words), "{words}");
    }
}

#[test]
fn a_segment_shows_its_rows_and_a_member_theirs() {
    let mut s = State::default();
    crew::activity_scene(&mut s);
    let mut rt = runtime_with(s, DESKTOP);
    assert!(says(&rt, "Needs you 1") && says(&rt, "Failed 2"));
    tap(&mut rt, "crew-activity-filter/2");
    assert!(present(&rt, "crew-activity-auto-leo") && !present(&rt, "crew-activity-ask-raka"));
    assert!(says(&rt, "Under your rule Replies to customers"));
    tap(&mut rt, "crew-activity-filter/3");
    tap_settled(&mut rt, "crew-activity-member");
    tap_settled(&mut rt, "crew-activity-whose-item1");
    assert!(present(&rt, "crew-activity-r3") && !present(&rt, "crew-activity-r4"), "Leo's failure, not Bima's");
}

#[test]
fn look_opens_the_chat_and_fix_opens_the_apps() {
    let mut s = State::default();
    crew::activity_scene(&mut s);
    let mut rt = runtime_with(s, DESKTOP);
    tap(&mut rt, "crew-activity-open-ask-raka");
    assert_eq!(rt.state.crew.crew_page, CrewPage::Member { id: "raka".into() });
    assert!(!rt.state.crew_ui.about);
    let mut s = State::default();
    crew::activity_failed_scene(&mut s);
    let mut rt = runtime_with(s, DESKTOP);
    tap(&mut rt, "crew-activity-open-r3");
    assert_eq!(rt.state.crew.crew_page, CrewPage::Member { id: "leo".into() });
    assert_eq!(rt.state.crew_ui.about_tab, crate::crew::about_state::AboutTab::Abilities);
}

/// `page` on a host that never heard of routines.
fn older(page: CrewPage) -> State {
    let mut s = State::default();
    crew::routines_unsupported_scene(&mut s);
    s.open_crew_page(page);
    s
}

#[test]
fn a_host_without_routines_says_so_and_keeps_what_it_has() {
    let rt = runtime_with(older(CrewPage::Schedule), DESKTOP);
    assert!(says(&rt, "Schedule needs a newer Troupe server"));
    assert!(!present(&rt, "crew-routine-ask") && !present(&rt, "crew-schedule-view/0"));

    let mut s = older(CrewPage::Activity);
    s.crew_ui.approvals.apply(&json!({"requests": []})).expect("a ledger");
    let rt = runtime_with(s, DESKTOP);
    assert!(present(&rt, "crew-activity-empty") && present(&rt, "crew-activity-filter/3"));

    let mut s = older(CrewPage::Activity);
    s.crew_ui.approvals.unsupported = true;
    let rt = runtime_with(s, DESKTOP);
    assert!(present(&rt, "crew-activity-unsupported"));
}

#[test]
fn a_host_without_the_ledger_lists_runs_only() {
    let mut s = State::default();
    crew::activity_scene(&mut s);
    s.crew_ui.approvals.requests.clear();
    s.crew_ui.approvals.unsupported = true;
    let rt = runtime_with(s, DESKTOP);
    assert!(present(&rt, "crew-activity-r1"));
    assert!(present(&rt, "crew-activity-filter/1") && !present(&rt, "crew-activity-filter/2"), "All and Failed");
}
