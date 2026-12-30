//! Routines against the host: the lazy watch, what each control sends, and what the screen
//! says after each answer.

use client::ws::{Command, Output};
use model::crew_routines::{Missed, Status};
use rune::TextEdit;
use serde_json::{Value, json};
use troupe_protocol::ws::{WsError, WsWatchName};

use crate::crew::about_state::AboutTab;
use crate::crew::routine_draft::{Draft, Field};
use crate::crew::routine_ask::AskNote;
use crate::crew::routines::{RunsOf, Then};
use crate::sync::CLOSED;
use crate::tests::{present, runtime_with, tap, tap_settled};
use crate::{State, crew};

const DESKTOP: (f32, f32) = (1440.0, 900.0);
const PHONE: (f32, f32) = (390.0, 844.0);

pub(crate) fn routine(id: &str) -> Value {
    json!({
        "id": id, "memberId": "mia", "name": "Morning sweep", "message": "Sort the new emails.",
        "when": {"kind": "cron", "expr": "0 8 * * *", "timezone": crate::chat_strips::user_timezone()},
        "whenLabel": "raw", "missed": "run_once", "enabled": true, "armed": true, "proposed": false,
        "revision": 4, "approvedRevision": 4, "upcoming": [], "consecutiveErrors": 0, "unseenFailures": 0,
        "createdAt": 1, "updatedAt": 1,
    })
}

/// A one-time routine whose moment has passed: the host turned it off when that came.
fn past(mut routine: Value) -> Value {
    routine["when"] = json!({"kind": "at", "at": 1});
    routine["enabled"] = json!(false);
    routine["armed"] = json!(false);
    routine
}

/// The host's answer when one like that is turned on.
const PASSED: (&str, &str) = ("VALIDATION_ERROR", "the time of this routine has passed; pick a new time");

pub(crate) fn proposal(id: &str) -> Value {
    let mut out = routine(id);
    out["proposed"] = json!(true);
    out["armed"] = json!(false);
    out.as_object_mut().expect("a routine").remove("approvedRevision");
    out
}

/// Mia's Routines tab on a live link.
fn tab() -> State {
    let mut s = State::default();
    crew::about_scene(&mut s);
    s.session.status = client::link::Status::Live;
    s.select_about_tab(AboutTab::Routines);
    s.crew_routines_tick();
    s
}

pub(crate) fn frame(s: &mut State, routines: &[Value]) {
    s.apply(Output::WatchDelta {
        watch: WsWatchName::Crew,
        scope: "routines".into(),
        delta: json!({ "routines": routines }),
    });
}

pub(crate) fn with(routines: &[Value]) -> State {
    let mut s = tab();
    frame(&mut s, routines);
    s.crew_routines_tick();
    s
}

/// `(call, payload, command id)` of every request of one kind.
pub(crate) fn calls(s: &State, want: &str) -> Vec<(u64, Value, Option<String>)> {
    s.session
        .sync
        .sent
        .iter()
        .filter_map(|c| match c {
            Command::RawCall { call, kind, payload, command_id, .. } if kind == want => {
                Some((*call, payload.clone(), command_id.clone()))
            }
            _ => None,
        })
        .collect()
}

pub(crate) fn answer(s: &mut State, kind: &str, result: Result<Value, (&str, &str)>) {
    let call = calls(s, kind).last().expect("a request on the wire").0;
    let result = result.map(Some).map_err(|(code, message)| WsError {
        code: code.into(),
        message: message.into(),
        details: None,
    });
    s.apply(Output::Reply { call, result });
}

pub(crate) fn watches(s: &State) -> usize {
    s.session
        .sync
        .sent
        .iter()
        .filter(|c| matches!(c, Command::Watch { watch: WsWatchName::Crew, scope } if scope == "routines"))
        .count()
}

pub(crate) fn set_message(s: &mut State, words: &str) {
    s.crew_ui.routines.dialog.as_mut().expect("the dialog").message = TextEdit::new(words);
}

pub(crate) fn dialog(s: &State) -> &Draft {
    s.crew_ui.routines.dialog.as_ref().expect("the dialog")
}

#[test]
fn routines_are_watched_once_and_only_when_a_page_shows_them() {
    let mut s = State::default();
    crew::simple_scene(&mut s);
    s.session.status = client::link::Status::Live;
    s.crew_routines_tick();
    assert_eq!(watches(&s), 0, "nothing is on screen yet");
    s.open_crew_about("mia");
    s.crew_routines_tick();
    s.crew_routines_tick();
    assert_eq!(watches(&s), 1);
}

#[test]
fn a_routines_frame_leaves_the_crew_alone() {
    let s = with(&[routine("a")]);
    assert_eq!(s.crew.members.len(), 2);
    assert_eq!(s.crew_ui.routines.list.count("mia"), Some(1));
    assert_eq!(calls(&s, "crew_routine_runs").len(), 1, "the tab reads its runs once");
}

#[test]
fn every_frame_reads_the_open_runs_again() {
    let mut s = with(&[routine("a")]);
    answer(&mut s, "crew_routine_runs", Ok(json!({"runs": []})));
    s.crew_routines_tick();
    assert_eq!(calls(&s, "crew_routine_runs").len(), 1);
    // A run that starts changes nothing in the list itself.
    frame(&mut s, &[routine("a")]);
    s.crew_routines_tick();
    assert_eq!(calls(&s, "crew_routine_runs").len(), 2);
}

#[test]
fn a_late_approval_asks_for_a_new_time_and_saves_it() {
    let mut s = with(&[past(proposal("p"))]);
    s.open_routine("p");
    s.submit_routine(Then::Close);
    answer(&mut s, "crew_routine_approve", Err(PASSED));
    let soon = crate::ids::now_ms() as i64 + 3_600_000;
    let draft = s.crew_ui.routines.dialog.as_mut().expect("the dialog stays");
    let (field, why) = draft.error.clone().expect("a reason");
    assert_eq!((field, why.as_str()), (Field::When, "The time for this routine has passed. Pick a new time."));
    assert!(draft.when_open, "the picker is ready");
    draft.when.at = soon;
    s.submit_routine(Then::Close);
    let payload = &calls(&s, "crew_routine_save")[0].1;
    assert_eq!(payload["when"], json!({"kind": "at", "at": soon}));
    assert_eq!(payload["baseRevision"], 4);
    assert_eq!(payload["enabled"], true);
}

