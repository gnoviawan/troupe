//! Schedule and Activity: when they read, who gets a sentence, what the member picker saves, and
//! what each page says on a host that lacks half of it.

use model::crew::CrewPage;
use model::crew_activity::Filter;
use model::crew_routines::Whose;
use rune::TextEdit;
use serde_json::json;

use crate::crew::routine_ask::AskNote;
use crate::crew::routines::{RunsOf, Then};
use crate::sync::CLOSED;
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

/// A filter tab whose accessible name, count included, is `name`.
fn tab_reads(rt: &rune::Runtime<State>, name: &str) -> bool {
    rt.elements().iter().any(|e| !e.exiting && e.role == "tab" && e.label.as_deref() == Some(name))
}

fn asked_member(s: &State) -> Option<&str> {
    s.schedule_ask().map(|to| to.by.id.as_str())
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
    s.ask_someone_else(Whose::Member("mia".into()));
    assert_eq!(asked_member(&s), Some("mia"));
    s.open_crew_page(CrewPage::Schedule);
    assert_eq!(asked_member(&s), Some("mia"), "opening the page it is on changes nothing");
    s.send_ask("mia", model::crew_routines::Whose::Member("mia".into()));
    let sent = &calls(&s, "crew_routine_ask")[0].1;
    assert_eq!(sent, &json!({"memberId": "mia", "text": "Every Friday, send me the sales"}));
    s.ask_someone_else(Whose::Member("leo".into()));
    assert_eq!(asked_member(&s), Some("mia"), "a sentence on its way keeps its member");
}

#[test]
fn schedule_opens_only_the_answer_to_its_sentence() {
    let mut s = schedule(&[]);
    frame(&mut s, &[proposal("idea")]);
    assert!(s.crew_ui.routines.dialog.is_none(), "a member's own idea waits in the list");
    s.crew_ui.routines.ask = TextEdit::new("Every Friday, send me the sales");
    s.ask_someone_else(Whose::Member("mia".into()));
    s.send_ask("mia", model::crew_routines::Whose::Member("mia".into()));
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
    assert_eq!(calls(&s, "crew_routine_delete")[0].1, json!({"routineId": "p", "revision": 4}));
    answer(&mut s, "crew_routine_delete", Ok(json!({})));
    let left: Vec<&str> = s.crew_ui.routines.list.all().iter().map(|r| r.id.as_str()).collect();
    assert_eq!(left, ["new"]);
}

#[test]
fn a_proposal_whose_copy_was_saved_stays_when_the_host_cannot_check_it_first() {
    for (code, message, reads) in [
        ("VALIDATION_ERROR", "malformed routine request: unknown field `revision`, expected `routineId`", 0),
        ("REVISION_CONFLICT", "it is at revision 5", 1),
    ] {
        let mut s = moving();
        s.submit_routine(Then::Close);
        let mut theirs = routine("new");
        theirs["memberId"] = json!("leo");
        answer(&mut s, "crew_routine_save", Ok(json!({ "routine": theirs })));
        answer(&mut s, "crew_routine_delete", Err((code, message)));
        assert_eq!(calls(&s, "crew_routine_delete").len(), 1, "never again without its revision");
        assert!(s.crew_ui.routines.list.get("p").is_some_and(|r| r.proposed), "{code}: the old one stays");
        assert!(s.toasts.visible().iter().any(|t| t.title == "Remove the old one yourself"), "{code}");
        assert_eq!(calls(&s, "crew_routines").len() - opened(), reads, "{code}");
    }
}

/// Leo's copy of "p" is saved, and the link takes the answer to the delete of "p" with it.
fn unanswered_delete() -> (State, serde_json::Value) {
    let mut s = moving();
    s.submit_routine(Then::Close);
    let mut theirs = routine("new");
    theirs["memberId"] = json!("leo");
    answer(&mut s, "crew_routine_save", Ok(json!({ "routine": theirs })));
    answer(&mut s, "crew_routine_delete", Err((CLOSED, "socket closed")));
    assert!(!says_remove_it(&s), "the next list says how it went");
    assert_eq!(calls(&s, "crew_routine_delete").len(), 1, "not before the list is back");
    (s, theirs)
}

fn says_remove_it(s: &State) -> bool {
    s.toasts.visible().iter().any(|t| t.title == "Remove the old one yourself")
}

