//! Running the version on screen, and what an event routine says of its app: the count, the
//! reason its checks fail, and the button that puts it right.

use client::ws::Command;
use model::crew::{CrewPage, WorkspaceMode};
use rune::Runtime;
use serde_json::{Value, json};
use troupe_protocol::ws::WsRequestType;

use crate::crew::about_state::AboutTab;
use crate::crew::apps::Tab;
use crate::crew::routine_draft::Field;
use crate::crew::routines::{RunsOf, Then};
use crate::crew_routines_tests::{answer, calls, dialog, frame, routine, with};
use crate::tests::{present, runtime_with, tap, tap_settled};
use crate::{State, crew};

const DESKTOP: (f32, f32) = (1440.0, 900.0);
const PHONE: (f32, f32) = (390.0, 844.0);
const UNKNOWN_FIELD: &str = "malformed routine request: unknown field `revision`, expected `routineId`";

fn reads(rt: &Runtime<State>, words: &str) -> bool {
    rt.elements().iter().any(|e| !e.exiting && e.text.as_deref() == Some(words))
}

fn toasted(s: &State) -> Option<String> {
    s.toasts.visible().last().and_then(|t| t.description.clone())
}

/// How often a member's chat was asked for.
fn chats_opened(s: &State) -> usize {
    let open = |c: &&Command| matches!(c, Command::Call { kind: WsRequestType::CrewMemberOpenChat, .. });
    s.session.sync.sent.iter().filter(open).count()
}

fn event(id: &str, times: u32, failing: bool) -> Value {
    let mut out = routine(id);
    out["when"] = json!({"kind": "app_items", "server_id": "mail"});
    out["whenLabel"] = json!("Within 10 minutes");
    out["eventsToday"] = json!(times);
    out["failing"] = json!(failing);
    out
}

/// A run of "a" that ended a minute ago.
fn failed(id: &str, reason: &str) -> Value {
    let at = crate::ids::now_ms() as i64 - 60_000;
    json!({
        "runId": id, "routineId": "a", "memberId": "mia", "routineName": "Morning sweep", "trigger": "event",
        "scheduledFor": at, "startedAt": at, "finishedAt": at, "status": "failed", "stopReason": reason,
    })
}

fn broken(times: u32, failing: bool, reason: &str) -> State {
    let mut out = event("a", times, failing);
    out["lastRun"] = json!({"runId": "r", "status": "failed", "finishedAt": crate::ids::now_ms() as i64 - 60_000});
    out["unseenFailures"] = json!(1);
    let mut s = with(&[out]);
    s.crew_ui.routines.fill(RunsOf::Member("mia".into()), &json!({ "runs": [failed("r", reason)] }));
    s
}

fn registry(s: &mut State, servers: Value) {
    let acp = &mut s.session.chat.acp;
    acp.mcp_servers = serde_json::from_value(servers).expect("servers");
    acp.mcp_servers_loaded = true;
}

#[test]
fn run_now_runs_the_version_on_the_row_and_only_that_one() {
    let mut s = with(&[routine("a")]);
    s.run_routine("a");
    assert_eq!(calls(&s, "crew_routine_run_now")[0].1, json!({"routineId": "a", "revision": 4}));
    answer(&mut s, "crew_routine_run_now", Err(("REVISION_CONFLICT", "it is at revision 5")));
    let why = toasted(&s).expect("a reason");
    assert!(why.starts_with("This routine just changed."), "{why}");
    assert_eq!(s.crew_ui.routines.panel.as_deref(), Some("a"), "the newest version is on screen");
    let mut newer = routine("a");
    newer["revision"] = json!(5);
    answer(&mut s, "crew_routines", Ok(json!({ "routines": [newer] })));
    assert_eq!(calls(&s, "crew_routine_run_now").len(), 1, "a conflict runs nothing");
    s.run_routine("a");
    assert_eq!(calls(&s, "crew_routine_run_now")[1].1["revision"], 5);
}

