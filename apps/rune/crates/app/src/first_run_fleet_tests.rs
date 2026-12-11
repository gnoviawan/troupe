use client::http::HttpError;
use model::setup::AuthGate;
use rune::{Env, Runtime};
use serde_json::json;

use crate::first_run::{Ask, Gate};
use crate::settings_troupe_connect_api::ConnectControlAsk;
use crate::settings_troupe_connect_tests::{sample_session, with_remote_fleet_target};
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
    assert_eq!(s.remote_host.as_ref().map(|h| h.id.as_str()), Some("host-remote-3"));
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

#[test]
fn a_boot_refused_by_the_server_fetches_the_saved_connect_sessions_fleet() {
    let mut s = State::default();
    s.first_run.gate = Gate::Checking;
    s.first_run.auth = AuthGate::Checking;
    s.troupe_connect.model.session = Some(sample_session());
    s.first_run_replied(Ask::Health, Ok(json!({ "status": "ok" })));
    s.first_run_replied(
        Ask::Projects { submitted: false },
        Err(HttpError::Refused { status: 401, code: "UNAUTHORIZED".into(), message: "Unauthorized".into() }),
    );
    assert_eq!(s.first_run.auth, AuthGate::Unauthorized);
    assert!(
        s.troupe_connect.sent_control.iter().any(|c| c.url.ends_with("/v1/fleet")),
        "the token screen's fleet is fetched"
    );
}
