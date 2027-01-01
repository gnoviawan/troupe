//! The crash queue and the chat open times, up to the request the host gets.

use std::sync::Arc;

use client::http::{HttpError, HttpRequest};
use client::ws::Output;
use model::crew::{MemberChat, WorkspaceMode};
use serde_json::{Value, json};

use super::{ClientReport, MAX_UNSENT, REPORT_AFTER_SECS, RETRY_SECS, UNSENT_CRASHES_KEY};
use crate::State;
use crate::ids::now_ms;
use crate::push_tests::MemoryStore;
use crate::tests::{runtime_with, showing_alpha, with_history};

const DAY_MS: f64 = 24.0 * 60.0 * 60.0 * 1000.0;

/// The desktop's crash file (`logs::crash_text`).
fn crash_file(message: &str, age_ms: f64) -> String {
    let at = chrono::DateTime::from_timestamp_millis((now_ms() - age_ms) as i64).expect("a date").to_rfc3339();
    format!(
        "Troupe closed unexpectedly\n\nVersion: 0.8.0\nOS: linux x86_64\nTime: {at}\n\nMessage:\npanicked at crates/app/src/view.rs:12:5:\n{message}\n\nBacktrace:\n   0: troupe_app::view\n             at ./crates/app/src/view.rs:12:5\n"
    )
}

fn state(store: &Arc<MemoryStore>) -> State {
    let mut s = State::default();
    s.push.store = store.clone();
    s
}

fn sent(s: &State) -> &[HttpRequest] {
    &s.client_reports.sent
}

fn messages(s: &State) -> Vec<String> {
    let of = |r: &HttpRequest| r.body.as_ref().and_then(|body| body["message"].as_str()).unwrap_or_default().to_owned();
    sent(s).iter().map(of).collect()
}

/// The host's answer to the report sent last.
fn answer(s: &mut State, result: Result<Value, HttpError>) {
    let id = sent(s).last().and_then(|r| r.body.as_ref()).and_then(|body| body["reportId"].as_str()).expect("a crash report").to_owned();
    s.client_reported(ClientReport::Crash(id), result);
}

fn refused(status: u16, code: &str) -> HttpError {
    HttpError::Refused { status, code: code.into(), message: "no".into() }
}

#[test]
fn a_crash_goes_to_the_host_once_its_prompt_closes() {
    let store = Arc::new(MemoryStore::default());
    let mut s = state(&store);
    s.offer_crash(crash_file("boom", 5_000.0), None);
    s.client_reports_tick(0.0);
    assert!(sent(&s).is_empty(), "not while the prompt is up");

    s.dismiss_crash();
    s.client_reports_tick(1.0);
    assert_eq!(sent(&s).len(), 1);
    let request = &sent(&s)[0];
    assert_eq!(request.path, "/log/frontend-error");
    let body = request.body.as_ref().expect("a body");
    assert_eq!(body["level"], "error");
    assert_eq!(body["client"], "rune-desktop");
    assert_eq!(body["source"], "rune.panic");
    assert_eq!(body["message"], "boom");
    assert_eq!(body["location"], "crates/app/src/view.rs:12:5");
    assert!(body["stack"].as_str().is_some_and(|stack| stack.starts_with("   0: troupe_app::view")), "{body}");
    assert_eq!(body["version"], "0.8.0", "the build that crashed, not this one");
    assert_eq!(body["os"], "linux");
    let age = body["ageMs"].as_f64().expect("an age");
    assert!((4_000.0..60_000.0).contains(&age), "the host dates the crash by its age: {age}");

    answer(&mut s, Ok(Value::Null));
    s.client_reports_tick(1_000.0);
    assert_eq!(sent(&s).len(), 1, "sent once");
    assert_eq!(store.get_raw(UNSENT_CRASHES_KEY), None);
}