#[test]
fn a_try_of_a_version_that_changed_shows_the_new_one_and_runs_nothing() {
    let mut s = with(&[routine("a")]);
    s.edit_routine("a");
    s.submit_routine(Then::Try);
    assert_eq!(calls(&s, "crew_routine_run_now")[0].1, json!({"routineId": "a", "revision": 4}));
    answer(&mut s, "crew_routine_run_now", Err(("REVISION_CONFLICT", "it is at revision 5")));
    let mut newer = routine("a");
    newer["revision"] = json!(5);
    newer["message"] = json!("Their words.");
    answer(&mut s, "crew_routines", Ok(json!({ "routines": [newer] })));
    assert_eq!(dialog(&s).message.text, "Their words.");
    let said = matches!(&dialog(&s).error, Some((Field::Form, why)) if why.starts_with("This routine just changed"));
    assert!(said && !dialog(&s).tried && dialog(&s).saving.is_none());
    assert_eq!(calls(&s, "crew_routine_run_now").len(), 1);
}

#[test]
fn a_host_that_cannot_check_the_version_runs_nothing_and_is_not_asked_without_it() {
    let words = "Your computer has an older Troupe. Update it to run a routine from here.";
    let mut s = with(&[routine("a")]);
    s.run_routine("a");
    answer(&mut s, "crew_routine_run_now", Err(("VALIDATION_ERROR", UNKNOWN_FIELD)));
    assert_eq!(toasted(&s).as_deref(), Some(words));
    s.edit_routine("a");
    s.submit_routine(Then::Try);
    answer(&mut s, "crew_routine_run_now", Err(("VALIDATION_ERROR", UNKNOWN_FIELD)));
    assert!(matches!(&dialog(&s).error, Some((Field::Form, why)) if why.contains(words)));
    let sent = calls(&s, "crew_routine_run_now");
    assert_eq!(sent.len(), 2);
    assert!(sent.iter().all(|call| call.1["revision"] == 4));
}

#[test]
fn an_event_routine_says_how_often_it_ran_today_on_its_row_and_its_panel() {
    for size in [DESKTOP, PHONE] {
        for (times, words) in [(0, "Not yet today"), (1, "once today"), (6, "6 times today")] {
            let rt = runtime_with(with(&[event("a", times, false)]), size);
            assert!(reads(&rt, &format!("Within 10 minutes · {words}")), "the row at {size:?}: {words}");
            assert!(!present(&rt, "crew-routine-failing-a"));
            let mut s = with(&[event("a", times, false)]);
            s.crew_ui.routines.panel = Some("a".into());
            let rt = runtime_with(s, size);
            assert!(reads(&rt, &format!("Mia · Within 10 minutes · {words}")), "the panel at {size:?}: {words}");
            assert!(!present(&rt, "crew-routine-panel-failing"));
        }
    }
}

#[test]
fn the_count_after_long_words_wraps_instead_of_being_cut() {
    for size in [DESKTOP, PHONE] {
        let height = |label: &str| {
            let mut row = event("a", 0, false);
            row["whenLabel"] = json!(label);
            let rt = runtime_with(with(&[row]), size);
            let elements = rt.elements();
            let line = elements.iter().find(|e| e.key.as_deref() == Some("crew-routine-line-a")).expect("the line");
            line.rect[3]
        };
        let long = "When Fake shop has something new (list_messages), checked every 5m, and only on weekdays";
        assert!(height(long) >= 2.0 * height("Daily"), "at {size:?}");
    }
}

#[test]
fn a_run_says_how_many_items_were_new() {
    let mut s = State::default();
    crew::routines_scene(&mut s);
    let rt = runtime_with(s, DESKTOP);
    assert!(reads(&rt, "When a customer emails · replied to Bu Sari about beans stock · 3 new items"));
    let mut s = State::default();
    crew::panel_sign_in_scene(&mut s);
    let rt = runtime_with(s, DESKTOP);
    assert!(reads(&rt, "Sorted one invoice · 1 new item"));
}

