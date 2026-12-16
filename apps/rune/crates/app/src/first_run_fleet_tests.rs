use client::http::HttpError;
use model::connect::{PendingHeadlessHostRequest, QuotaExceededState};
use model::setup::AuthGate;
use rune::{Env, Runtime, TextEdit};
use serde_json::json;

use crate::first_run::{Ask, Gate};
use crate::first_run_fleet::{FLEET_LOADING, TOKEN_FLEET_REFRESH_SECS, connect_request_command};
use crate::settings_troupe_connect_api::ConnectControlAsk;
use crate::settings_troupe_connect_tests::{fleet_reply, sample_session, with_remote_fleet_target};
use crate::tests::{present, tap};
use crate::{State, view};

fn token_screen() -> State {
    let mut s = State::default();
    s.first_run.gate = Gate::Ok;
    s.first_run.auth = AuthGate::Unauthorized;
    s
}

fn draw(rt: &mut Runtime<State>, at: f64) {
    rt.update_if(|_, _| true);
    rt.frame(at);
    rt.frame(at + 0.016);
}

#[test]
fn a_signed_in_token_screen_lists_the_fleet_and_opens_a_computer_in_place_of_the_refused_server() {
    let mut s = token_screen();
    with_remote_fleet_target(&mut s);
    let mut rt = Runtime::new(s, view, (1280.0, 800.0), Env::new(true, 1.0));
    draw(&mut rt, 0.0);
    assert!(present(&rt, "token-fleet-host-remote-3"), "the fleet is listed on the token screen");
    assert!(!present(&rt, "token-connect-signin"), "a signed-in user is not asked to sign in again");
    assert!(present(&rt, "access-token"), "the server token can still be entered");

    tap(&mut rt, "token-fleet-open-host-remote-3");
    let s = &mut rt.state;
    let grant = s.troupe_connect.sent_control.last().expect("a host grant is requested");
    assert!(grant.url.ends_with("/v1/grants"));
    let (seq, generation) = (s.troupe_connect.switch_seq, s.troupe_connect.model.sign_in_generation);
    s.troupe_connect_control_replied(
        ConnectControlAsk::MintHostGrant { seq, host_id: "host-remote-3".into(), generation },
        Ok(json!({ "grant": "connect_grant_jwt" })),
    );
    assert_eq!(s.session.remote_host.as_ref().map(|h| h.id.as_str()), Some("host-remote-3"));
    assert_eq!(s.first_run.auth, AuthGate::Ok, "the opened computer replaces the token screen");
    draw(&mut rt, 1.0);
    assert!(!present(&rt, "token-gate"));
}

#[test]
fn a_signed_out_token_screen_offers_connect_sign_in_and_no_fleet() {
    let mut rt = Runtime::new(token_screen(), view, (1280.0, 800.0), Env::new(true, 1.0));
    draw(&mut rt, 0.0);
    assert!(present(&rt, "token-connect-signin"));
    assert!(!present(&rt, "token-fleet"));
}

fn fleet_reads(s: &State) -> usize {
    s.troupe_connect.sent_control.iter().filter(|c| c.url.ends_with("/v1/fleet")).count()
}

fn with_temp_session_file() -> std::path::PathBuf {
    let tmp = std::env::temp_dir().join(format!("first-run-fleet-test-{}-{}", std::process::id(), crate::ids::uuid()));
    crate::remote_hosts::override_test_file(Some(tmp.join("remote").join("client.json")));
    tmp
}