#[test]
fn a_crash_waits_for_an_offline_host_across_a_restart_and_keeps_its_id() {
    let store = Arc::new(MemoryStore::default());
    let mut s = state(&store);
    s.report_crash_file(&crash_file("boom", 0.0), false);
    s.client_reports_tick(0.0);
    let first = sent(&s)[0].body.as_ref().expect("a body")["reportId"].clone();
    answer(&mut s, Err(HttpError::Network("offline".into())));
    assert_eq!(s.client_reports_tick(1.0), Some(RETRY_SECS), "no burst while the host is away");
    assert_eq!(sent(&s).len(), 1);
    s.client_reports_tick(RETRY_SECS);
    assert_eq!(sent(&s).len(), 2);

    let mut next = state(&store);
    next.client_reports_tick(0.0);
    assert_eq!(messages(&next), ["boom"]);
    assert_eq!(sent(&next)[0].body.as_ref().expect("a body")["reportId"], first, "the host can tell a repeat");
}

#[test]
fn a_crash_that_an_older_app_stored_goes_without_a_version() {
    let store = Arc::new(MemoryStore::default());
    state(&store).report_crash_file(&crash_file("boom", 0.0), false);
    let kept = store.get_raw(UNSENT_CRASHES_KEY).expect("the crash");
    let mut kept: Value = serde_json::from_str(&kept).expect("json");
    let crash = kept[0].as_object_mut().expect("a crash");
    assert_eq!(crash.remove("version"), Some(json!("0.8.0")));
    assert_eq!(crash.remove("os"), Some(json!("linux")));
    store.insert_raw(UNSENT_CRASHES_KEY, &kept.to_string());

    let mut s = state(&store);
    s.client_reports_tick(0.0);
    assert_eq!(messages(&s), ["boom"]);
    let body = sent(&s)[0].body.as_ref().expect("a body");
    assert_eq!((&body["version"], &body["os"]), (&Value::Null, &Value::Null));
}

#[test]
fn only_a_refusal_that_can_change_keeps_the_crash() {
    for (error, kept) in [
        (refused(429, "RATE_LIMITED"), true),
        (refused(401, "UNAUTHORIZED"), true),
        (refused(403, "E2EE_ONLY"), true),
        (refused(503, "UNAVAILABLE"), true),
        (refused(403, "FORBIDDEN"), false),
        (refused(400, "INVALID_LOG"), false),
    ] {
        let store = Arc::new(MemoryStore::default());
        let mut s = state(&store);
        s.report_crash_file(&crash_file("boom", 0.0), false);
        s.client_reports_tick(0.0);
        answer(&mut s, Err(error.clone()));
        s.client_reports_tick(RETRY_SECS);
        assert_eq!(sent(&s).len(), if kept { 2 } else { 1 }, "{error:?}");
    }
}

#[test]
fn a_crash_goes_only_to_the_host_the_window_showed() {
    let store = Arc::new(MemoryStore::default());
    let mut s = state(&store);
    let home = s.host_switcher.active_host_id.clone();
    s.report_crash_file(&crash_file("boom", 0.0), false);
    s.host_switcher.active_host_id = "another-computer".into();
    s.client_reports_tick(0.0);
    assert!(sent(&s).is_empty());
    s.host_switcher.active_host_id = home;
    s.client_reports_tick(1.0);
    assert_eq!(messages(&s), ["boom"]);
}

#[test]
fn a_crash_dated_ahead_of_the_clock_is_dropped() {
    let store = Arc::new(MemoryStore::default());
    let mut s = state(&store);
    s.report_crash_file(&crash_file("boom", -60.0 * 60.0 * 1000.0), false);
    s.client_reports_tick(0.0);
    assert!(sent(&s).is_empty(), "nobody knows whether it came before the choice to send");
    assert_eq!(store.get_raw(UNSENT_CRASHES_KEY), None);
}