/// A tool's name says nothing to most people: a row leaves it out.
#[test]
fn a_real_label_reads_as_where_something_new_shows_up() {
    let tells = |rt: &Runtime<State>, words: &str| rt.elements().iter().any(|e| !e.exiting && e.text.as_deref().is_some_and(|text| text.contains(words)));
    for size in [DESKTOP, PHONE] {
        let mut s = State::default();
        crew::routines_scene(&mut s);
        let rt = runtime_with(s, size);
        assert!(tells(&rt, "New in Gmail, checked every 10 minutes, 08:00 to 20:00"), "{size:?}");
        assert!(!tells(&rt, "Search mail"), "{size:?}");
    }
    let mut s = State::default();
    crew::schedule_scene(&mut s);
    let rt = runtime_with(s, PHONE);
    assert!(tells(&rt, "Leo, new in Gmail, checked every 10 minutes"));
    for detailed in [false, true] {
        let mut s = State::default();
        crew::panel_sign_in_scene(&mut s);
        s.crew.detailed = detailed;
        let rt = runtime_with(s, DESKTOP);
        assert!(tells(&rt, "Mia · New in Gmail, checked every 10 minutes"));
        assert_eq!(tells(&rt, " · Uses Search mail · 6 times today"), detailed, "its panel has it in Detailed");
    }
}

#[test]
fn the_panel_has_one_edit() {
    let edits = |reason: &str| {
        let mut s = broken(6, true, reason);
        s.crew_ui.routines.panel = Some("a".into());
        let rt = runtime_with(s, DESKTOP);
        (present(&rt, "crew-routine-panel-edit"), present(&rt, "crew-routine-panel-failing-fix"))
    };
    assert_eq!(edits("app_items_invalid: Mail"), (false, true), "the one beside what is wrong");
    assert_eq!(edits("app_sign_in_needed: Mail"), (true, true), "Fix is about the app");
    assert_eq!(edits("app_unavailable: Mail"), (true, false));
}

#[test]
fn the_panel_gives_one_reason_once() {
    let shown = |last: &str| {
        let mut s = broken(6, true, "app_items_invalid: Mail");
        s.crew_ui.routines.panel = Some("a".into());
        s.crew_ui.routines.fill(RunsOf::Routine("a".into()), &json!({ "runs": [failed("r", last)] }));
        let rt = runtime_with(s, DESKTOP);
        assert!(present(&rt, "crew-routine-panel-word-r"), "the run stays, with when it was");
        rt.elements().into_iter().filter(|e| !e.exiting && e.path.contains("crew-routine-panel")).filter_map(|e| e.text).collect::<Vec<_>>()
    };
    let same = shown("app_items_invalid: Mail");
    assert_eq!(same.iter().filter(|t| t.contains("Couldn't read what's new in Mail")).count(), 1, "{same:?}");
    assert!(same.iter().any(|t| t == "Failed"));
}

/// Mia's panel over one run of each kind.
fn panel(size: (f32, f32)) -> Runtime<State> {
    let mut s = State::default();
    crew::panel_scene(&mut s);
    let mut rt = runtime_with(s, size);
    rt.settle_all();
    rt.frame(0.016);
    rt
}

#[test]
fn a_run_reads_in_a_line_and_opens_the_chat() {
    let mut rt = panel(DESKTOP);
    let rect = |rt: &Runtime<State>, key: &str| rt.elements().iter().find(|e| e.key.as_deref() == Some(key)).map(|e| e.rect);
    let done = rect(&rt, "crew-routine-panel-run-p1").expect("the run");
    assert!(done[3] < 30.0, "one line: {done:?}");
    assert!(reads(&rt, "Stopped by you") && !reads(&rt, "You stopped it"), "said once");
    tap(&mut rt, "crew-routine-panel-run-p1");
    assert_eq!(rt.state.crew.crew_page, CrewPage::Member { id: "mia".into() });
    assert!(rt.state.crew_ui.routines.panel.is_none() && !rt.state.crew_ui.about);
}

#[test]
fn on_a_phone_a_running_run_has_two_buttons_of_half_the_width() {
    let rt = panel(PHONE);
    let rect = |key: &str| rt.elements().iter().find(|e| e.key.as_deref() == Some(key)).expect(key).rect;
    let (open, stop) = (rect("crew-routine-panel-open"), rect("crew-routine-panel-stop"));
    let line = rect("crew-routine-panel-word-p0");
    assert!((open[2] - stop[2]).abs() < 0.5 && open[2] > 150.0, "{open:?} {stop:?}");
    assert_eq!((open[3], stop[3], open[1]), (44.0, 44.0, stop[1]));
    assert!((stop[0] - open[0] - open[2] - 8.0).abs() < 0.5);
    assert!(line[1] + line[3] <= open[1], "the words are over them");
}

