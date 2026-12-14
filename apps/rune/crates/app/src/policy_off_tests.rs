use client::http::HttpError;
use model::setup::AuthGate;
use model::setup::policy_off::{BODY, CHECKING, RETRY, TITLE, UNREACHABLE};
use rune::{Env, Runtime};
use serde_json::json;

use crate::first_run::{Ask, Gate};
use crate::policy_off_view::{ERROR_LINE, RETRY_BUTTON, SCREEN};
use crate::tests::{present, tap};
use crate::{State, view};

fn web() -> State {
    let mut s = State::default();
    s.first_run.gate = Gate::Checking;
    s.first_run.auth = AuthGate::Checking;
    s
}

fn off() -> Result<serde_json::Value, HttpError> {
    Err(HttpError::Refused { status: 403, code: "REMOTE_POLICY_OFF".into(), message: "off".into() })
}

/// A web client whose boot probe was refused by administrator policy.
fn gated() -> State {
    let mut s = web();
    s.first_run_replied(Ask::Health, Ok(json!({ "status": "ok" })));
    s.first_run_replied(Ask::Projects { submitted: false }, off());
    s
}

fn projects_asked(s: &State) -> usize {
    s.first_run.sent.iter().filter(|(ask, _)| *ask == Ask::Projects { submitted: false }).count()
}

fn shows(rt: &Runtime<State>, words: &str) -> bool {
    crate::push_tests::shows(rt, words)
}

#[test]
fn a_policy_off_boot_probe_shows_the_gate_instead_of_connecting() {
    let s = gated();
    assert_eq!(s.first_run.auth, AuthGate::PolicyOff, "not a network error");
    assert_eq!(s.first_run.connect_attempts, 0, "the app does not link while access is off");
    let mut rt = Runtime::new(s, view, (1280.0, 800.0), Env::new(true, 1.0));
    rt.frame(0.0);
    assert!(present(&rt, SCREEN));
    assert!(present(&rt, RETRY_BUTTON));
    assert!(!present(&rt, "token-continue"));
    assert!(!present(&rt, "shell-rail"));
    assert!(shows(&rt, TITLE));
    assert!(shows(&rt, BODY));
    assert!(shows(&rt, RETRY));
}

#[test]
fn try_again_shows_checking_while_the_probe_is_out_and_ignores_a_second_press() {
    let mut rt = Runtime::new(gated(), view, (1280.0, 800.0), Env::new(true, 1.0));
    rt.frame(0.0);
    tap(&mut rt, RETRY_BUTTON);
    assert!(rt.state.first_run.policy_off.checking);
    assert_eq!(projects_asked(&rt.state), 2, "the boot probe and the retry");
    assert!(shows(&rt, CHECKING));
    rt.state.policy_off_retry();
    assert_eq!(projects_asked(&rt.state), 2, "one probe at a time");
}

#[test]
fn a_retry_that_cannot_reach_the_server_says_so_and_can_be_pressed_again() {
    let mut s = gated();
    s.policy_off_retry();
    s.first_run_replied(Ask::Projects { submitted: false }, Err(HttpError::Network("down".into())));
    assert_eq!(s.first_run.auth, AuthGate::PolicyOff);
    assert!(!s.first_run.policy_off.checking);
    assert_eq!(s.first_run.policy_off.error, Some(UNREACHABLE));
    let mut rt = Runtime::new(s, view, (1280.0, 800.0), Env::new(true, 1.0));
    rt.frame(0.0);
    assert!(present(&rt, ERROR_LINE));
    assert!(shows(&rt, UNREACHABLE));
    tap(&mut rt, RETRY_BUTTON);
    assert_eq!(rt.state.first_run.policy_off.error, None, "a new check clears the line");
}

#[test]
fn a_retry_that_is_still_off_stays_without_an_error() {
    let mut s = gated();
    s.policy_off_retry();
    s.first_run_replied(Ask::Projects { submitted: false }, off());
    assert_eq!(s.first_run.auth, AuthGate::PolicyOff);
    assert_eq!(s.first_run.policy_off.error, None);
    assert!(!s.first_run.policy_off.checking);
}

#[test]
fn a_retry_that_finds_access_restored_leaves_the_gate() {
    let mut s = gated();
    s.policy_off_retry();
    s.first_run_replied(Ask::Projects { submitted: false }, Ok(json!([])));
    assert_eq!(s.first_run.auth, AuthGate::Ok);
    assert!(!s.first_run.policy_off.checking);
}

#[test]
fn a_retry_that_finds_a_token_wanted_shows_the_token_screen() {
    let mut s = gated();
    s.policy_off_retry();
    let refused = Err(HttpError::Refused { status: 401, code: "UNAUTHORIZED".into(), message: "no".into() });
    s.first_run_replied(Ask::Projects { submitted: false }, refused);
    assert_eq!(s.first_run.auth, AuthGate::Unauthorized);
}