#[test]
fn an_unanswered_delete_of_a_moved_proposal_is_sent_once_more_if_it_is_still_there() {
    // It landed: nothing is left to delete.
    let (mut s, theirs) = unanswered_delete();
    frame(&mut s, &[theirs]);
    assert_eq!(calls(&s, "crew_routine_delete").len(), 1);

    // It did not: the same command goes out again.
    let (mut s, theirs) = unanswered_delete();
    frame(&mut s, &[proposal("p"), theirs.clone()]);
    frame(&mut s, &[proposal("p"), theirs.clone()]);
    let sent = calls(&s, "crew_routine_delete");
    assert_eq!(sent.len(), 2);
    assert_eq!((&sent[0].1, &sent[0].2), (&sent[1].1, &sent[1].2), "the host runs it once");
    assert_eq!(sent[1].1, json!({"routineId": "p", "revision": 4}));
    answer(&mut s, "crew_routine_delete", Ok(json!({})));
    assert!(s.crew_ui.routines.list.get("p").is_none() && !says_remove_it(&s));

    // Somebody turned it on meanwhile: it stays.
    let (mut s, theirs) = unanswered_delete();
    frame(&mut s, &[routine("p"), theirs]);
    assert_eq!(calls(&s, "crew_routine_delete").len(), 1);
}

#[test]
fn a_delete_that_goes_unanswered_twice_is_left_to_the_user() {
    let (mut s, theirs) = unanswered_delete();
    frame(&mut s, &[proposal("p"), theirs.clone()]);
    answer(&mut s, "crew_routine_delete", Err((CLOSED, "socket closed")));
    let note = s.toasts.visible().iter().find(|t| t.title == "Remove the old one yourself").and_then(|t| t.description.clone());
    let note = note.expect("a note");
    assert!(note.contains("may still be there twice") && !note.contains("Try again"), "{note}");
    frame(&mut s, &[proposal("p"), theirs]);
    assert_eq!(calls(&s, "crew_routine_delete").len(), 2);
}

/// Opening a dialog reads the list once, for its next runs.
fn opened() -> usize {
    calls(&moving(), "crew_routines").len()
}

/// Mia's proposal "p", open here and being given to Leo.
fn moving() -> State {
    let mut s = schedule(&[proposal("p")]);
    s.edit_routine("p");
    s.crew_ui.routines.dialog.as_mut().expect("the dialog").set_whose(Whose::Member("leo".into()));
    s
}

#[test]
fn a_proposal_turned_on_elsewhere_goes_back_to_its_member() {
    let mut s = moving();
    frame(&mut s, &[routine("p")]);
    let draft = s.crew_ui.routines.dialog.as_ref().expect("still open");
    assert_eq!((draft.whose.member(), draft.replaces()), (Some("mia"), None));
    assert!(draft.error.is_some(), "it says why");
    set_message(&mut s, "Sort the inbox.");
    s.submit_routine(Then::Close);
    let payload = &calls(&s, "crew_routine_save")[0].1;
    assert_eq!((&payload["memberId"], &payload["routineId"]), (&json!("mia"), &json!("p")));
    answer(&mut s, "crew_routine_save", Ok(json!({ "routine": routine("p") })));
    assert!(calls(&s, "crew_routine_delete").is_empty());
}

#[test]
fn a_proposal_turned_on_while_its_copy_is_saved_is_kept() {
    for then in [Then::Close, Then::Try] {
        let mut s = moving();
        s.submit_routine(then);
        assert_eq!(calls(&s, "crew_routine_save")[0].1["memberId"], "leo");
        frame(&mut s, &[routine("p")]);
        let mut theirs = routine("new");
        theirs["memberId"] = json!("leo");
        answer(&mut s, "crew_routine_save", Ok(json!({ "routine": theirs })));
        assert!(calls(&s, "crew_routine_delete").is_empty(), "Mia's routine is on: {then:?}");
        assert!(s.crew_ui.routines.list.get("p").is_some() && s.crew_ui.routines.list.get("new").is_some());
        if let Some(draft) = &s.crew_ui.routines.dialog {
            assert_eq!((draft.whose.member(), draft.replaces()), (Some("leo"), None), "the dialog is on the new one");
        }
    }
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
    let scenes: [(fn(&mut State), &str); 14] = [
        (crew::schedule_scene, "crew-schedule-daily-sweep"),
        (crew::schedule_scene, "crew-schedule-daily-prices"),
        (crew::schedule_scene, "crew-schedule-all-day-emails"),
        (crew::schedule_scene, "crew-schedule-proposal-friday"),
        (crew::schedule_scene, "crew-schedule-switch-chase"),
        (crew::schedule_all_scene, "crew-routine-sweep"),
        (crew::schedule_empty_scene, "crew-schedule-empty"),
        (crew::schedule_failed_scene, "crew-schedule-do-r1"),
        (crew::activity_scene, "crew-activity-open-ask-raka"),
        (crew::activity_needs_you_scene, "crew-activity-ask-raka"),
        (crew::activity_failed_scene, "crew-activity-do-r3"),
        (crew::activity_times_scene, "crew-activity-open-e3"),
        (crew::activity_search_scene, "crew-activity-open-r3"),
        (crew::activity_no_match_scene, "crew-activity-show-all"),
    ];
    for size in [DESKTOP, PHONE] {
        for (scene, key) in scenes {
            let mut s = State::default();
            scene(&mut s);
            assert!(present(&runtime_with(s, size), key), "{key} at {size:?}");
        }
    }
}