fn done_with(tmp: std::path::PathBuf) {
    crate::remote_hosts::override_test_file(None);
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn a_boot_refused_by_the_server_reads_the_saved_connect_sessions_fleet_once() {
    let tmp = with_temp_session_file();
    crate::settings_troupe_connect_api::save_persisted_session(&sample_session());
    let mut s = State::default();
    s.first_run.gate = Gate::Checking;
    s.first_run.auth = AuthGate::Checking;
    s.troupe_connect_boot_with("", None);
    assert!(s.troupe_connect.model.session.is_some(), "the saved session is restored at boot");
    assert_eq!(fleet_reads(&s), 1, "boot reads the fleet");
    s.first_run_replied(Ask::Health, Ok(json!({ "status": "ok" })));
    s.first_run_replied(
        Ask::Projects { submitted: false },
        Err(HttpError::Refused { status: 401, code: "UNAUTHORIZED".into(), message: "Unauthorized".into() }),
    );
    assert_eq!(s.first_run.auth, AuthGate::Unauthorized);
    assert_eq!(fleet_reads(&s), 1, "the token screen reuses the boot's fleet read");
    done_with(tmp);
}

#[test]
fn a_refusal_with_no_fleet_read_yet_still_lists_the_fleet() {
    let mut s = State::default();
    s.first_run.gate = Gate::Checking;
    s.first_run.auth = AuthGate::Checking;
    s.troupe_connect.model.session = Some(sample_session());
    s.first_run_replied(Ask::Health, Ok(json!({ "status": "ok" })));
    s.first_run_replied(
        Ask::Projects { submitted: false },
        Err(HttpError::Refused { status: 401, code: "UNAUTHORIZED".into(), message: "Unauthorized".into() }),
    );
    assert_eq!(fleet_reads(&s), 1);
}

fn pending(id: &str) -> PendingHeadlessHostRequest {
    PendingHeadlessHostRequest {
        request_id: id.into(),
        code: String::new(),
        host_id: "host-vps".into(),
        display_name: "VPS".into(),
        created_at_ms: 0,
        expires_at_ms: u64::MAX,
    }
}

#[test]
fn the_token_screen_lists_requests_waiting_for_approval_and_approves_one() {
    let mut s = token_screen();
    s.troupe_connect.model.session = Some(sample_session());
    s.troupe_connect.model.pending_requests = vec![pending("req-1")];
    s.troupe_connect.approval_codes.insert("req-1".into(), TextEdit::new("123456"));
    let mut rt = Runtime::new(s, view, (1280.0, 800.0), Env::new(true, 1.0));
    draw(&mut rt, 0.0);
    assert!(present(&rt, "token-fleet-pending-heading"));
    assert!(present(&rt, "pending-req-1"));
    tap(&mut rt, "approve-btn-req-1");
    let sent = rt.state.troupe_connect.sent_control.last().expect("an approval is sent");
    assert!(sent.url.ends_with("/v1/host-requests/req-1/approve"), "{}", sent.url);
    assert_eq!(sent.body, Some(json!({ "code": "123456" })));
}

#[test]
fn no_waiting_requests_shows_no_approval_group() {
    let mut s = token_screen();
    s.troupe_connect.model.session = Some(sample_session());
    s.troupe_connect.fleet_read_generation = Some(s.troupe_connect.model.sign_in_generation);
    let mut rt = Runtime::new(s, view, (1280.0, 800.0), Env::new(true, 1.0));
    draw(&mut rt, 0.0);
    assert!(!present(&rt, "token-fleet-pending-heading"));
    assert!(present(&rt, "token-fleet-command"), "the empty fleet explains how to link a server");
}

#[test]
fn the_link_command_names_a_connect_server_other_than_the_default() {
    assert_eq!(
        connect_request_command("octo", "https://connect.usetroupe.dev"),
        "troupe-server connect request --for octo"
    );
    assert_eq!(
        connect_request_command("octo", "https://self.example.com"),
        "troupe-server connect request --for octo --url https://self.example.com"
    );
}

#[test]
fn token_screen_errors_are_toned_notices_and_the_quota_warning_wins() {
    let mut s = token_screen();
    s.troupe_connect.model.session = Some(sample_session());
    s.troupe_connect.model.error = Some("Connect is down".into());
    let mut rt = Runtime::new(s, view, (1280.0, 800.0), Env::new(true, 1.0));
    draw(&mut rt, 0.0);
    assert!(present(&rt, "token-fleet-error"), "a plain error is a danger notice");
    assert!(!present(&rt, "token-fleet-quota-warning"));

    rt.state.troupe_connect.model.quota_exceeded = Some(QuotaExceededState {
        plan: "free".into(),
        max_hosts: 3,
        active_hosts: 3,
        message: "Limit reached.".into(),
    });
    draw(&mut rt, 1.0);
    assert!(present(&rt, "token-fleet-quota-warning"), "the quota state is a warning notice");
    assert!(!present(&rt, "token-fleet-error"), "and stands over the error, as React's lobby does");
}

#[test]
fn the_account_row_shows_the_connect_server_and_plan() {
    let mut s = token_screen();
    s.troupe_connect.model.session = Some(sample_session());
    s.troupe_connect.fleet_read_generation = Some(s.troupe_connect.model.sign_in_generation);
    let mut rt = Runtime::new(s, view, (1280.0, 800.0), Env::new(true, 1.0));
    draw(&mut rt, 0.0);
    assert!(present(&rt, "token-fleet-connect-url"));
    assert!(present(&rt, "token-fleet-plan"));
}

#[test]
fn the_token_screen_refreshes_the_fleet_every_five_seconds_until_it_is_left() {
    let tmp = with_temp_session_file();
    let mut s = token_screen();
    s.troupe_connect.model.session = Some(sample_session());
    assert_eq!(s.first_run_token_fleet_tick(10.0), Some(10.0 + TOKEN_FLEET_REFRESH_SECS));
    assert_eq!(fleet_reads(&s), 0, "opening the screen already read it");
    assert_eq!(s.first_run_token_fleet_tick(12.0), Some(15.0), "not due yet");
    assert_eq!(fleet_reads(&s), 0);
    assert_eq!(s.first_run_token_fleet_tick(15.0), Some(20.0));
    assert_eq!(fleet_reads(&s), 1, "due: the fleet is read again");

    // Opening a computer leaves the screen: the refresh stops.
    s.first_run.auth = AuthGate::Ok;
    assert_eq!(s.first_run_token_fleet_tick(20.0), None);
    assert_eq!(fleet_reads(&s), 1);

    // Back on the screen, then signed out: it stops again.
    s.first_run.auth = AuthGate::Unauthorized;
    assert_eq!(s.first_run_token_fleet_tick(30.0), Some(35.0));
    s.troupe_connect_sign_out();
    assert_eq!(s.first_run_token_fleet_tick(40.0), None);
    assert_eq!(fleet_reads(&s), 1);
    done_with(tmp);
}

fn has_text(rt: &Runtime<State>, words: &str) -> bool {
    rt.elements().iter().any(|e| e.text.as_deref() == Some(words) && !e.exiting)
}

fn reply_fleet(s: &mut State, hosts: &[&str]) {
    let connect_url = s.troupe_connect.model.connect_url.clone();
    let (seq, generation) = (s.troupe_connect.fleet_seq, s.troupe_connect.model.sign_in_generation);
    s.troupe_connect_control_replied(ConnectControlAsk::Fleet { connect_url, seq, generation }, Ok(fleet_reply(hosts)));
}

/// #2983: after a reload the list said "0 of 3 · No computers linked yet" for seconds before
/// the real computers arrived. Until the first fleet reply it is loading, not empty.
#[test]
fn a_signed_in_fleet_shows_loading_until_its_first_read_then_lists_the_computers() {
    let tmp = with_temp_session_file();
    let mut s = token_screen();
    s.troupe_connect.model.session = Some(sample_session());
    s.first_run_token_gate_fleet();
    assert_eq!(fleet_reads(&s), 1);
    let mut rt = Runtime::new(s, view, (1280.0, 800.0), Env::new(true, 1.0));
    draw(&mut rt, 0.0);
    assert!(present(&rt, "token-fleet-loading"), "the unread list is loading");
    assert!(has_text(&rt, FLEET_LOADING));
    assert!(!present(&rt, "token-fleet-empty"), "no empty state before the first read");
    assert!(!has_text(&rt, "No computers linked yet"));
    assert!(!has_text(&rt, "0 of 3"), "no count before the first read");
    assert!(!present(&rt, "token-fleet-plan"), "no host count in the plan line either");

    reply_fleet(&mut rt.state, &["host-a", "host-b"]);
    draw(&mut rt, 1.0);
    assert!(!present(&rt, "token-fleet-loading"));
    assert!(present(&rt, "token-fleet-host-a"));
    assert!(present(&rt, "token-fleet-host-b"));
    assert!(has_text(&rt, "2 of 3"));
    assert!(has_text(&rt, "Free · 2 of 3 computers"));
    done_with(tmp);
}

#[test]
fn a_first_read_that_finds_no_computers_shows_the_empty_state() {
    let tmp = with_temp_session_file();
    let mut s = token_screen();
    s.troupe_connect.model.session = Some(sample_session());
    s.first_run_token_gate_fleet();
    reply_fleet(&mut s, &[]);
    let mut rt = Runtime::new(s, view, (1280.0, 800.0), Env::new(true, 1.0));
    draw(&mut rt, 0.0);
    assert!(!present(&rt, "token-fleet-loading"));
    assert!(has_text(&rt, "No computers linked yet"));
    assert!(has_text(&rt, "0 of 3"));
    done_with(tmp);
}

/// A failed first read leaves the list unknown: the error shows beside the loading row (the
/// 5 s refresh retries), never "0 of 3 · No computers linked yet".
#[test]
fn a_failed_first_read_shows_the_error_without_claiming_there_are_no_computers() {
    let tmp = with_temp_session_file();
    let mut s = token_screen();
    s.troupe_connect.model.session = Some(sample_session());
    s.first_run_token_gate_fleet();
    let connect_url = s.troupe_connect.model.connect_url.clone();
    let (seq, generation) = (s.troupe_connect.fleet_seq, s.troupe_connect.model.sign_in_generation);
    s.troupe_connect_control_replied(
        ConnectControlAsk::Fleet { connect_url, seq, generation },
        Err(crate::settings_troupe_connect_api::ConnectApiError {
            status: 503,
            code: None,
            message: "Connect is down".into(),
            details: None,
        }),
    );
    let mut rt = Runtime::new(s, view, (1280.0, 800.0), Env::new(true, 1.0));
    draw(&mut rt, 0.0);
    assert!(present(&rt, "token-fleet-error"));
    assert!(present(&rt, "token-fleet-loading"), "the list is still unknown");
    assert!(!present(&rt, "token-fleet-empty"));
    assert!(!has_text(&rt, "No computers linked yet"));
    assert!(!has_text(&rt, "0 of 3"));
    assert!(!present(&rt, "token-fleet-plan"));

    rt.state.troupe_connect.fleet_seq += 1;
    reply_fleet(&mut rt.state, &["host-a"]);
    draw(&mut rt, 1.0);
    assert!(!present(&rt, "token-fleet-loading"));
    assert!(present(&rt, "token-fleet-host-a"));
    assert!(has_text(&rt, "1 of 3"));
    done_with(tmp);
}

#[test]
fn signing_out_and_in_again_shows_loading_until_the_new_sessions_fleet_arrives() {
    let tmp = with_temp_session_file();
    let mut s = token_screen();
    s.troupe_connect.model.session = Some(sample_session());
    s.first_run_token_gate_fleet();
    reply_fleet(&mut s, &[]);
    assert!(s.troupe_connect_fleet_read());
    s.troupe_connect.model.bump_sign_in_generation();
    assert!(!s.troupe_connect_fleet_read(), "a new session has not read its fleet yet");
    done_with(tmp);
}