#[test]
fn a_routine_whose_moment_passed_reads_as_off_and_turns_on_at_a_new_time() {
    let mut s = with(&[past(routine("a"))]);
    assert!(!s.crew_ui.routines.switch_on(s.crew_ui.routines.list.get("a").expect("a")));
    s.set_routine_enabled("a", true);
    answer(&mut s, "crew_routine_approve", Err(PASSED));
    let draft = s.crew_ui.routines.dialog.as_ref().expect("the dialog opened");
    assert!(draft.turns_on && draft.when_open);
    assert!(matches!(draft.error, Some((Field::When, _))));
}

#[test]
fn a_failed_one_time_routine_says_why_and_looking_at_it_clears_the_mark() {
    let mut failed = past(routine("a"));
    failed["lastRun"] = json!({"runId": "r1", "status": "failed", "finishedAt": 2});
    failed["unseenFailures"] = json!(1);
    let mut s = with(&[failed]);
    s.open_routine("a");
    s.crew_routines_tick();
    assert!(calls(&s, "crew_routine_seen").is_empty(), "nothing is on screen yet");
    let run = json!({
        "runId": "r1", "routineId": "a", "memberId": "mia", "routineName": "Morning sweep", "trigger": "scheduled",
        "scheduledFor": 1, "startedAt": 1, "finishedAt": 2, "status": "failed", "stopReason": "member_busy",
    });
    answer(&mut s, "crew_routine_runs", Ok(json!({ "runs": [run] })));
    s.crew_routines_tick();
    s.crew_routines_tick();
    let seen = calls(&s, "crew_routine_seen");
    assert_eq!(seen.len(), 1, "one look, one request");
    assert_eq!(seen[0].1, json!({"routineId": "a"}));
    assert!(seen[0].2.is_some());
    answer(&mut s, "crew_routine_seen", Ok(json!({"routine": past(routine("a"))})));
    assert_eq!(s.crew_ui.routines.list.get("a").map(|r| r.unseen_failures), Some(0));
    let mut again = past(routine("a"));
    again["lastRun"] = json!({"runId": "r1", "status": "failed", "finishedAt": 2});
    frame(&mut s, &[again]);
    let rt = runtime_with(s, DESKTOP);
    let said = "Mia was busy when it was due. It won't run again until you pick a new time.";
    assert!(rt.elements().iter().any(|e| e.text.as_deref() == Some(said)));
    assert!(present(&rt, "crew-routine-panel-new-time"));
    let says = |words: &str| rt.elements().iter().any(|e| e.text.as_deref().is_some_and(|t| t.contains(words)));
    assert!(says("· Failed") && !says("· Paused"), "the row says how it went");
}

#[test]
fn a_new_time_for_a_routine_the_host_turned_off_turns_it_on() {
    let mut s = with(&[past(routine("a"))]);
    assert!(s.pick_new_time("a"));
    // A frame about the same routine does not turn the button back into Save.
    frame(&mut s, &[past(routine("a"))]);
    assert!(dialog(&s).turns_on && dialog(&s).off());
    let soon = crate::ids::now_ms() as i64 + 3_600_000;
    s.crew_ui.routines.dialog.as_mut().expect("the dialog").when.at = soon;
    s.submit_routine(Then::Close);
    let payload = &calls(&s, "crew_routine_save")[0].1;
    assert_eq!((&payload["when"]["at"], &payload["enabled"]), (&json!(soon), &json!(true)));
}

#[test]
fn saving_a_routine_the_host_turned_off_leaves_it_off_and_says_so() {
    let mut s = with(&[past(routine("a"))]);
    s.edit_routine("a");
    let soon = crate::ids::now_ms() as i64 + 3_600_000;
    s.crew_ui.routines.dialog.as_mut().expect("the dialog").when.at = soon;
    s.submit_routine(Then::Close);
    let payload = &calls(&s, "crew_routine_save")[0].1;
    assert_eq!(payload["when"]["at"], soon);
    assert!(payload.get("enabled").is_none(), "only Save was pressed");
    let rt = runtime_with(s, DESKTOP);
    let said = "This routine is off. Saving doesn't turn it on.";
    assert!(rt.elements().iter().any(|e| e.text.as_deref() == Some(said)));
}

#[test]
fn an_edited_proposal_that_was_tried_reads_as_off_until_it_is_turned_on() {
    let mut s = with(&[proposal("p")]);
    s.open_routine("p");
    assert!(!dialog(&s).off(), "a proposal says it is one");
    set_message(&mut s, "Sort the inbox, then stop.");
    s.submit_routine(Then::Try);
    assert!(calls(&s, "crew_routine_save")[0].1.get("enabled").is_none());
    let mut saved = routine("p");
    saved["revision"] = json!(5);
    saved["message"] = json!("Sort the inbox, then stop.");
    saved["enabled"] = json!(false);
    saved["armed"] = json!(false);
    answer(&mut s, "crew_routine_save", Ok(json!({ "routine": saved })));
    answer(&mut s, "crew_routine_run_now", Ok(json!({"run": {}})));
    s.submit_routine(Then::Close);
    let approve = calls(&s, "crew_routine_approve").pop().expect("an approval").1;
    assert_eq!(approve, json!({"routineId": "p", "revision": 5, "enabled": true}));
    let rt = runtime_with(s, DESKTOP);
    let said = "This routine is off until you turn it on.";
    assert!(rt.elements().iter().any(|e| e.text.as_deref() == Some(said)));
}

#[test]
fn a_running_run_opens_its_chat() {
    let mut s = State::default();
    crew::panel_scene(&mut s);
    let mut rt = runtime_with(s, DESKTOP);
    rt.settle_all();
    rt.frame(0.048);
    tap(&mut rt, "crew-routine-panel-open");
    assert!(rt.state.crew_ui.routines.panel.is_none());
    assert!(!rt.state.crew_ui.about, "the chat, not the About page");
    assert_eq!(rt.state.crew.crew_page, model::crew::CrewPage::Member { id: "mia".into() });
}

#[test]
fn an_older_host_shows_what_is_missing_instead_of_the_controls() {
    let mut s = tab();
    s.apply(Output::WatchRefused {
        watch: WsWatchName::Crew,
        scope: "routines".into(),
        error: WsError {
            code: "unsupported".into(),
            message: "watch `crew` has no scope `routines`".into(),
            details: None,
        },
    });
    assert!(s.crew.unavailable.is_none(), "the crew itself still works");
    answer(&mut s, "crew_routines", Err(("not_implemented", "`crew_routines` is not implemented by this server")));
    assert_eq!(s.crew_ui.routines.list.status, Status::Unsupported);
    let mut rt = runtime_with(s, DESKTOP);
    assert!(present(&rt, "crew-routines-unsupported"));
    assert!(!present(&rt, "crew-routine-new"));
    let before = watches(&rt.state);
    tap(&mut rt, "crew-routines-retry");
    assert_eq!(watches(&rt.state), before + 1, "an updated host is asked again");
}