/// Under the time it made its row uneven with the ones around it.
#[test]
fn on_a_phone_the_button_of_a_failed_run_stands_under_the_words() {
    let mut s = State::default();
    crew::schedule_failed_scene(&mut s);
    let rt = runtime_with(s, PHONE);
    let drawn = rt.elements();
    let name = drawn.iter().find(|e| !e.exiting && e.text.as_deref() == Some("Morning inbox sweep")).expect("its name").rect;
    let fix = drawn.iter().find(|e| !e.exiting && e.key.as_deref() == Some("crew-schedule-do-r1")).expect("its button").rect;
    assert!((fix[0] - name[0]).abs() < 0.5, "{fix:?} starts where {name:?} does");
    assert!(fix[1] >= name[1] + name[3] + 16.0 && fix[3] >= 44.0, "{fix:?} is under both lines of {name:?}");
}

/// The same for a routine that waits for a yes: its "Check it" stood at the right.
#[test]
fn on_a_phone_the_button_of_a_proposal_stands_under_the_words() {
    let mut s = State::default();
    crew::schedule_scene(&mut s);
    let rt = runtime_with(s, PHONE);
    let rect = |key: &str| {
        let found = rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key));
        found.unwrap_or_else(|| panic!("no {key}")).rect
    };
    let (row, look) = (rect("crew-schedule-proposal-friday"), rect("crew-schedule-look-friday"));
    assert!(look[0] - row[0] < 60.0 && look[1] - row[1] >= 44.0, "{look:?} in {row:?}");
    assert!(look[1] + look[3] <= row[1] + row[3] + 0.5, "{look:?} in {row:?}");
}

#[test]
fn a_phone_page_sits_under_the_shells_header_and_the_banner() {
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
        let order = ["crew-phone-header", "crew-record-banner", page].map(top);
        assert!(order.is_sorted_by(|a, b| a < b), "{page}: {order:?}");
        let tab = page.starts_with("crew-schedule");
        assert_eq!(present(&rt, "crew-phone-tabs"), tab, "{page}");
        assert_eq!(present(&rt, "crew-phone-back"), !tab, "{page}");
    }
}

#[test]
fn a_day_reads_on_one_line_with_its_first_row() {
    let mut s = State::default();
    crew::schedule_scene(&mut s);
    let all = runtime_with(s, DESKTOP).elements();
    let day = all.iter().find(|e| e.key.as_deref() == Some("crew-schedule-day-today")).expect("today");
    let middle = |e: &rune::ElementInfo| e.rect[1] + e.rect[3] / 2.0;
    let within = |role: &str| all.iter().filter(|e| e.path.starts_with(&day.path) && e.role == role).map(middle).min_by(f32::total_cmp);
    let (name, row) = (within("heading").expect("its name"), within("button").expect("its first row"));
    assert!((name - row).abs() < 0.5, "{name} beside {row}");
}