#[test]
fn two_parked_computers_keep_each_others_crashes() {
    let store = Arc::new(MemoryStore::default());
    let (mut first, mut second) = (state(&store), state(&store));
    second.host_switcher.active_host_id = "another-computer".into();
    first.client_reports_tick(0.0);
    second.client_reports_tick(0.0);
    first.report_crash_file(&crash_file("first", 0.0), false);
    second.report_crash_file(&crash_file("second", 0.0), false);
    second.client_reports_tick(1.0);
    assert_eq!(messages(&second), ["second"]);
    answer(&mut second, Ok(Value::Null));

    let mut next = state(&store);
    next.client_reports_tick(0.0);
    assert_eq!(messages(&next), ["first"]);
}

#[test]
fn a_store_that_refuses_writes_does_not_send_an_answered_crash_again() {
    let store = Arc::new(MemoryStore::default());
    let mut s = state(&store);
    s.report_crash_file(&crash_file("one", 0.0), false);
    s.report_crash_file(&crash_file("two", 0.0), false);
    store.set_fail_writes(true);
    s.client_reports_tick(0.0);
    answer(&mut s, Ok(Value::Null));
    assert_eq!(s.client_reports_tick(1.0), Some(RETRY_SECS), "no burst while the store refuses");
    assert_eq!(messages(&s), ["one"]);
    s.client_reports_tick(RETRY_SECS);
    answer(&mut s, Ok(Value::Null));
    for minute in 2..6 {
        s.client_reports_tick(f64::from(minute) * RETRY_SECS);
    }
    assert_eq!(messages(&s), ["one", "two"], "each went once");
}

#[test]
fn a_malformed_stored_entry_does_not_hide_the_others() {
    let store = Arc::new(MemoryStore::default());
    state(&store).report_crash_file(&crash_file("boom", 0.0), false);
    let kept = store.get_raw(UNSENT_CRASHES_KEY).expect("the crash");
    store.insert_raw(UNSENT_CRASHES_KEY, &kept.replacen('[', "[null,{},", 1));
    let mut s = state(&store);
    s.client_reports_tick(0.0);
    assert_eq!(messages(&s), ["boom"]);
}

#[test]
fn old_and_surplus_crashes_are_dropped() {
    let store = Arc::new(MemoryStore::default());
    let mut s = state(&store);
    s.report_crash_file(&crash_file("last week", 8.0 * DAY_MS), false);
    s.client_reports_tick(0.0);
    assert!(sent(&s).is_empty());
    assert_eq!(store.get_raw(UNSENT_CRASHES_KEY), None);

    for n in 0..=MAX_UNSENT {
        s.report_crash_file(&crash_file(&format!("boom {n}"), 0.0), false);
    }
    s.client_reports_tick(0.0);
    assert_eq!(messages(&s), ["boom 1"], "the oldest made room");
}

fn asked(s: &mut State, session_id: &str) {
    s.session.chat.drawn.borrow_mut().clear();
    s.chat_open_asked(session_id);
}

#[test]
fn quick_chat_opens_travel_in_one_request() {
    let mut s = state(&Arc::default());
    for id in ["chat-1", "chat-2"] {
        asked(&mut s, id);
        s.session.chat.opens.shown(id);
        s.session.chat.opens.shown(id);
    }
    asked(&mut s, "never-shown");
    s.session.chat.opens.shown("another-chat");
    assert_eq!(s.client_reports_tick(0.0), Some(REPORT_AFTER_SECS));
    assert!(sent(&s).is_empty());

    assert_eq!(s.client_reports_tick(REPORT_AFTER_SECS), None);
    assert_eq!(sent(&s).len(), 1);
    assert_eq!(sent(&s)[0].path, "/api/telemetry/chats-opened");
    let body = sent(&s)[0].body.as_ref().expect("a body");
    assert_eq!(body["client"], "rune-desktop");
    assert_eq!(body["latencies_ms"].as_array().map(Vec::len), Some(2), "{body}");
    assert!(body["version"].as_str().is_some_and(|version| version.split('.').count() == 3), "{body}");
    assert_eq!(body["os"], std::env::consts::OS);
    s.client_reports_tick(2.0 * REPORT_AFTER_SECS);
    assert_eq!(sent(&s).len(), 1, "nothing new, no request");
}