#[test]
fn a_watch_refused_for_long_says_so_until_the_routines_come() {
    let mut s = tab();
    let refused = |code: &str| WsError { code: code.into(), message: "no".into(), details: None };
    s.crew_routines_refused(&refused("rate_limited"));
    assert_eq!(s.crew_ui.routines.list.status, Status::Loading, "it only has to wait");
    assert!(calls(&s, "crew_routines").is_empty());
    let failed = Status::Error("The routines could not be read.".into());
    for asked in 1..=6 {
        s.crew_routines_refused(&refused("CREW_ROUTINES_FAILED"));
        assert_eq!(calls(&s, "crew_routines").len(), asked, "one read for each refusal");
        assert!(asked == 1 || s.crew_ui.routines.list.status == failed, "no flicker while it is read");
        answer(&mut s, "crew_routines", Err(("CREW_ROUTINES_FAILED", "The routines could not be read.")));
        assert_eq!(s.crew_ui.routines.list.status, failed);
    }
    assert_eq!(watches(&s), 1, "the client asks again, not the page");
    frame(&mut s, &[routine("a")]);
    assert_eq!(s.crew_ui.routines.list.status, Status::Ready);
    let rt = runtime_with(s, DESKTOP);
    assert!(present(&rt, "crew-routine-a") && !present(&rt, "crew-routines-retry"));
}

#[test]
fn a_routine_set_up_by_hand_is_saved_whole_and_turned_on() {
    let mut rt = runtime_with(with(&[]), DESKTOP);
    tap_settled(&mut rt, "crew-routine-new");
    assert!(present(&rt, "crew-routine-dialog"));
    tap(&mut rt, "crew-routine-save");
    assert!(calls(&rt.state, "crew_routine_save").is_empty(), "nothing to do yet");
    set_message(&mut rt.state, "Sort the inbox.");
    rt.state.submit_routine(Then::Close);
    let sent = calls(&rt.state, "crew_routine_save");
    assert_eq!(sent.len(), 1);
    let payload = &sent[0].1;
    assert_eq!(payload["memberId"], "mia");
    assert_eq!(payload["name"], "Sort the inbox");
    assert_eq!(payload["when"]["expr"], "0 8 * * *");
    assert_eq!(payload["missed"], "run_once");
    assert_eq!(payload["enabled"], true);
    assert!(payload.get("routineId").is_none() && payload.get("baseRevision").is_none());
    answer(&mut rt.state, "crew_routine_save", Ok(json!({"routine": routine("new")})));
    assert!(rt.state.crew_ui.routines.dialog.is_none());
    assert!(rt.state.crew_ui.routines.list.get("new").is_some());
}

#[test]
fn trying_a_new_routine_saves_it_off_then_runs_it() {
    let mut s = with(&[]);
    s.new_routine("mia");
    set_message(&mut s, "Sort the inbox.");
    s.submit_routine(Then::Try);
    assert_eq!(calls(&s, "crew_routine_save")[0].1["enabled"], false);
    let mut saved = routine("new");
    saved["enabled"] = json!(false);
    answer(&mut s, "crew_routine_save", Ok(json!({ "routine": saved })));
    assert_eq!(calls(&s, "crew_routine_run_now")[0].1, json!({"routineId": "new", "revision": 4}));
    assert!(!dialog(&s).tried, "the host has not started it yet");
    answer(&mut s, "crew_routine_run_now", Ok(json!({"run": {}})));
    assert!(dialog(&s).tried, "the dialog stays");
    s.submit_routine(Then::Close);
    assert_eq!(calls(&s, "crew_routine_approve")[0].1, json!({"routineId": "new", "revision": 4, "enabled": true}));
    assert!(calls(&s, "crew_routine_set_enabled").is_empty());
}

#[test]
fn a_device_that_may_not_change_routines_is_told_in_a_whole_sentence() {
    let mut s = with(&[]);
    s.crew_ui.routines.ask = TextEdit::new("Every Friday, send me the sales");
    s.send_ask("mia", model::crew_routines::Whose::Member("mia".into()));
    answer(&mut s, "crew_routine_ask", Err(("forbidden", "no")));
    assert_eq!(s.crew_ui.routines.ask_note, Some(AskNote::Failed("This device can't change routines.".into())));
}

#[test]
fn a_run_the_host_refuses_never_reads_as_running() {
    let mut s = with(&[routine("a")]);
    s.edit_routine("a");
    s.submit_routine(Then::Try);
    answer(&mut s, "crew_routine_run_now", Err(("CREW_CHAT_FAILED", "no")));
    assert!(!dialog(&s).tried && dialog(&s).saving.is_none());
    assert!(matches!(&dialog(&s).error, Some((Field::Form, why)) if why.starts_with("It didn't start.")));
}

#[test]
fn text_put_back_after_a_conflict_is_an_edit_of_the_newer_version() {
    let mut s = with(&[proposal("p")]);
    s.open_routine("p");
    set_message(&mut s, "My words.");
    s.submit_routine(Then::Close);
    answer(&mut s, "crew_routine_save", Err(("REVISION_CONFLICT", "stale")));
    let mut newer = proposal("p");
    newer["revision"] = json!(5);
    newer["message"] = json!("Their words.");
    answer(&mut s, "crew_routines", Ok(json!({ "routines": [newer] })));
    // What the dialog first opened with, which the host no longer has.
    set_message(&mut s, "Sort the new emails.");
    s.submit_routine(Then::Close);
    assert!(calls(&s, "crew_routine_approve").is_empty(), "revision 5 says something else");
    let last = calls(&s, "crew_routine_save").pop().expect("a second save").1;
    assert_eq!(last["message"], "Sort the new emails.");
    assert_eq!((&last["baseRevision"], &last["enabled"]), (&json!(5), &json!(true)));
}