#[test]
fn the_week_says_how_each_row_stands() {
    let mut s = State::default();
    crew::schedule_scene(&mut s);
    let rt = runtime_with(s, DESKTOP);
    for words in [
        "7 routines · 1 paused · 1 failed yesterday",
        "Every day",
        "Done today",
        "Stopped by you",
        "3 times today",
        "Raka, every 30 minutes",
        "Today",
        "6 times so far",
        "Once",
        "Weekly",
        "1st, 15th",
    ] {
        assert!(says(&rt, words), "{words}");
    }
    let sweeps = rt.elements().iter().filter(|e| !e.exiting && e.text.as_deref() == Some("Morning inbox sweep")).count();
    assert_eq!(sweeps, 1, "a daily routine is one row and not one a day");
    let drawn = rt.elements();
    let often = drawn.iter().find(|e| !e.exiting && e.key.as_deref() == Some("crew-schedule-daily-prices")).expect("Raka's look");
    let at = drawn.iter().filter(|e| e.path.starts_with(&often.path)).find_map(|e| e.text.clone());
    assert_eq!(at.as_deref(), Some("All day"), "the next of its many times would stand out of order");
}

/// The form makes no such time, but the schedule can hold one.
#[test]
fn a_few_set_times_a_day_show_the_next_one() {
    let (now, hour) = (crate::ids::now_ms() as i64, 3_600_000);
    let mut few = routine("a");
    few["when"]["expr"] = json!("0 8,12,16 * * *");
    few["upcoming"] = json!([now + hour, now + 5 * hour, now + 9 * hour]);
    let mut s = schedule(&[few]);
    s.crew_ui.routines.fill(RunsOf::Week, &json!({"runs": []}));
    let rt = runtime_with(s, DESKTOP);
    let row = rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some("crew-schedule-daily-a"));
    let label = row.and_then(|e| e.label).expect("a row with a name");
    assert!(label.starts_with("Every day, next at ") && !says(&rt, "All day"), "{label}");
}

#[test]
fn a_failed_daily_routine_says_so_and_can_be_put_right() {
    let mut s = State::default();
    crew::schedule_failed_scene(&mut s);
    let mut rt = runtime_with(s, DESKTOP);
    assert!(says(&rt, "Failed today") && says(&rt, "4 times today, 1 failed"));
    let ends = |key: &str| {
        let drawn = rt.elements();
        let row = drawn.iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key}"));
        let inside = drawn.iter().filter(|e| e.path.starts_with(&row.path) && e.text.is_some());
        inside.map(|e| e.rect[0] + e.rect[2]).fold(0.0, f32::max)
    };
    let (failed, often) = (ends("crew-schedule-daily-sweep"), ends("crew-schedule-daily-prices"));
    assert!((failed - often).abs() < 0.5, "the state of a row with a button ends at {failed}, the others at {often}");
    tap(&mut rt, "crew-schedule-do-r1");
    assert_eq!(rt.state.crew.crew_page, CrewPage::Member { id: "leo".into() });
    assert_eq!(rt.state.crew_ui.about_tab, crate::crew::about_state::AboutTab::Abilities);
}

#[test]
fn a_phones_row_says_when_under_its_name() {
    let mut s = State::default();
    crew::schedule_scene(&mut s);
    let rt = runtime_with(s, PHONE);
    // A device whose zone is unknown adds the routine's own behind the time.
    let begins = |words: &str| {
        rt.elements().iter().any(|e| !e.exiting && e.text.as_deref().is_some_and(|text| text.starts_with(words)))
    };
    for words in ["Leo, every day at 08:00", "Raka, once at 10:00", "Bima, Mondays at 08:00", "Raka, every 30 minutes"] {
        assert!(begins(words), "{words}");
    }
    assert!(!says(&rt, "Weekly"), "a later day has nothing at the right");
}

#[test]
fn an_empty_schedule_offers_sentences_that_fill_the_box() {
    let mut s = State::default();
    crew::schedule_empty_scene(&mut s);
    let mut rt = runtime_with(s, PHONE);
    assert!(says(&rt, "Your crew can work on a clock.") && !present(&rt, "crew-schedule-view/0"));
    tap(&mut rt, "crew-schedule-example-1");
    assert_eq!(rt.state.crew_ui.routines.ask.text, "Every Monday at 09:00, list the invoices that are late");
}

#[test]
fn the_foot_of_the_box_picks_who_sets_it_up() {
    let mut s = State::default();
    crew::schedule_empty_scene(&mut s);
    let mut rt = runtime_with(s, DESKTOP);
    assert!(says(&rt, "Leo sets it up and shows it to you first"));
    tap_settled(&mut rt, "crew-schedule-ask-member");
    tap_settled(&mut rt, "crew-schedule-whom-item1");
    assert!(says(&rt, "Raka sets it up and shows it to you first"));
}