#[test]
fn an_open_that_took_over_a_minute_is_not_a_latency() {
    let mut s = state(&Arc::default());
    s.session.chat.opens.ask("chat-1", now_ms() - 61_000.0);
    s.session.chat.opens.shown("chat-1");
    s.session.chat.opens.ask("chat-1", now_ms() - 1_000.0);
    s.session.chat.opens.shown("chat-1");
    let latencies = s.session.chat.opens.latencies.borrow().clone();
    assert_eq!(latencies.len(), 1, "{latencies:?}");
    assert!((1_000.0..2_000.0).contains(&latencies[0]), "{latencies:?}");
}

fn is_timed(s: &State) -> bool {
    s.session.chat.opens.is_waiting_for("chat-9")
}

#[test]
fn a_press_on_a_needs_you_pill_or_a_link_counts_and_a_route_that_comes_back_does_not() {
    let mut s = showing_alpha();
    s.open_needs_you("p-a", Some("chat-9"));
    assert!(is_timed(&s));

    for (load, counts) in [("navigate", true), ("reload", false), ("back_forward", false)] {
        let mut s = showing_alpha();
        s.chat_route_start("#/c/chat-9");
        s.chat_route_linked(load);
        assert_eq!(is_timed(&s), counts, "{load}");
    }

    let mut s = showing_alpha();
    s.show_chat("chat-9");
    assert!(!is_timed(&s));
}

#[test]
fn a_press_on_a_crew_member_is_timed_and_a_page_that_comes_back_is_not() {
    let timed = |s: &State| s.session.chat.opens.is_waiting_for("crew-mia");
    let mut s = State::default();
    crate::crew::simple_scene(&mut s);
    s.switch_workspace(WorkspaceMode::Code);
    s.switch_workspace(WorkspaceMode::Crew);
    assert!(matches!(s.crew.member_chat, MemberChat::Opening { .. }), "Mia's page came back");
    assert!(!timed(&s), "nobody pressed Mia");
    s.open_crew_member("mia");
    assert!(timed(&s));
    s.open_crew_about("mia");
    assert!(!timed(&s), "About is drawn in place of her chat");
    s.open_crew_member("mia");
    s.crew.members.iter_mut().find(|m| m.id != "mia").expect("someone else").chat_id = None;
    let other = s.crew.members.iter().find(|m| m.id != "mia").expect("someone else").id.clone();
    s.open_crew_member(&other);
    assert!(!timed(&s), "one without a chat was pressed instead");

    let mut s = State::default();
    crate::crew::code_expanded_scene(&mut s);
    s.open_code_crew_member("mia");
    assert!(timed(&s));
}

#[test]
fn a_chat_opened_from_the_rail_is_timed_until_its_messages_draw() {
    let mut s = showing_alpha();
    for call in [8, 9] {
        s.apply(Output::Reply { call, result: Ok(None) });
    }
    s.open_chat("chat-1");
    let mut rt = runtime_with(s, (1280.0, 800.0));
    assert!(rt.state.session.chat.opens.latencies.borrow().is_empty(), "its messages are not here yet");
    rt.update_if(|s, _| {
        s.install_chat("chat-1", json!({ "agentId": "agent-1", "turnActive": false, "projectId": "p-a", "cwd": "/w/alpha" }));
        with_history(s, "chat-1");
        true
    });
    rt.frame(0.05);
    rt.frame(0.1);
    assert_eq!(rt.state.session.chat.opens.latencies.borrow().len(), 1);

    rt.update_if(|s, _| {
        s.open_chat("chat-1");
        true
    });
    rt.frame(0.15);
    assert_eq!(rt.state.session.chat.opens.latencies.borrow().len(), 1, "it is on screen already");
}