#[test]
fn a_change_after_a_try_is_shown_before_it_can_be_turned_on() {
    let mut s = with(&[proposal("p")]);
    s.open_routine("p");
    s.submit_routine(Then::Try);
    let mut off = routine("p");
    off["enabled"] = json!(false);
    off["armed"] = json!(false);
    off["revision"] = json!(5);
    answer(&mut s, "crew_routine_save", Ok(json!({ "routine": off })));
    answer(&mut s, "crew_routine_run_now", Ok(json!({"run": {}})));
    // The frame with revision 6 has not arrived: the host refuses the revision on screen.
    s.submit_routine(Then::Close);
    let approve = calls(&s, "crew_routine_approve").pop().expect("an approval").1;
    assert_eq!(approve, json!({"routineId": "p", "revision": 5, "enabled": true}));
    answer(&mut s, "crew_routine_approve", Err(("REVISION_CONFLICT", "stale")));
    let mut newer = off;
    newer["revision"] = json!(6);
    newer["message"] = json!("Their words.");
    answer(&mut s, "crew_routines", Ok(json!({ "routines": [newer] })));
    assert_eq!(dialog(&s).message.text, "Their words.");
    assert!(dialog(&s).error.is_some(), "the text does not change in silence");
    s.submit_routine(Then::Close);
    let approve = calls(&s, "crew_routine_approve").pop().expect("an approval").1;
    assert_eq!(approve["revision"], 6);
}

#[test]
fn trying_a_proposal_never_says_off_to_the_host() {
    let mut s = with(&[proposal("p")]);
    s.open_routine("p");
    s.submit_routine(Then::Try);
    assert!(calls(&s, "crew_routine_approve").is_empty());
    let payload = &calls(&s, "crew_routine_save")[0].1;
    assert_eq!((&payload["routineId"], &payload["baseRevision"]), (&json!("p"), &json!(4)));
    assert_eq!(payload["when"], routine("p")["when"]);
    assert!(payload.get("enabled").is_none(), "the host keeps what another device chose");
    // Another device had turned it on.
    let mut on = routine("p");
    on["revision"] = json!(5);
    answer(&mut s, "crew_routine_save", Ok(json!({ "routine": on })));
    assert_eq!(calls(&s, "crew_routine_run_now").len(), 1);
    assert!(!dialog(&s).off() && !dialog(&s).turns_on);
}

#[test]
fn turning_on_again_after_a_dropped_link_is_a_new_command() {
    let mut off = routine("a");
    off["enabled"] = json!(false);
    off["armed"] = json!(false);
    let mut s = with(&[off.clone()]);
    s.set_routine_enabled("a", true);
    answer(&mut s, "crew_routine_approve", Err((CLOSED, "")));
    s.set_routine_enabled("a", false);
    answer(&mut s, "crew_routine_set_enabled", Ok(json!({ "routine": off })));
    s.set_routine_enabled("a", true);
    let sent = calls(&s, "crew_routine_approve");
    assert_eq!(sent.len(), 2);
    assert_eq!(sent[0].1, sent[1].1);
    assert!(sent[1].2.is_some());
    assert_ne!(sent[0].2, sent[1].2, "the host would replay its old answer to a used id");
}

#[test]
fn turning_off_again_after_a_dropped_link_is_a_new_command() {
    let mut off = routine("a");
    off["enabled"] = json!(false);
    off["armed"] = json!(false);
    let mut s = with(&[routine("a")]);
    s.set_routine_enabled("a", false);
    answer(&mut s, "crew_routine_set_enabled", Err((CLOSED, "")));
    // The host did turn it off before the link dropped.
    frame(&mut s, &[off]);
    s.set_routine_enabled("a", true);
    answer(&mut s, "crew_routine_approve", Ok(json!({"routine": routine("a")})));
    s.set_routine_enabled("a", false);
    let sent = calls(&s, "crew_routine_set_enabled");
    assert_eq!(sent.len(), 2);
    assert_eq!(sent[0].1, sent[1].1);
    assert!(sent[1].2.is_some());
    assert_ne!(sent[0].2, sent[1].2, "a replayed answer would leave the routine on");
}

#[test]
fn a_late_answer_keeps_the_words_typed_since() {
    let mut s = with(&[]);
    s.crew_ui.routines.ask = TextEdit::new("Every Friday, send me the sales");
    s.send_ask("mia", model::crew_routines::Whose::Member("mia".into()));
    s.hold_ask_for("leo");
    s.hold_ask_for("mia");
    s.crew_ui.routines.ask = TextEdit::new("Every Monday, plan the week");
    answer(&mut s, "crew_routine_ask", Ok(json!({"chatId": "crew-mia"})));
    assert_eq!(s.crew_ui.routines.ask.text, "Every Monday, plan the week");
    assert_eq!(s.crew_ui.routines.ask_note, None);
}

#[test]
fn a_full_list_of_runs_says_at_least_how_often() {
    let mut event = routine("a");
    event["when"] = json!({"kind": "app_items"});
    let now = crate::ids::now_ms() as i64;
    event["lastRun"] = json!({"runId": "r0", "status": "succeeded", "finishedAt": now});
    let says = |count: usize, words: &str| {
        let mut s = with(std::slice::from_ref(&event));
        let runs: Vec<Value> = (0..count)
            .map(|n| {
                json!({
                    "runId": format!("r{n}"), "routineId": "a", "memberId": "mia", "routineName": "Morning sweep",
                    "trigger": "scheduled", "scheduledFor": now, "startedAt": now, "finishedAt": now,
                    "status": "succeeded",
                })
            })
            .collect();
        s.crew_ui.routines.fill(RunsOf::Member("mia".into()), &json!({ "runs": runs }));
        let rt = runtime_with(s, DESKTOP);
        rt.elements().iter().any(|e| e.text.as_deref().is_some_and(|t| t.contains(words)))
    };
    assert!(says(9, "9 times today"));
    assert!(says(10, "10+ times today"), "older runs of today may be left out");
}

#[test]
fn a_member_who_left_takes_no_place_on_today() {
    let mut s = State::default();
    crew::today_columns_scene(&mut s);
    s.crew.members.retain(|m| m.id != "leo");
    let now = crate::ids::now_ms() as i64;
    let mut gone = routine("gone");
    gone["memberId"] = json!("leo");
    gone["upcoming"] = json!([now + 3_600_000, now + 7_200_000, now + 10_800_000]);
    let mut later = routine("later");
    later["upcoming"] = json!([now + 14_400_000]);
    frame(&mut s, &[gone, later]);
    let rt = runtime_with(s, DESKTOP);
    let count = |start: &str| {
        rt.elements().iter().filter(|e| e.key.as_deref().is_some_and(|key| key.starts_with(start))).count()
    };
    assert_eq!(count("crew-today-slot-later-"), 1);
    assert_eq!(count("crew-today-slot-"), 1);
    assert_eq!(count("crew-today-done-d"), 1, "Mia did one thing three times");
    assert!(rt.elements().iter().any(|e| e.text.as_deref() == Some("3 times")));
    assert!(!present(&rt, "crew-today-done-more"), "nothing is hidden");
}