/// "Use a form" fell to a line of its own at the left, which made the foot look broken.
#[test]
fn the_foot_of_a_phones_box_is_one_line() {
    let mut whole = Vec::new();
    for width in [390.0, 320.0] {
        let mut s = State::default();
        crew::schedule_scene(&mut s);
        let rt = runtime_with(s, (width, 844.0));
        let rect = |key: &str| {
            let found = rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key));
            found.unwrap_or_else(|| panic!("no {key} at {width}")).rect
        };
        let (whom, form, foot) = (rect("crew-schedule-ask-member"), rect("crew-routine-new"), rect("crew-routine-ask-box"));
        assert!((whom[1] - form[1]).abs() < 0.5 && whom[3] >= 44.0 && form[3] >= 44.0, "{whom:?} beside {form:?} at {width}");
        assert!(whom[0] + whom[2] <= form[0], "{whom:?} beside {form:?} at {width}");
        assert!((foot[0] + foot[2] - 8.0 - form[0] - form[2]).abs() < 1.5, "{form:?} at the right of {foot:?} at {width}");
        let wide = |words: &str| {
            let found = rt.elements().into_iter().find(|e| !e.exiting && e.text.as_deref() == Some(words));
            found.unwrap_or_else(|| panic!("no {words} at {width}")).rect[2]
        };
        whole.push(wide("Leo sets it up"));
    }
    assert!((whole[0] - whole[1]).abs() < 0.5, "a small phone cuts nothing of it: {whole:?}");
}

/// "Dimas sets it up" lost its end on a small phone, where only names of six letters stood alone.
#[test]
fn a_phones_foot_cuts_nothing_of_who_sets_it_up() {
    for name in ["Leo", "Dimas", "Wawan"] {
        for width in [320.0, 340.0, 359.0, 360.0, 375.0, 390.0, 430.0] {
            let mut s = State::default();
            crew::schedule_scene(&mut s);
            let id = s.schedule_ask().expect("somebody sets it up").by.id.clone();
            s.crew.members.iter_mut().find(|m| m.id == id).expect("the teammate").name = name.to_owned();
            let rt = runtime_with(s, (width, 844.0));
            let all: Vec<_> = rt.elements().into_iter().filter(|e| !e.exiting).collect();
            let whom = all.iter().find(|e| e.key.as_deref() == Some("crew-schedule-ask-member")).expect("who sets it up");
            let said = |e: &&rune::ElementInfo| e.path.starts_with(&whom.path) && e.text.as_deref().is_some_and(|text| text.starts_with(name));
            let said = all.iter().find(said).unwrap_or_else(|| panic!("no {name} at {width}"));
            let words = said.text.as_deref().expect("the words");
            let needs = rune::text::advance(words, ui::type_::sans(15.0, 400.0, 18.0));
            assert!(said.rect[2] >= needs - 0.5, "{words:?} is {} wide at {width} and needs {needs}", said.rect[2]);
            let sentence = format!("{name} sets it up");
            if width == 320.0 {
                assert_eq!(words, if name == "Leo" { sentence.as_str() } else { name });
            } else if width >= 360.0 {
                assert_eq!(words, sentence, "at {width}");
            }
        }
    }
}

/// Beside "All day" and "6 times so far" half of what it looks for was cut.
#[test]
fn a_phones_row_says_all_an_app_routine_looks_for() {
    let mut s = State::default();
    crew::schedule_scene(&mut s);
    let rt = runtime_with(s, PHONE);
    let all: Vec<_> = rt.elements().into_iter().filter(|e| !e.exiting).collect();
    let row = all.iter().find(|e| e.key.as_deref() == Some("crew-schedule-all-day-emails")).expect("Leo's routine");
    let of = |begins: &str| {
        let words = |e: &&rune::ElementInfo| e.path.starts_with(&row.path) && e.text.as_deref().is_some_and(|text| text.starts_with(begins));
        all.iter().find(words).unwrap_or_else(|| panic!("no {begins}")).rect
    };
    let (who, at, how) = (of("Leo, new in Gmail"), of("All day"), of("6 times so far"));
    assert!(who[1] + who[3] <= at[1] && (at[1] - how[1]).abs() < 1.0, "{who:?} over {at:?} and {how:?}");
    assert!(who[3] < 60.0, "the whole width makes it short: {who:?}");
}