#[test]
fn failing_checks_say_why_beside_the_count_with_the_button_that_helps() {
    for (reason, words, button) in [
        ("app_sign_in_needed: Mail", "Mail needs you to sign in", Some("Fix")),
        ("app_not_connected", "Mia no longer has this app", Some("Edit")),
        ("app_items_invalid: Mail", "Couldn't read what's new in Mail", Some("Edit")),
        ("app_unavailable: Mail", "Mail didn't answer", None),
    ] {
        for size in [DESKTOP, PHONE] {
            for (key, count) in [
                ("crew-routine-failing-a", "Within 10 minutes · 6 times today"),
                ("crew-routine-panel-failing", "Mia · Within 10 minutes · 6 times today"),
            ] {
                let mut s = broken(6, true, reason);
                s.crew_ui.routines.panel = (key == "crew-routine-panel-failing").then(|| "a".to_owned());
                let rt = runtime_with(s, size);
                assert!(reads(&rt, count), "{key} at {size:?}: {reason}");
                let line = format!("{key}-why");
                let elements = rt.elements();
                let why = elements.iter().find(|e| e.key.as_deref() == Some(line.as_str())).expect("a reason");
                assert_eq!(why.text.as_deref(), Some(words), "{key} at {size:?}");
                assert_eq!(present(&rt, &format!("{key}-fix")), button.is_some(), "{key}: {reason}");
                if let Some(button) = button {
                    assert!(reads(&rt, button), "{reason}");
                }
            }
        }
    }
}

#[test]
fn an_app_that_works_again_leaves_only_the_count() {
    let rt = runtime_with(broken(2, false, "app_unavailable: Mail"), DESKTOP);
    assert!(reads(&rt, "Within 10 minutes · 2 times today"));
    assert!(!present(&rt, "crew-routine-failing-a"));
    // A turn that failed is still news.
    let rt = runtime_with(broken(2, false, "turn_failed"), DESKTOP);
    let failed = |e: &str| e.starts_with("Within 10 minutes · Failed") && e.ends_with("Mia couldn't finish it");
    assert!(rt.elements().iter().any(|e| e.text.as_deref().is_some_and(failed)));
}

/// Ten newer runs of Mia's other routine: all her list holds.
fn busy() -> Value {
    let run = |n: usize| {
        let mut run = failed(&format!("b{n}"), "");
        run["routineId"] = json!("b");
        run["status"] = json!("succeeded");
        run["stopReason"] = Value::Null;
        run
    };
    json!({ "runs": (0..10).map(run).collect::<Vec<_>>() })
}

/// The payloads of the reads of runs so far.
fn runs_asked(s: &State) -> Vec<Value> {
    calls(s, "crew_routine_runs").into_iter().map(|call| call.1).collect()
}

#[test]
fn a_reason_that_newer_runs_pushed_out_of_the_members_list_is_read_from_the_routines_own() {
    for failing in [true, false] {
        let mut a = event("a", 6, failing);
        a["lastRun"] = json!({"runId": "r", "status": "failed", "finishedAt": crate::ids::now_ms() as i64 - 60_000});
        a["unseenFailures"] = json!(1);
        let mut s = with(&[a, routine("b")]);
        assert_eq!(runs_asked(&s), [json!({"memberId": "mia", "limit": 10})]);
        s.crew_routines_tick();
        assert_eq!(runs_asked(&s).len(), 1, "not before the member's own list is here");
        answer(&mut s, "crew_routine_runs", Ok(busy()));
        s.crew_routines_tick();
        assert_eq!(runs_asked(&s)[1..], [json!({"routineId": "a", "limit": 10})]);
        answer(&mut s, "crew_routine_runs", Ok(json!({ "runs": [failed("r", "app_sign_in_needed: Mail")] })));
        s.crew_routines_tick();
        assert_eq!(runs_asked(&s).len(), 2, "one read says it");
        let rt = runtime_with(s, DESKTOP);
        assert!(reads(&rt, "Within 10 minutes · 6 times today"));
        assert_eq!(reads(&rt, "Mail needs you to sign in"), failing);
        assert_eq!(present(&rt, "crew-routine-failing-a-fix"), failing);
    }
}