#[test]
fn the_dialog_settles_while_a_switch_sends_the_same_change() {
    let mut off = routine("a");
    off["enabled"] = json!(false);
    off["armed"] = json!(false);
    let mut s = with(&[off]);
    s.set_routine_enabled("a", true);
    s.edit_routine("a");
    s.crew_ui.routines.dialog.as_mut().expect("the dialog").turns_on = true;
    s.submit_routine(Then::Close);
    assert_eq!(calls(&s, "crew_routine_approve").len(), 2);
    answer(&mut s, "crew_routine_approve", Ok(json!({"routine": routine("a")})));
    assert!(s.crew_ui.routines.dialog.is_none());
}

#[test]
fn saving_an_edit_leaves_a_pause_from_another_device_alone() {
    let mut s = with(&[routine("a")]);
    s.edit_routine("a");
    set_message(&mut s, "Sort the new emails, please.");
    let mut paused = routine("a");
    paused["enabled"] = json!(false);
    paused["armed"] = json!(false);
    frame(&mut s, &[paused]);
    assert!(!dialog(&s).turns_on, "the button still says Save");
    s.submit_routine(Then::Close);
    assert!(calls(&s, "crew_routine_save")[0].1.get("enabled").is_none(), "the host keeps what it has");
}

#[test]
fn a_proposal_turned_on_elsewhere_is_not_switched_off_by_a_try() {
    let mut s = with(&[proposal("p")]);
    s.open_routine("p");
    assert!(dialog(&s).turns_on);
    frame(&mut s, &[routine("p")]);
    assert!(!dialog(&s).turns_on && !dialog(&s).proposed);
    s.submit_routine(Then::Try);
    assert!(calls(&s, "crew_routine_approve").is_empty());
    assert_eq!(calls(&s, "crew_routine_run_now").len(), 1);
}

#[test]
fn a_switch_turns_on_only_the_listed_revision() {
    let mut off = routine("a");
    off["enabled"] = json!(false);
    let mut s = with(&[off]);
    s.set_routine_enabled("a", true);
    assert_eq!(calls(&s, "crew_routine_approve")[0].1, json!({"routineId": "a", "revision": 4, "enabled": true}));
    answer(&mut s, "crew_routine_approve", Err(("REVISION_CONFLICT", "it is at revision 5")));
    let toast = s.toasts.visible().last().and_then(|t| t.description.clone()).expect("a reason");
    assert!(toast.starts_with("This routine just changed."), "{toast}");
    assert_eq!(calls(&s, "crew_routines").len(), 1, "the newer one is read");
    assert_eq!(s.crew_ui.routines.panel.as_deref(), Some("a"), "its panel shows the message to check");
}

#[test]
fn the_asleep_setting_leaves_the_switch_alone_and_sends_once() {
    let mut s = with(&[routine("a")]);
    s.set_routine_missed("a", Missed::ALL[1]);
    s.set_routine_missed("a", Missed::ALL[1]);
    let sent = calls(&s, "crew_routine_save");
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].1["missed"], "skip");
    assert!(sent[0].1.get("enabled").is_none());
    assert!(s.crew_ui.routines.setting("a"));
    answer(&mut s, "crew_routine_save", Err((CLOSED, "")));
    assert!(!s.crew_ui.routines.setting("a"));
}

#[test]
fn a_newer_version_fills_what_was_not_touched_here() {
    let mut s = with(&[routine("a")]);
    s.edit_routine("a");
    set_message(&mut s, "My words.");
    let mut newer = routine("a");
    newer["revision"] = json!(5);
    newer["name"] = json!("Inbox");
    newer["when"]["expr"] = json!("0 9 * * *");
    frame(&mut s, &[newer.clone()]);
    s.submit_routine(Then::Close);
    let payload = calls(&s, "crew_routine_save").pop().expect("a save").1;
    assert_eq!(payload["when"]["expr"], "0 9 * * *", "their time stays");
    assert_eq!((&payload["name"], &payload["message"]), (&json!("Inbox"), &json!("My words.")));
    answer(&mut s, "crew_routine_save", Err(("REVISION_CONFLICT", "stale")));
    newer["revision"] = json!(6);
    newer["message"] = json!("Their words.");
    frame(&mut s, &[newer]);
    let (_, why) = dialog(&s).error.clone().expect("a notice");
    assert!(why.contains("What you changed under “What” is still here."), "{why}");
}

#[test]
fn an_answer_changes_the_words_of_a_field_and_keeps_its_keyboard() {
    let mut s = with(&[]);
    s.crew_ui.routines.ask = TextEdit::new("Every Friday, send me the sales");
    s.crew_ui.routines.ask.focused = true;
    s.send_ask("mia", model::crew_routines::Whose::Member("mia".into()));
    answer(&mut s, "crew_routine_ask", Ok(json!({"chatId": "crew-mia"})));
    let ask = &s.crew_ui.routines.ask;
    assert_eq!((ask.text.as_str(), ask.focused), ("", true));

    let mut s = with(&[routine("a")]);
    s.edit_routine("a");
    s.crew_ui.routines.dialog.as_mut().expect("the dialog").name.focused = true;
    let mut newer = routine("a");
    newer["revision"] = json!(5);
    newer["name"] = json!("Inbox");
    frame(&mut s, &[newer]);
    let name = &dialog(&s).name;
    assert_eq!((name.text.as_str(), name.focused), ("Inbox", true));
}

#[test]
fn a_routine_is_renamed_and_a_new_one_is_named_after_its_message_until_then() {
    let mut s = with(&[routine("a")]);
    s.edit_routine("a");
    let draft = s.crew_ui.routines.dialog.as_mut().expect("the dialog");
    draft.name = TextEdit::new("Inbox\tsweep");
    draft.name_changed();
    s.submit_routine(Then::Close);
    assert_eq!(calls(&s, "crew_routine_save")[0].1["name"], "Inbox sweep");

    s.new_routine("mia");
    let draft = s.crew_ui.routines.dialog.as_mut().expect("the dialog");
    draft.message = TextEdit::new("Chase unpaid invoices.");
    draft.message_changed();
    assert_eq!(draft.name.text, "Chase unpaid invoices", "what is sent is on screen");
    draft.name = TextEdit::new(" ");
    draft.name_changed();
    s.submit_routine(Then::Close);
    assert!(matches!(dialog(&s).error, Some((Field::Name, _))), "a name taken away is asked for");
}

