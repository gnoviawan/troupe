//! Routines against the host: the lazy watch, what each control sends, and what the screen
//! says after each answer.

use client::ws::{Command, Output};
use model::crew_routines::Status;
use rune::TextEdit;
use serde_json::{Value, json};
use troupe_protocol::ws::{WsError, WsWatchName};

use crate::crew::about_state::AboutTab;
use crate::crew::routine_draft::Field;
use crate::crew::routines::{AskNote, Then};
use crate::sync::CLOSED;
use crate::tests::{present, runtime_with, tap, tap_settled};
use crate::{State, crew};

const DESKTOP: (f32, f32) = (1440.0, 900.0);
const PHONE: (f32, f32) = (390.0, 844.0);

fn routine(id: &str) -> Value {
    json!({
        "id": id, "memberId": "mia", "name": "Morning sweep", "message": "Sort the new emails.",
        "when": {"kind": "cron", "expr": "0 8 * * *", "timezone": crate::chat_strips::user_timezone()},
        "whenLabel": "raw", "missed": "run_once", "enabled": true, "armed": true, "proposed": false,
        "revision": 4, "approvedRevision": 4, "upcoming": [], "consecutiveErrors": 0, "unseenFailures": 0,
        "createdAt": 1, "updatedAt": 1,
    })
}

/// A one-time routine whose moment has passed.
fn past(mut routine: Value) -> Value {
    routine["when"] = json!({"kind": "at", "at": 1});
    routine["armed"] = json!(false);
    routine
}

/// The host's answer when one like that is turned on.
const PASSED: (&str, &str) = ("VALIDATION_ERROR", "the time of this routine has passed; pick a new time");

fn proposal(id: &str) -> Value {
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

fn frame(s: &mut State, routines: &[Value]) {
    s.apply(Output::WatchDelta {
        watch: WsWatchName::Crew,
        scope: "routines".into(),
        delta: json!({ "routines": routines }),
    });
}

fn with(routines: &[Value]) -> State {
    let mut s = tab();
    frame(&mut s, routines);
    s.crew_routines_tick();
    s
}

/// `(call, payload, command id)` of every request of one kind.
fn calls(s: &State, want: &str) -> Vec<(u64, Value, Option<String>)> {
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

fn answer(s: &mut State, kind: &str, result: Result<Value, (&str, &str)>) {
    let call = calls(s, kind).last().expect("a request on the wire").0;
    let result = result.map(Some).map_err(|(code, message)| WsError {
        code: code.into(),
        message: message.into(),
        details: None,
    });
    s.apply(Output::Reply { call, result });
}

fn watches(s: &State) -> usize {
    s.session
        .sync
        .sent
        .iter()
        .filter(|c| matches!(c, Command::Watch { watch: WsWatchName::Crew, scope } if scope == "routines"))
        .count()
}

fn set_message(s: &mut State, words: &str) {
    s.crew_ui.routines.dialog.as_mut().expect("the dialog").message = TextEdit::new(words);
}

#[test]
fn routines_are_watched_once_and_only_when_a_page_shows_them() {
    let mut s = State::default();
    crew::simple_scene(&mut s);
    s.session.status = client::link::Status::Live;
    s.crew_routines_tick();
    assert_eq!(watches(&s), 0, "a chat needs no routines");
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
    answer(&mut s, "crew_routine_set_enabled", Err(PASSED));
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
    let rt = runtime_with(s, DESKTOP);
    assert!(present(&rt, "crew-routines-unsupported"));
    assert!(!present(&rt, "crew-routine-new"));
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
    assert_eq!(calls(&s, "crew_routine_run_now")[0].1, json!({"routineId": "new"}));
    assert!(s.crew_ui.routines.dialog.as_ref().is_some_and(|d| d.tried), "the dialog stays");
    s.submit_routine(Then::Close);
    assert_eq!(calls(&s, "crew_routine_set_enabled")[0].1, json!({"routineId": "new", "enabled": true}));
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
    s.ask_for_routine("mia");
    answer(&mut s, "crew_routine_ask", Err((CLOSED, "")));
    s.ask_for_routine("mia");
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
    s.ask_for_routine("mia");
    answer(&mut s, "crew_routine_ask", Err(("CREW_MEMBER_BUSY", "busy")));
    assert_eq!(s.crew_ui.routines.ask_note, Some(AskNote::Failed("Mia is busy. Try again in a minute.".into())));
    assert_eq!(s.crew_ui.routines.ask.text, "Every Friday, send me the sales");
    s.ask_for_routine("mia");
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
    let scenes: [(fn(&mut State), &str); 11] = [
        (crew::routines_scene, "crew-routines-card"),
        (crew::routines_empty_scene, "crew-routines-empty"),
        (crew::routines_proposal_scene, "crew-routine-look-friday"),
        (crew::routines_unsupported_scene, "crew-routines-unsupported"),
        (crew::dialog_new_scene, "crew-routine-when-picker"),
        (crew::dialog_proposal_scene, "crew-routine-sentence"),
        (crew::dialog_late_scene, "crew-routine-when-picker"),
        (crew::panel_scene, "crew-routine-panel-stop"),
        (crew::once_failed_scene, "crew-routine-panel-new-time"),
        (crew::today_columns_scene, "crew-today-done-more"),
        (crew::marker_simple_scene, "crew-routine-marker-routine"),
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
    assert!(present(&runtime_with(s, DESKTOP), "crew-routine-marker-body-routine"));
}

#[test]
fn letting_someone_go_counts_the_routines_that_stop() {
    let mut s = with(&[routine("a"), routine("b")]);
    s.crew_ui.let_go = Some("mia".into());
    let rt = runtime_with(s, DESKTOP);
    let said = rt.elements().iter().any(|e| e.text.as_deref() == Some("Their 2 routines stop."));
    assert!(said);
}