#[test]
fn a_reason_in_the_members_list_needs_no_read_of_its_own() {
    let mut s = with(&[event("a", 0, true)]);
    answer(&mut s, "crew_routine_runs", Ok(json!({ "runs": [failed("r", "app_unavailable: Mail")] })));
    s.crew_routines_tick();
    assert_eq!(runs_asked(&s).len(), 1);
}

#[test]
fn all_routines_reads_a_reason_the_weeks_runs_do_not_have() {
    let mut s = with(&[event("a", 0, true)]);
    s.open_crew_page(CrewPage::Schedule);
    s.crew_routines_tick();
    answer(&mut s, "crew_routine_runs", Ok(busy()));
    s.crew_routines_tick();
    let before = runs_asked(&s).len();
    s.crew_ui.feeds.all_routines = true;
    s.crew_routines_tick();
    assert_eq!(runs_asked(&s)[before..], [json!({"routineId": "a", "limit": 10})]);
}

#[test]
fn the_phones_job_tab_reads_runs_only_while_one_has_to_say_how_a_routine_stands() {
    let broke = |failing: bool| {
        let mut out = event("a", 0, failing);
        out["lastRun"] = json!({"runId": "r", "status": "failed", "finishedAt": crate::ids::now_ms() as i64 - 60_000});
        out["unseenFailures"] = json!(1);
        out
    };
    for (row, reads) in [(event("a", 0, false), 0), (broke(true), 1), (broke(false), 1)] {
        let mut s = State::default();
        crew::about_scene(&mut s);
        s.session.status = client::link::Status::Live;
        s.select_about_tab(AboutTab::Job);
        s.crew_routines_tick();
        frame(&mut s, &[row]);
        s.crew_routines_tick();
        assert_eq!(calls(&s, "crew_routine_runs").len(), reads);
    }
}

#[test]
fn fix_opens_the_app_the_check_named() {
    let mut s = broken(6, true, "app_sign_in_needed: Shop: mail");
    // The routine reads "mail" by id; the reason names another server.
    registry(&mut s, json!([
        {"id": "mail", "name": "Mail", "type": "http", "url": "https://mail.example.com"},
        {"id": "shop", "name": "Shop: mail", "type": "http", "url": "https://shop.example.com"},
    ]));
    s.crew_ui.routines.panel = Some("a".into());
    let mut rt = runtime_with(s, DESKTOP);
    rt.settle_all();
    tap_settled(&mut rt, "crew-routine-panel-failing-fix");
    assert_eq!(rt.state.crew.crew_page, CrewPage::Settings);
    assert_eq!(rt.state.crew_apps.sheet.as_deref(), Some("shop"));
    assert!(rt.state.crew_ui.routines.panel.is_none());

    // Renamed since: the routine's own app is the next best.
    let mut s = broken(6, true, "app_sign_in_needed: Old name");
    registry(&mut s, json!([{"id": "mail", "name": "Mail", "type": "http", "url": "https://mail.example.com"}]));
    s.fix_routine_app("mia", Some("Old name"), Some("mail"));
    assert_eq!(s.crew_apps.sheet.as_deref(), Some("mail"));
}

#[test]
fn an_app_that_works_again_is_no_failure_on_the_phones_job_tab() {
    let mut s = broken(0, false, "app_sign_in_needed: Mail");
    s.select_about_tab(AboutTab::Job);
    let rt = runtime_with(s, PHONE);
    let elements = rt.elements();
    let line = elements.iter().find(|e| e.key.as_deref() == Some("crew-routine-line-a")).expect("the row");
    assert_eq!(line.text.as_deref(), Some("Within 10 minutes"));
}