#[test]
fn an_answer_settles_only_the_dialog_that_asked() {
    let mut s = with(&[proposal("a"), proposal("b")]);
    s.open_routine("a");
    s.submit_routine(Then::Close);
    let first = calls(&s, "crew_routine_approve")[0].0;
    s.crew_ui.routines.dialog = None;
    s.open_routine("b");
    s.submit_routine(Then::Close);
    s.apply(Output::Reply { call: first, result: Ok(Some(json!({"routine": routine("a")}))) });
    assert_eq!(dialog(&s).routine.as_deref(), Some("b"), "b still waits for its own answer");
    assert!(dialog(&s).saving.is_some());
    assert_eq!(s.toasts.visible().last().map(|t| t.title.as_str()), Some("Morning sweep is on"));
}

#[test]
fn a_dialog_closes_when_its_member_leaves() {
    let mut s = with(&[]);
    s.new_routine("mia");
    let before = s.crew.members.clone();
    s.crew.loaded = true;
    s.crew.members.retain(|m| m.id != "mia");
    s.drop_gone_routines(&before, &[]);
    assert!(s.crew_ui.routines.dialog.is_none());
    assert_eq!(s.toasts.visible().last().map(|t| t.title.as_str()), Some("Mia isn't on the crew any more"));
}

#[test]
fn an_edit_of_a_deleted_routine_can_be_kept_as_a_new_one() {
    let mut s = with(&[routine("a")]);
    s.edit_routine("a");
    set_message(&mut s, "My words.");
    frame(&mut s, &[]);
    assert!(dialog(&s).error.is_some() && dialog(&s).turns_on);
    s.submit_routine(Then::Close);
    let payload = &calls(&s, "crew_routine_save")[0].1;
    assert!(payload.get("routineId").is_none() && payload.get("baseRevision").is_none());
    assert_eq!((&payload["message"], &payload["enabled"]), (&json!("My words."), &json!(true)));
}

#[test]
fn only_the_answer_to_a_sentence_quotes_it() {
    let asked = || {
        let mut s = with(&[]);
        s.crew_ui.routines.ask = TextEdit::new("Every Friday, send me the sales");
        s.send_ask("mia", model::crew_routines::Whose::Member("mia".into()));
        answer(&mut s, "crew_routine_ask", Ok(json!({"chatId": "crew-mia"})));
        s
    };
    let rt = runtime_with(asked(), DESKTOP);
    assert!(present(&rt, "crew-routine-ask-open"), "the member may have asked something back");
    let mut s = asked();
    frame(&mut s, &[proposal("p")]);
    assert!(dialog(&s).sentence.is_some());
    s.crew_ui.routines.dialog = None;
    frame(&mut s, &[proposal("p"), proposal("q")]);
    assert_eq!(dialog(&s).routine.as_deref(), Some("q"));
    assert!(dialog(&s).sentence.is_none(), "nobody asked for this one");
    let rt = runtime_with(s, DESKTOP);
    assert!(rt.elements().iter().any(|e| e.text.as_deref() == Some("Mia suggests this routine")));
}

#[test]
fn a_custom_schedule_and_its_next_runs_are_readable() {
    let mut s = State::default();
    crew::dialog_custom_scene(&mut s);
    let rt = runtime_with(s, DESKTOP);
    let says = |start: &str| rt.elements().iter().any(|e| e.text.as_deref().is_some_and(|t| t.starts_with(start)));
    assert!(says("Every hour from 08:00 to 17:00 on weekdays"));
    assert!(says("Next: tomorrow at 08:00, 09:00 and 10:00"));
    let title = "Check the shop inbox for wholesale orders and flag the urgent ones";
    let elements = rt.elements();
    let shown = elements.iter().find(|e| e.key.as_deref() == Some("crew-routine-title")).expect("the title");
    assert_eq!(shown.text.as_deref(), Some(title), "a proposal is approved under the whole name");
}

#[test]
fn a_name_is_changed_in_the_title() {
    for size in [DESKTOP, PHONE] {
        let mut s = with(&[routine("a")]);
        s.edit_routine("a");
        let mut rt = runtime_with(s, size);
        rt.settle_all();
        rt.frame(0.016);
        assert!(!present(&rt, "crew-routine-name"), "it is a title until then");
        tap_settled(&mut rt, "crew-routine-rename");
        assert!(present(&rt, "crew-routine-name") && !present(&rt, "crew-routine-title"));
        let draft = rt.state.crew_ui.routines.dialog.as_mut().expect("the dialog");
        draft.name = TextEdit::new("Inbox");
        draft.name_changed();
        tap(&mut rt, "crew-routine-save");
        assert_eq!(calls(&rt.state, "crew_routine_save")[0].1["name"], "Inbox", "at {size:?}");
    }
}

#[test]
fn room_for_the_message_is_counted_only_near_its_end() {
    use model::crew_routines::MAX_MESSAGE_BYTES;
    let said = |left: usize| {
        let mut s = with(&[routine("a")]);
        s.edit_routine("a");
        set_message(&mut s, &"a".repeat(MAX_MESSAGE_BYTES - left));
        let rt = runtime_with(s, DESKTOP);
        let elements = rt.elements();
        elements.iter().find(|e| e.key.as_deref() == Some("crew-routine-message-count")).and_then(|e| e.text.clone())
    };
    assert_eq!(said(201), None);
    assert_eq!(said(120).as_deref(), Some("120 characters left"));
    assert_eq!(said(0).as_deref(), Some("It can't be longer"));
}

#[test]
fn a_form_asks_its_questions_and_folds_the_rest() {
    for size in [DESKTOP, PHONE] {
        let mut s = State::default();
        crew::dialog_new_scene(&mut s);
        let mut rt = runtime_with(s, size);
        let reads = |rt: &rune::Runtime<State>, words: &str| {
            rt.elements().iter().any(|e| !e.exiting && e.text.as_deref() == Some(words))
        };
        rt.settle_all();
        rt.frame(0.016);
        assert!(reads(&rt, "When") && reads(&rt, "What"));
        assert!(!reads(&rt, "How often to look"), "a clock is not looked at");
        assert!(!present(&rt, "crew-routine-missed-pick"));
        assert!(reads(&rt, "If asleep: run when it wakes"), "the fold says how it stands");
        tap_settled(&mut rt, "crew-routine-rest");
        assert!(present(&rt, "crew-routine-missed-pick"), "at {size:?}");
        // On a phone the sheet's own button is the way out, and Save takes the width.
        assert_eq!(present(&rt, "crew-routine-cancel"), size == DESKTOP);
    }
}