#[test]
fn a_retry_that_finds_this_device_revoked_shows_the_token_screen() {
    let mut s = gated();
    s.policy_off_retry();
    let refused = Err(HttpError::Refused { status: 403, code: "DEVICE_REVOKED".into(), message: "no".into() });
    s.first_run_replied(Ask::Projects { submitted: false }, refused);
    assert_eq!(s.first_run.auth, AuthGate::Unauthorized);
}

#[test]
fn a_retry_that_finds_this_device_pending_lets_the_handshake_name_it() {
    let mut s = gated();
    s.policy_off_retry();
    let refused = Err(HttpError::Refused { status: 403, code: "DEVICE_PENDING".into(), message: "wait".into() });
    s.first_run_replied(Ask::Projects { submitted: false }, refused);
    assert_eq!(s.first_run.auth, AuthGate::Ok, "the link's own refusal brings the waiting screen");
    assert_eq!(s.first_run.policy_off.error, None);
}

#[test]
fn a_link_halted_for_policy_brings_the_gate_up() {
    let mut s = web();
    s.first_run_replied(Ask::Health, Ok(json!({ "status": "ok" })));
    s.first_run_replied(Ask::Projects { submitted: false }, Err(HttpError::Network("blip".into())));
    assert_eq!(s.first_run.auth, AuthGate::NetworkError);
    s.session.status = client::link::Status::Halted { code: "REMOTE_POLICY_OFF".into(), message: "off".into() };
    s.first_run_tick(0.0);
    assert_eq!(s.first_run.auth, AuthGate::PolicyOff);
}

#[test]
fn a_token_check_refused_by_policy_shows_the_gate_not_a_bad_token() {
    let mut s = web();
    s.first_run.auth = AuthGate::Unauthorized;
    s.first_run.token = rune::TextEdit::new("tok");
    s.submit_token();
    s.first_run_replied(Ask::Projects { submitted: true }, off());
    assert_eq!(s.first_run.auth, AuthGate::PolicyOff);
    assert!(!s.first_run.submitting);
    assert_eq!(s.first_run.token_error, None);
}

#[test]
fn a_restored_policy_reads_write_admission_again_without_opening_the_setup_wizard() {
    let mut s = gated();
    assert!(!s.writes_admitted(), "the boot probe refused writes while access was off");
    s.policy_off_retry();
    let healths = |s: &State| s.first_run.sent.iter().filter(|(ask, _)| *ask == Ask::Health).count();
    let before = healths(&s);
    s.first_run_replied(Ask::Projects { submitted: false }, Ok(json!([])));
    assert_eq!(healths(&s), before + 1, "/health is asked again");
    s.first_run_replied(Ask::Health, Ok(json!({ "status": "ok", "allowRemoteWrites": true, "setupRequired": true })));
    assert!(s.writes_admitted(), "writes follow the restored policy");
    assert_ne!(s.first_run.gate, Gate::Setup, "a recovered session is not sent to the setup wizard");
}

#[test]
fn a_token_refused_by_policy_is_kept_for_the_retry() {
    let mut s = web();
    s.first_run.config = Some(client::Config {
        base_url: "http://localhost".into(),
        token: Some("old".into()),
        device_id: "device".into(),
        client_instance_id: "client".into(),
        seed: 0,
        expected_host_id: None,
        host_local: None,
        device: None,
    });
    s.first_run.auth = AuthGate::Unauthorized;
    s.first_run.token = rune::TextEdit::new("entered");
    s.submit_token();
    s.first_run_replied(Ask::Projects { submitted: true }, off());
    let token = s.first_run.config.as_ref().and_then(|c| c.token.clone());
    assert_eq!(token.as_deref(), Some("entered"), "Try again probes with the token the user entered");
    // Access returns but the entered token is wrong: the token screen says so.
    s.policy_off_retry();
    let unauthorized = Err(HttpError::Refused { status: 401, code: "UNAUTHORIZED".into(), message: "no".into() });
    s.first_run_replied(Ask::Projects { submitted: false }, unauthorized);
    assert_eq!(s.first_run.auth, AuthGate::Unauthorized);
    assert_eq!(s.first_run.token_error, Some(model::setup::Submit::Invalid));
}

#[test]
fn a_retry_that_lands_on_the_token_screen_reads_write_admission_again_without_an_error() {
    let mut s = gated();
    s.policy_off_retry();
    let healths = |s: &State| s.first_run.sent.iter().filter(|(ask, _)| *ask == Ask::Health).count();
    let before = healths(&s);
    let unauthorized = Err(HttpError::Refused { status: 401, code: "UNAUTHORIZED".into(), message: "no".into() });
    s.first_run_replied(Ask::Projects { submitted: false }, unauthorized);
    assert_eq!(s.first_run.token_error, None, "no token was entered, so none was rejected");
    assert_eq!(healths(&s), before + 1, "/health is asked again");
    s.first_run_replied(Ask::Health, Ok(json!({ "status": "ok", "allowRemoteWrites": true, "setupRequired": true })));
    assert!(s.writes_admitted());
    assert_ne!(s.first_run.gate, Gate::Setup);
}