#[test]
fn fix_from_codes_crew_page_goes_to_the_crew_workspace() {
    let mut s = broken(6, true, "app_sign_in_needed: Mail");
    registry(&mut s, json!([{"id": "mail", "name": "Mail", "type": "http", "url": "https://mail.example.com"}]));
    s.crew.mode = WorkspaceMode::Code;
    s.crew.last_crew_page = CrewPage::Member { id: "leo".into() };
    let opened = chats_opened(&s);
    s.fix_routine_app("mia", Some("Mail"), None);
    assert_eq!(chats_opened(&s), opened, "the member who was last on screen stays closed");
    assert_eq!((s.crew.mode, &s.crew.crew_page), (WorkspaceMode::Crew, &CrewPage::Settings));
    assert_eq!(s.crew_apps.sheet.as_deref(), Some("mail"));
}

#[test]
fn add_an_app_from_code_opens_the_apps_page_and_starts_nobody() {
    let mut s = broken(6, true, "app_sign_in_needed: Mail");
    s.crew.mode = WorkspaceMode::Code;
    s.crew.last_crew_page = CrewPage::Member { id: "leo".into() };
    let opened = chats_opened(&s);
    s.open_crew_apps(Some("mia"));
    assert!(s.crew_apps_open(), "the page is in the Crew workspace");
    assert_eq!((s.crew_apps.tab, s.crew_apps.member.as_deref()), (Tab::All, Some("mia")));
    assert!(s.page_from_code().is_some());
    s.leave_crew_settings();
    assert_eq!(s.crew.mode, WorkspaceMode::Code, "back where it was opened");
    assert_eq!(chats_opened(&s), opened, "the member who was last on screen stays closed");
}

#[test]
fn fix_from_code_opens_the_members_abilities_and_back_returns_to_code() {
    let mut s = broken(6, true, "app_sign_in_needed: Mail");
    registry(&mut s, json!([]));
    s.crew.mode = WorkspaceMode::Code;
    s.crew.last_crew_page = CrewPage::Member { id: "leo".into() };
    s.open_crew_home();
    let opened = chats_opened(&s);
    s.fix_routine_app("mia", Some("Mail"), None);
    assert_eq!((s.crew.mode, &s.crew.crew_page), (WorkspaceMode::Crew, &CrewPage::Member { id: "mia".into() }));
    assert!(s.crew_ui.about);
    assert_eq!(s.crew_ui.about_tab, AboutTab::Abilities);
    assert_eq!(chats_opened(&s), opened + 1, "only her chat opens, and once");
    let mut rt = runtime_with(s, PHONE);
    tap_settled(&mut rt, "crew-about-back");
    assert!(present(&rt, "crew-member-head") && !rt.state.crew_ui.about);
    tap_settled(&mut rt, "crew-member-back");
    assert_eq!(rt.state.crew.mode, WorkspaceMode::Code);
    assert!(present(&rt, "code-crew-home-page"), "back where Fix was pressed");
}

#[test]
fn fix_opens_abilities_for_an_app_this_device_does_not_know() {
    let mut s = broken(6, true, "app_sign_in_needed: Mail");
    registry(&mut s, json!([]));
    let mut rt = runtime_with(s, DESKTOP);
    assert!(!present(&rt, "crew-routine-run-r"), "the row says it, and has the button");
    tap(&mut rt, "crew-routine-failing-a-fix");
    assert_eq!(rt.state.crew.crew_page, CrewPage::Member { id: "mia".into() });
    assert_eq!(rt.state.crew_ui.about_tab, AboutTab::Abilities);
}

#[test]
fn edit_opens_the_routine_to_change_and_is_not_offered_where_it_cannot_be() {
    let mut rt = runtime_with(broken(0, true, "app_tool_missing: Mail"), DESKTOP);
    tap_settled(&mut rt, "crew-routine-failing-a-fix");
    assert_eq!(dialog(&rt.state).routine.as_deref(), Some("a"));
    assert!(!present(&rt, "crew-routine-next"), "what an app brings has no next time");
    let mut s = broken(0, true, "app_tool_missing: Mail");
    s.crew.read_only = true;
    let rt = runtime_with(s, DESKTOP);
    assert!(present(&rt, "crew-routine-failing-a") && !present(&rt, "crew-routine-failing-a-fix"));
}