#[test]
fn slots_that_have_all_passed_are_not_no_runs() {
    let now = crate::ids::now_ms() as i64;
    let mut p = proposal("p");
    p["upcoming"] = json!([now - 120_000, now - 60_000]);
    let mut s = with(&[p.clone()]);
    s.open_routine("p");
    assert_eq!(dialog(&s).next(now), None, "nothing is known about the next one");
    p["upcoming"] = json!([now + 60_000]);
    answer(&mut s, "crew_routines", Ok(json!({ "routines": [p.clone()] })));
    assert_eq!(dialog(&s).next(now), Some(vec![now + 60_000]), "opening it asked the host again");
    p["upcoming"] = json!([]);
    frame(&mut s, &[p]);
    assert_eq!(dialog(&s).next(now), Some(Vec::new()), "the host lists none");
    s.edit_routine("p");
    answer(&mut s, "crew_routines", Err(("rate_limited", "slow down")));
    assert_eq!(s.crew_ui.routines.list.status, Status::Ready, "a refused refresh hides nothing");
}

#[test]
fn a_refused_read_shows_over_the_older_runs_in_the_panel() {
    let mut s = with(&[routine("a")]);
    s.open_routine("a");
    s.crew_routines_tick();
    let run = json!({
        "runId": "r1", "routineId": "a", "memberId": "mia", "routineName": "Morning sweep", "trigger": "scheduled",
        "scheduledFor": 1, "startedAt": 1, "finishedAt": 2, "status": "failed", "stopReason": "member_busy",
    });
    answer(&mut s, "crew_routine_runs", Ok(json!({ "runs": [run] })));
    frame(&mut s, &[routine("a")]);
    // The tab's own read is still on the wire, so this reads the panel's runs again.
    s.crew_routines_tick();
    answer(&mut s, "crew_routine_runs", Err(("CREW_ROUTINES_FAILED", "no")));
    let rt = runtime_with(s, DESKTOP);
    assert!(present(&rt, "crew-routine-panel-runs-failed"));
    let said = "Mia was busy when it was due";
    assert!(rt.elements().iter().any(|e| e.text.as_deref() == Some(said)), "the older run stays");
}

#[test]
fn runs_the_host_refused_can_be_asked_for_again() {
    let mut s = with(&[routine("a")]);
    answer(&mut s, "crew_routine_runs", Err(("CREW_ROUTINES_FAILED", "no")));
    let mut rt = runtime_with(s, DESKTOP);
    tap(&mut rt, "crew-routine-runs-failed-retry");
    assert_eq!(calls(&rt.state, "crew_routine_runs").len(), 2);
}

#[test]
fn a_paused_member_has_nothing_coming_up() {
    let slots = |paused: bool| {
        let mut s = State::default();
        crew::today_columns_scene(&mut s);
        s.crew.members.iter_mut().for_each(|m| m.paused = paused);
        let rt = runtime_with(s, DESKTOP);
        let slot = |key: &str| key.starts_with("crew-today-slot-");
        rt.elements().iter().filter(|e| e.key.as_deref().is_some_and(slot)).count()
    };
    assert_eq!(slots(false), 3);
    assert_eq!(slots(true), 0);
}

#[test]
fn a_proposal_that_arrives_opens_itself_and_is_approved_as_it_stands() {
    let mut s = with(&[routine("a")]);
    frame(&mut s, &[routine("a"), proposal("p")]);
    let draft = s.crew_ui.routines.dialog.as_ref().expect("the proposal opened");
    assert_eq!(draft.routine.as_deref(), Some("p"));
    s.submit_routine(Then::Close);
    assert_eq!(
        calls(&s, "crew_routine_approve")[0].1,
        json!({"routineId": "p", "revision": 4, "enabled": true})
    );
    assert!(calls(&s, "crew_routine_save").is_empty());
}

#[test]
fn an_edited_proposal_is_saved_on_its_revision() {
    let mut s = with(&[proposal("p")]);
    s.open_routine("p");
    set_message(&mut s, "Sort the inbox, then stop.");
    s.submit_routine(Then::Close);
    let payload = &calls(&s, "crew_routine_save")[0].1;
    assert_eq!(payload["routineId"], "p");
    assert_eq!(payload["baseRevision"], 4);
    assert_eq!(payload["enabled"], true);
    assert!(calls(&s, "crew_routine_approve").is_empty());
}

#[test]
fn a_conflict_keeps_the_edit_and_retries_on_the_newer_revision() {
    let mut s = with(&[routine("a")]);
    s.edit_routine("a");
    set_message(&mut s, "My words.");
    s.submit_routine(Then::Close);
    answer(&mut s, "crew_routine_save", Err(("REVISION_CONFLICT", "stale")));
    let mut newer = routine("a");
    newer["revision"] = json!(5);
    newer["message"] = json!("Their words.");
    answer(&mut s, "crew_routines", Ok(json!({ "routines": [newer] })));
    let draft = s.crew_ui.routines.dialog.as_ref().expect("still open");
    assert_eq!(draft.message.text, "My words.");
    assert!(draft.error.is_some());
    s.submit_routine(Then::Close);
    let last = calls(&s, "crew_routine_save").pop().expect("a second save").1;
    assert_eq!(last["baseRevision"], 5);
}

#[test]
fn a_command_the_link_dropped_is_retried_under_the_same_id() {
    let mut s = with(&[routine("a")]);
    s.new_routine("mia");
    set_message(&mut s, "Sort the inbox.");
    s.submit_routine(Then::Close);
    answer(&mut s, "crew_routine_save", Err((CLOSED, "")));
    s.submit_routine(Then::Close);
    s.run_routine("a");
    s.run_routine("a");
    assert_eq!(calls(&s, "crew_routine_run_now").len(), 1, "one press at a time");
    answer(&mut s, "crew_routine_run_now", Err((CLOSED, "")));
    s.run_routine("a");
    s.crew_ui.routines.ask = TextEdit::new("Every Friday, send me the sales");
    s.send_ask("mia", model::crew_routines::Whose::Member("mia".into()));
    answer(&mut s, "crew_routine_ask", Err((CLOSED, "")));
    s.send_ask("mia", model::crew_routines::Whose::Member("mia".into()));
    for kind in ["crew_routine_save", "crew_routine_run_now", "crew_routine_ask"] {
        let sent = calls(&s, kind);
        assert_eq!(sent.len(), 2, "{kind}");
        assert!(sent[0].2.is_some() && sent[0].2 == sent[1].2, "{kind} keeps its id");
    }
    answer(&mut s, "crew_routine_run_now", Ok(json!({"run": null})));
    s.run_routine("a");
    let runs = calls(&s, "crew_routine_run_now");
    assert_ne!(runs[1].2, runs[2].2, "a new press after an answer is a new run");
}