#[test]
fn a_segment_shows_its_rows_and_a_member_theirs() {
    let mut s = State::default();
    crew::activity_scene(&mut s);
    let mut rt = runtime_with(s, DESKTOP);
    assert!(tab_reads(&rt, "Needs you 1") && tab_reads(&rt, "Failed 2"));
    tap(&mut rt, "crew-activity-filter/2");
    assert!(present(&rt, "crew-activity-auto-leo") && !present(&rt, "crew-activity-ask-raka"));
    assert!(says(&rt, "Under your rule “Replies to customers”"));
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
    tap(&mut rt, "crew-activity-do-r3");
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
    assert!(says(&rt, "Your computer has an older Troupe") && says(&rt, "Check again"));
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

/// `n` of today's runs, a second apart and newest first.
fn many_runs(n: i64, status: &str) -> serde_json::Value {
    let now = crate::ids::now_ms() as i64;
    let runs: Vec<_> = (0..n)
        .map(|i| {
            json!({
                "runId": format!("m{i}"), "routineId": "gone", "memberId": "leo", "routineName": "Sweep",
                "status": status, "scheduledFor": now - i * 1000, "startedAt": now - i * 1000,
                "finishedAt": now - i * 1000,
            })
        })
        .collect();
    json!({ "runs": runs })
}

#[test]
fn a_cut_list_of_runs_says_so_and_claims_nothing_it_cannot_know() {
    let page = |scene: fn(&mut State), n: i64, status: &str| {
        let mut s = State::default();
        scene(&mut s);
        s.crew_ui.routines.fill(RunsOf::Week, &many_runs(n, status));
        s
    };
    let cut = "Shows the last 100 routine runs.";
    let rt = runtime_with(page(crew::schedule_scene, 100, "succeeded"), DESKTOP);
    assert!(says(&rt, cut) && says(&rt, "None in the last 100 runs") && !says(&rt, "Nothing yet"));
    let rt = runtime_with(page(crew::schedule_scene, 99, "succeeded"), DESKTOP);
    assert!(!says(&rt, cut) && says(&rt, "Nothing yet"));

    let rt = runtime_with(page(crew::activity_failed_scene, 100, "succeeded"), DESKTOP);
    assert!(says(&rt, cut) && says(&rt, "Nothing failed in the latest routine runs."));
    let rt = runtime_with(page(crew::activity_failed_scene, 100, "failed"), DESKTOP);
    assert!(tab_reads(&rt, "Failed 100+") && says(&rt, "100+"));
    let rt = runtime_with(page(crew::activity_failed_scene, 99, "succeeded"), DESKTOP);
    assert!(!says(&rt, cut) && says(&rt, "Nothing failed in the last 7 days."));
}

/// Activity with `n` answered requests that name `member`.
fn answered(n: u64, member: Option<&str>) -> State {
    let mut s = State::default();
    crew::activity_scene(&mut s);
    let now = crate::ids::now_ms() as u64;
    let requests: Vec<_> = (0..n)
        .map(|i| {
            json!({
                "requestId": format!("q{i}"), "sessionId": "code-chat", "memberId": member, "title": "Send it",
                "createdAt": now - i, "resolvedAt": now - i, "state": "answered",
            })
        })
        .collect();
    s.crew_ui.approvals.apply(&json!({ "requests": requests })).expect("a ledger");
    s
}

#[test]
fn a_cut_list_of_requests_says_so_and_does_not_say_nothing_was_sent() {
    for (n, words, line) in [
        (50, "Nothing was done without asking in the latest requests.", true),
        (49, "Nothing was done without asking in the last 7 days.", false),
    ] {
        let mut s = answered(n, Some("leo"));
        s.crew_ui.feeds.filter = Filter::Sent;
        let rt = runtime_with(s, DESKTOP);
        assert!(says(&rt, words), "{n}");
        assert_eq!(present(&rt, "crew-activity-requests-cut"), line, "{n}");
    }
}

#[test]
fn activity_leaves_out_code_chats_and_names_a_past_teammate() {
    let rt = runtime_with(answered(1, None), DESKTOP);
    assert!(!present(&rt, "crew-activity-q0"));
    let rt = runtime_with(answered(1, Some("left")), DESKTOP);
    assert!(says(&rt, "You didn't allow a past teammate to send it"));
}

#[test]
fn a_row_names_only_a_rule_that_was_there_first() {
    let mut s = State::default();
    crew::activity_scene(&mut s);
    s.crew_ui.approvals.saved_rules[0].created_at = Some(u64::MAX);
    let rt = runtime_with(s, DESKTOP);
    assert!(says(&rt, "Without asking") && !says(&rt, "Under your rule “Replies to customers”"));
}

/// The box grew by a row when "Open chat" came, and the whole week under it moved.
#[test]
fn on_a_phone_a_sent_sentence_moves_nothing_under_the_box() {
    const STAYS: [&str; 4] = ["crew-routine-ask-box", "crew-schedule-ask-member", "crew-routine-new", "crew-schedule-all-day-emails"];
    for name in ["Leo", "Dimas"] {
        for size in [(390.0, 1200.0), (320.0, 1200.0)] {
            let mut s = State::default();
            crew::schedule_scene(&mut s);
            s.session.status = client::link::Status::Live;
            let id = s.schedule_ask().expect("somebody sets it up").by.id.clone();
            s.crew.members.iter_mut().find(|m| m.id == id).expect("the teammate").name = name.to_owned();
            let whose = Whose::Member(id.clone());
            // What the picker says from when it is sent: only the name.
            s.ask_someone_else(whose.clone());
            let mut rt = runtime_with(s, size);
            let at = |rt: &rune::Runtime<State>| STAYS.map(|key| rt.presented(key).unwrap_or_else(|| panic!("no {key}")).0);
            let height = |rt: &rune::Runtime<State>| at(rt).map(|rect| (rect[1], rect[3]));
            let before = height(&rt);
            let form = at(&rt)[2];
            let update = |rt: &mut rune::Runtime<State>, change: &dyn Fn(&mut State)| {
                rt.update_if(|s, _| {
                    change(s);
                    true
                });
                rt.settle_all();
                rt.frame(0.1);
            };
            update(&mut rt, &|s| {
                s.crew_ui.routines.ask = TextEdit::new("Every Friday, send me the sales");
                s.send_ask(&id, whose.clone());
            });
            assert!(says(&rt, "Sending…"));
            assert_eq!((height(&rt), at(&rt)[2]), (before, form), "{name} at {size:?}: it is on its way");
            update(&mut rt, &|s| answer(s, "crew_routine_ask", Err(("CREW_MEMBER_BUSY", "busy"))));
            assert!(says(&rt, &format!("{name} is busy.")));
            if size.0 > 360.0 || name == "Leo" {
                assert_eq!((height(&rt), at(&rt)[2]), (before, form), "{name} at {size:?}: a short reason has room");
            }
            update(&mut rt, &|s| {
                s.send_ask(&id, whose.clone());
                answer(s, "crew_routine_ask", Ok(json!({"chatId": "crew-x"})));
            });
            assert!(says(&rt, "Sent.") && says(&rt, "Open chat"));
            assert_eq!((height(&rt), at(&rt)[2]), (before, form), "{name} at {size:?}: it is sent");
            let all: Vec<_> = rt.elements().into_iter().filter(|e| !e.exiting).collect();
            for words in ["Sent.", "Open chat"].into_iter().chain((size.0 > 360.0).then_some(name)) {
                let shown = all.iter().find(|e| e.text.as_deref() == Some(words) && e.rect[1] >= before[0].0 && e.rect[1] < before[0].0 + before[0].1);
                let weight = if words == "Open chat" { 500.0 } else { 400.0 };
                let needs = rune::text::advance(words, ui::type_::sans(15.0, weight, 18.0));
                let wide = shown.unwrap_or_else(|| panic!("no {words}")).rect[2];
                assert!(wide >= needs - 0.5, "{words} is {wide} wide of {needs} at {size:?}");
            }
        }
    }
}

/// A reason that has no room beside the picker stands under it, whole.
#[test]
fn on_a_phone_a_long_reason_stands_under_the_foot() {
    let mut s = State::default();
    crew::schedule_scene(&mut s);
    let why = "The connection dropped before this finished. Try again.";
    s.crew_ui.routines.ask_note = Some(AskNote::Failed(why.into()));
    let rt = runtime_with(s, PHONE);
    let note = rt.presented("crew-routine-ask-note").expect("the reason").0;
    let form = rt.presented("crew-routine-new").expect("the form").0;
    assert!(note[1] >= form[1] + form[3] - 0.5 && note[2] > 300.0, "{note:?} under {form:?}");
}
