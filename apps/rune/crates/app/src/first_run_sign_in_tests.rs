//! The access token screen's Troupe Connect sign-in failures (`WebTokenGateScreen.tsx`).

use model::setup::AuthGate;
use model::setup::sign_in::COULD_NOT_REACH_CONNECT;
use rune::{Env, Runtime};

use crate::first_run::Gate;
use crate::tests::{present, tap};
use crate::{State, view};

const BLOCKED: &str = "This browser blocked session storage, so sign-in to https://connect.example could not finish. Allow site storage and try again.";

fn gate() -> Runtime<State> {
    let mut s = State::default();
    s.first_run.gate = Gate::Ok;
    s.first_run.auth = AuthGate::Unauthorized;
    let mut rt = Runtime::new(s, view, (1280.0, 800.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

fn shows(rt: &Runtime<State>, words: &str) -> bool {
    crate::push_tests::shows(rt, words)
}

/// Records a sign-in failure and draws the screen again.
fn fail(rt: &mut Runtime<State>, code: Option<&str>, message: &str) {
    let message = message.to_owned();
    let code = code.map(str::to_owned);
    rt.update_if(move |s, _| {
        s.troupe_connect.model.record_failure(code.as_deref(), &message, None);
        true
    });
    rt.frame(0.016);
}

#[test]
fn a_blocked_storage_failure_shows_its_message_under_the_form() {
    let mut rt = gate();
    tap(&mut rt, "token-connect-signin");
    assert!(rt.state.first_run.sign_in_pressed);
    fail(&mut rt, Some("OAUTH_ORIGIN_UNAVAILABLE"), BLOCKED);
    assert!(present(&rt, "token-error"));
    assert!(shows(&rt, BLOCKED));
}

#[test]
fn a_failure_with_no_message_is_could_not_reach_troupe_connect() {
    let mut rt = gate();
    rt.state.first_run_sign_in();
    fail(&mut rt, None, "");
    assert!(shows(&rt, COULD_NOT_REACH_CONNECT));
}

#[test]
fn an_error_from_another_screen_is_not_shown_before_sign_in_was_pressed() {
    let mut rt = gate();
    fail(&mut rt, None, "Failed to link this computer");
    assert!(!present(&rt, "token-error"));
}

#[test]
fn pressing_sign_in_clears_a_token_error_and_a_token_submit_clears_the_sign_in_one() {
    let mut s = State::default();
    s.first_run.auth = AuthGate::Unauthorized;
    s.first_run.token_error = Some(model::setup::Submit::Invalid);
    s.first_run_sign_in();
    assert_eq!(s.first_run.token_error, None);
    s.troupe_connect.model.record_failure(None, BLOCKED, None);
    assert_eq!(s.first_run_sign_in_error().as_deref(), Some(BLOCKED));
    s.first_run.token = rune::TextEdit::new("tok");
    s.submit_token();
    assert_eq!(s.first_run_sign_in_error(), None);
}

#[test]
fn a_signed_in_screen_leaves_the_error_to_the_fleet_card() {
    let mut s = State::default();
    s.first_run.auth = AuthGate::Unauthorized;
    s.first_run_sign_in();
    s.troupe_connect.model.record_failure(None, BLOCKED, None);
    s.troupe_connect.model.session = Some(crate::settings_troupe_connect_tests::sample_session());
    assert_eq!(s.first_run_sign_in_error(), None);
}