#[test]
fn a_sentence_is_sent_to_the_member_and_kept_when_they_are_busy() {
    let mut s = with(&[]);
    s.crew_ui.routines.ask = TextEdit::new("Every Friday, send me the sales");
    s.send_ask("mia", model::crew_routines::Whose::Member("mia".into()));
    answer(&mut s, "crew_routine_ask", Err(("CREW_MEMBER_BUSY", "busy")));
    assert_eq!(s.crew_ui.routines.ask_note, Some(AskNote::Failed("Mia is busy. Try again in a moment.".into())));
    assert_eq!(s.crew_ui.routines.ask.text, "Every Friday, send me the sales");
    s.send_ask("mia", model::crew_routines::Whose::Member("mia".into()));
    answer(&mut s, "crew_routine_ask", Ok(json!({"chatId": "crew-mia"})));
    assert_eq!(s.crew_ui.routines.ask_note, Some(AskNote::Sent));
    assert_eq!(s.crew.ask_target().map(|m| m.id.as_str()), Some("mia"));
    frame(&mut s, &[proposal("p")]);
    let draft = s.crew_ui.routines.dialog.as_ref().expect("the proposal opened");
    assert_eq!(draft.sentence.as_deref(), Some("Every Friday, send me the sales"));
}

#[test]
fn a_refused_write_locks_the_controls() {
    let mut s = with(&[routine("a")]);
    s.set_routine_enabled("a", false);
    assert!(!s.crew_ui.routines.switch_on(s.crew_ui.routines.list.get("a").expect("a")));
    answer(&mut s, "crew_routine_set_enabled", Err(("forbidden", "view only")));
    assert!(s.crew_ui.routines.switch_on(s.crew_ui.routines.list.get("a").expect("a")), "it is still on");
    assert!(s.routines_locked());
    s.run_routine("a");
    assert!(calls(&s, "crew_routine_run_now").is_empty());
}

#[test]
fn the_panel_opens_from_its_row_and_deletes_after_a_question() {
    let mut rt = runtime_with(with(&[routine("a")]), DESKTOP);
    tap_settled(&mut rt, "crew-routine-a");
    assert!(present(&rt, "crew-routine-panel-dialog"));
    tap(&mut rt, "crew-routine-panel-delete");
    assert!(calls(&rt.state, "crew_routine_delete").is_empty(), "it asks first");
    assert!(present(&rt, "crew-routine-delete-dialog"));
    rt.state.delete_routine();
    answer(&mut rt.state, "crew_routine_delete", Ok(json!({})));
    assert!(rt.state.crew_ui.routines.panel.is_none());
    assert_eq!(rt.state.crew_ui.routines.list.count("mia"), Some(0));
}

#[test]
fn a_replaced_link_keeps_the_dialog_and_watches_again() {
    let mut s = with(&[routine("a")]);
    s.edit_routine("a");
    set_message(&mut s, "My words.");
    s.crew.host = Some(s.host_switcher.active_host_id.clone());
    s.session.sync.sent.clear();
    s.begin();
    assert_eq!(watches(&s), 0, "nothing joins the first requests of a link");
    assert_eq!(s.crew_ui.routines.dialog.as_ref().map(|d| d.message.text.as_str()), Some("My words."));
}

#[test]
fn every_scene_draws_on_a_desktop_and_a_phone() {
    let scenes: [(fn(&mut State), &str); 20] = [
        (crew::routines_scene, "crew-routines-card"),
        (crew::routines_empty_scene, "crew-routines-empty"),
        (crew::routines_proposal_scene, "crew-routine-look-friday"),
        (crew::routines_unsupported_scene, "crew-routines-unsupported"),
        (crew::dialog_new_scene, "crew-routine-when-picker"),
        (crew::dialog_proposal_scene, "crew-routine-sentence"),
        (crew::dialog_late_scene, "crew-routine-when-picker"),
        (crew::dialog_custom_scene, "crew-routine-next"),
        (crew::dialog_changed_scene, "crew-routine-name-row"),
        (crew::dialog_rename_scene, "crew-routine-name"),
        (crew::routine_delete_scene, "crew-routine-delete-facts"),
        (crew::dialog_off_scene, "crew-routine-off"),
        (crew::routines_paused_scene, "crew-routine-paused-note"),
        (crew::today_all_scene, "crew-today-done-d0"),
        (crew::panel_scene, "crew-routine-panel-stop"),
        (crew::routines_failing_scene, "crew-routine-failing-orders-fix"),
        (crew::panel_sign_in_scene, "crew-routine-panel-failing-fix"),
        (crew::once_failed_scene, "crew-routine-panel-new-time"),
        (crew::today_columns_scene, "crew-today-all-routines"),
        (crew::marker_simple_scene, "crew-routine-marker-turn:routine-r1"),
    ];
    for size in [DESKTOP, PHONE] {
        for (scene, key) in scenes {
            let mut s = State::default();
            scene(&mut s);
            assert!(present(&runtime_with(s, size), key), "{key} at {size:?}");
        }
    }
    let mut s = State::default();
    crew::about_phone_scene(&mut s);
    assert!(present(&runtime_with(s, PHONE), "crew-about-phone-routines-card"));
    let mut s = State::default();
    crew::marker_detailed_scene(&mut s);
    let mut rt = runtime_with(s, DESKTOP);
    let body = "crew-routine-marker-body-turn:routine-r1";
    assert!(!present(&rt, body));
    tap_settled(&mut rt, &format!("{body}-open"));
    assert!(present(&rt, body), "the instructions are one press away");
}

#[test]
fn letting_someone_go_counts_the_routines_that_stop() {
    let mut s = with(&[routine("a"), routine("b")]);
    s.crew_ui.let_go = Some("mia".into());
    let rt = runtime_with(s, DESKTOP);
    let said = rt.elements().iter().any(|e| e.text.as_deref() == Some("Mia's 2 routines stop."));
    assert!(said);
    let mut due = routine("a");
    let noon = crate::ids::day_start(crate::ids::now_ms()) as i64 + 36 * 3_600_000;
    due["upcoming"] = json!([noon]);
    let mut s = with(&[due]);
    s.crew_ui.let_go = Some("mia".into());
    let rt = runtime_with(s, DESKTOP);
    let said = "Mia's routine stops. Morning sweep won't run tomorrow.";
    assert!(rt.elements().iter().any(|e| e.text.as_deref() == Some(said)));
}

#[test]
fn a_new_routine_says_its_title_once_on_every_window() {
    for size in [DESKTOP, PHONE] {
        let mut s = State::default();
        crew::dialog_new_scene(&mut s);
        let rt = runtime_with(s, size);
        let titles = rt.elements().iter().filter(|e| !e.exiting && e.text.as_deref() == Some("New routine")).count();
        assert_eq!(titles, 1, "at {size:?}");
    }
}
