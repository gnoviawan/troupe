use client::Config;
use client::http::HttpError;
use model::setup::{AuthGate, Submit};
use rune::{Env, Runtime};
use serde_json::json;

use crate::first_run::{Ask, Gate};
use crate::tests::connected;
use crate::{State, view};

fn web() -> State {
    let mut s = State::default();
    s.first_run.gate = Gate::Checking;
    s.first_run.auth = AuthGate::Checking;
    s
}

fn asked(s: &State) -> Vec<Ask> {
    s.first_run.sent.iter().map(|(a, _)| a.clone()).collect()
}

fn defaults() -> serde_json::Value {
    json!({ "setupRequired": true, "defaults": { "host": "0.0.0.0", "port": 8080, "sessionsDir": "/s", "projectsFile": "/p.json", "allowRemoteWrites": false, "updateChannel": "stable", "updateIntervalSecs": 21600 } })
}

#[test]
fn a_server_in_setup_mode_shows_the_wizard_and_the_answers_go_through_its_dry_run() {
    let mut s = web();
    s.first_run_replied(Ask::Health, Ok(json!({ "status": "ok", "setupRequired": true })));
    assert_eq!(s.first_run.gate, Gate::Setup);
    assert_eq!(asked(&s), [Ask::Status]);
    s.first_run_replied(Ask::Status, Ok(defaults()));
    assert_eq!(s.first_run.wizard.port.text, "8080");
    s.first_run.wizard.port = rune::TextEdit::new("70000");
    s.submit_wizard();
    assert_eq!(s.first_run.wizard.errors.get("port").map(String::as_str), Some("Enter a whole number between 1 and 65535."));
    assert_eq!(asked(&s), [Ask::Status], "nothing is sent with a bad port");
    s.first_run.wizard.port = rune::TextEdit::new("8195");
    s.submit_wizard();
    let (ask, request) = s.first_run.sent.last().cloned().unwrap();
    assert_eq!(ask, Ask::Validate);
    assert_eq!(request.body.as_ref().unwrap()["port"], json!(8195), "a whole number, as the server's u16 takes it");
    s.first_run_replied(Ask::Validate, Ok(json!({ "ok": true, "fieldErrors": {} })));
    assert_eq!(s.first_run.sent.last().unwrap().0, Ask::Apply);
    s.first_run_replied(Ask::Apply, Ok(json!({ "ok": true, "host": "0.0.0.0", "port": 8195, "webAuthToken": "secret" })));
    let applied = s.first_run.wizard.applied.clone().expect("applied");
    assert_eq!((applied.port, applied.token.as_deref()), (8195, Some("secret")));
}

#[test]
fn the_wizard_shows_the_servers_field_errors() {
    let mut s = web();
    s.first_run_replied(Ask::Health, Ok(json!({ "setupRequired": true })));
    s.first_run_replied(Ask::Status, Ok(defaults()));
    s.submit_wizard();
    s.first_run_replied(Ask::Validate, Ok(json!({ "ok": false, "fieldErrors": { "sessionsDir": "Not a folder" } })));
    assert!(!s.first_run.wizard.submitting);
    assert_eq!(s.first_run.wizard.errors.get("sessionsDir").map(String::as_str), Some("Not a folder"));
}

#[test]
fn a_refused_boot_probe_shows_the_token_screen_and_a_wrong_token_says_so() {
    let mut s = web();
    s.first_run_replied(Ask::Health, Ok(json!({ "status": "ok", "allowRemoteWrites": true })));
    assert_eq!((s.first_run.gate, asked(&s).last().cloned()), (Gate::Ok, Some(Ask::Projects { submitted: false })));
    let refused = || Err(HttpError::Refused { status: 401, code: "UNAUTHORIZED".into(), message: "Unauthorized".into() });
    s.first_run_replied(Ask::Projects { submitted: false }, refused());
    assert_eq!(s.first_run.auth, AuthGate::Unauthorized);
    s.submit_token();
    assert_eq!(s.first_run.token_error, Some(Submit::Empty));
    s.first_run.token = rune::TextEdit::new("  wrong ");
    s.submit_token();
    assert_eq!(asked(&s).last(), Some(&Ask::Projects { submitted: true }));
    s.first_run_replied(Ask::Projects { submitted: true }, refused());
    assert_eq!(s.first_run.token_error, Some(Submit::Invalid));
    assert_eq!(s.first_run.auth, AuthGate::Unauthorized);
    s.first_run.token = rune::TextEdit::new("right");
    s.submit_token();
    s.first_run_replied(Ask::Projects { submitted: true }, Ok(json!([])));
    assert_eq!(s.first_run.auth, AuthGate::Ok);
}

#[test]
fn health_retries_then_opens_the_app() {
    let mut s = web();
    for _ in 0..4 {
        s.first_run_replied(Ask::Health, Err(HttpError::Network("down".into())));
        assert_eq!(s.first_run.gate, Gate::Checking);
    }
    s.first_run_replied(Ask::Health, Err(HttpError::Network("down".into())));
    assert_eq!(s.first_run.gate, Gate::Ok);
}

#[test]
fn a_first_run_with_no_projects_shows_onboarding_and_skip_lands_on_the_workspace() {
    let mut s = connected();
    for call in 1..=5 {
        s.apply(crate::tests::read_reply(call, serde_json::Value::Null));
    }
    s.apply(client::ws::Output::WatchState {
        watch: troupe_protocol::ws::WsWatchName::Projects,
        scope: String::new(),
        state: json!({ "projects": [], "defaultProjectId": null }),
    });
    s.first_run_tick(0.0);
    assert!(s.onboarding_shown());
    let mut rt = Runtime::new(s, view, (1280.0, 800.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.016);
    crate::tests::tap(&mut rt, "onboarding-start");
    crate::tests::tap(&mut rt, "onboarding-later");
    assert!(crate::tests::present(&rt, "onboarding-project"));
    crate::tests::tap(&mut rt, "onboarding-skip");
    assert!(!rt.state.onboarding_shown());
    assert!(rt.state.settings.get("onboardingCompletedAt").as_str().is_some_and(|at| at.ends_with('Z')));
}

#[test]
fn the_token_screen_and_the_wizard_draw_in_place_of_the_shell() {
    let mut s = web();
    s.first_run_replied(Ask::Health, Ok(json!({ "setupRequired": true })));
    s.first_run_replied(Ask::Status, Ok(defaults()));
    let mut rt = Runtime::new(s, view, (1280.0, 800.0), Env::new(true, 1.0));
    rt.frame(0.0);
    assert!(crate::tests::present(&rt, "setup-start"));
    assert!(!crate::tests::present(&rt, "shell-rail"));
    let mut s = web();
    s.first_run.gate = Gate::Ok;
    s.first_run.auth = AuthGate::Unauthorized;
    let mut rt = Runtime::new(s, view, (1280.0, 800.0), Env::new(true, 1.0));
    rt.frame(0.0);
    assert!(crate::tests::present(&rt, "token-continue"));
    assert!(!crate::tests::present(&rt, "shell-rail"));
}

mod hash {
    use crate::first_run::{HashStep, hash_step};

    /// One settled frame of the router with the page at `hash` while the app's route shows
    /// `route`; `None` for a frame whose page is still on an overlay's entry.
    fn frame(seen: &mut Option<String>, hash: &str, route: &str, settled: bool) -> HashStep {
        hash_step(seen, hash, settled, route)
    }

    #[test]
    fn a_route_changed_while_a_dialog_closes_is_not_undone_by_the_stale_entry() {
        let mut seen = None;
        assert_eq!(frame(&mut seen, "#/snapshots", "#/snapshots", true), HashStep::Stay);
        // The restore dialog is open: its entry carries the page's hash.
        assert_eq!(frame(&mut seen, "#/snapshots", "#/snapshots", false), HashStep::Stay);
        // Restore closes it and returns to the workspace in one frame; the back step has not
        // landed yet, then lands on the entry before the dialog, still at #/snapshots.
        assert_eq!(frame(&mut seen, "#/snapshots", "#/", false), HashStep::Stay);
        assert_eq!(frame(&mut seen, "#/snapshots", "#/", true), HashStep::Write);
        assert_eq!(frame(&mut seen, "#/", "#/", true), HashStep::Stay);
    }

    #[test]
    fn the_drawers_routes_hold_from_either_hash() {
        // Snapshots from the drawer while the page is at #/.
        let mut seen = Some("#/".to_owned());
        assert_eq!(frame(&mut seen, "#/", "#/snapshots", false), HashStep::Stay);
        assert_eq!(frame(&mut seen, "#/", "#/snapshots", true), HashStep::Write);
        assert_eq!(frame(&mut seen, "#/snapshots", "#/snapshots", true), HashStep::Stay);
        // A project picked in the drawer on the snapshots page goes back to the workspace.
        assert_eq!(frame(&mut seen, "#/snapshots", "#/", false), HashStep::Stay);
        assert_eq!(frame(&mut seen, "#/snapshots", "#/", true), HashStep::Write);
        assert_eq!(frame(&mut seen, "#/", "#/", true), HashStep::Stay);
    }

    #[test]
    fn a_hash_the_user_types_moves_the_route() {
        let mut seen = None;
        assert_eq!(frame(&mut seen, "#/", "#/", true), HashStep::Stay);
        assert_eq!(frame(&mut seen, "#/snapshots", "#/", true), HashStep::Follow("#/snapshots".into()));
    }

    #[test]
    fn a_token_landing_mid_session_is_taken_and_taken_off_the_url() {
        let mut seen = Some("#/".to_owned());
        assert_eq!(frame(&mut seen, "#token=a%2Bb", "#/", true), HashStep::Token("a+b".into()));
        assert_eq!(seen.as_deref(), Some("#/"));
    }
}

#[test]
fn a_halt_for_the_token_brings_the_screen_back_after_a_network_error_probe() {
    let mut s = web();
    s.first_run_replied(Ask::Health, Ok(json!({ "status": "ok" })));
    s.first_run_replied(Ask::Projects { submitted: false }, Err(HttpError::Network("blip".into())));
    assert_eq!(s.first_run.auth, AuthGate::NetworkError);
    s.status = client::link::Status::Halted { code: "unauthorized".into(), message: "bad token".into() };
    s.first_run_tick(0.0);
    assert_eq!(s.first_run.auth, AuthGate::Unauthorized);
}

#[test]
fn return_while_a_token_is_verifying_says_nothing() {
    let mut s = web();
    s.first_run.auth = AuthGate::Unauthorized;
    s.first_run.token = rune::TextEdit::new("tok");
    s.submit_token();
    let sent = s.first_run.sent.len();
    s.submit_token();
    assert_eq!(s.first_run.token_error, None);
    assert_eq!(s.first_run.sent.len(), sent, "one check at a time");
}

#[test]
fn the_project_steps_choices_open_the_new_project_modal_over_onboarding() {
    let mut s = connected();
    for call in 1..=5 {
        s.apply(crate::tests::read_reply(call, serde_json::Value::Null));
    }
    s.apply(client::ws::Output::WatchState {
        watch: troupe_protocol::ws::WsWatchName::Projects,
        scope: String::new(),
        state: json!({ "projects": [], "defaultProjectId": null }),
    });
    s.first_run_tick(0.0);
    s.onboarding_step(2);
    let mut rt = Runtime::new(s, view, (1280.0, 800.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.016);
    crate::tests::tap(&mut rt, "onboarding-create");
    assert!(rt.state.overlays.is_open(crate::rail::NEW_PROJECT));
    assert!(crate::tests::present(&rt, "new-project-dialog"), "the modal draws over the onboarding screen");
    assert!(crate::tests::present(&rt, "onboarding-project"));
}


fn writable_status() -> serde_json::Value {
    json!({ "defaults": { "host": "0.0.0.0", "port": 8080, "sessionsDir": "/s", "projectsFile": "/p.json", "allowRemoteWrites": true, "updateChannel": "stable", "updateIntervalSecs": 21600 } })
}

fn loaded_writable_wizard(policy: Option<&str>) -> State {
    let mut s = web();
    s.first_run.remote_policy = policy.map(str::to_owned);
    s.first_run_replied(Ask::Status, Ok(writable_status()));
    assert!(s.first_run.wizard.answers.is_some());
    s
}

fn validate_body(s: &mut State) -> serde_json::Value {
    s.submit_wizard();
    s.first_run
        .sent
        .iter()
        .find(|(ask, _)| *ask == Ask::Validate)
        .and_then(|(_, request)| request.body.clone())
        .expect("the wizard validation payload")
}

#[test]
fn resolved_policy_coerces_the_wizard_display_and_literal_submitted_payload() {
    let mut off = loaded_writable_wizard(Some("off"));
    let answers = off.first_run.wizard.answers.as_ref().expect("off answers");
    assert_eq!(answers.host, "127.0.0.1");
    assert!(!answers.allow_remote_writes);
    assert_eq!(
        validate_body(&mut off),
        json!({
            "host": "127.0.0.1",
            "port": 8080,
            "sessionsDir": "/s",
            "projectsFile": "/p.json",
            "allowRemoteWrites": false,
            "updateChannel": "stable",
            "updateIntervalSecs": 21600
        })
    );

    let mut view_only = loaded_writable_wizard(Some("view-only"));
    let answers = view_only.first_run.wizard.answers.as_ref().expect("view-only answers");
    assert_eq!(answers.host, "0.0.0.0");
    assert!(!answers.allow_remote_writes);
    assert_eq!(
        validate_body(&mut view_only),
        json!({
            "host": "0.0.0.0",
            "port": 8080,
            "sessionsDir": "/s",
            "projectsFile": "/p.json",
            "allowRemoteWrites": false,
            "updateChannel": "stable",
            "updateIntervalSecs": 21600
        })
    );

    let mut unresolved = loaded_writable_wizard(None);
    let answers = unresolved.first_run.wizard.answers.as_ref().expect("unresolved answers");
    assert_eq!(answers.host, "0.0.0.0");
    assert!(answers.allow_remote_writes);
    assert_eq!(
        validate_body(&mut unresolved),
        json!({
            "host": "0.0.0.0",
            "port": 8080,
            "sessionsDir": "/s",
            "projectsFile": "/p.json",
            "allowRemoteWrites": true,
            "updateChannel": "stable",
            "updateIntervalSecs": 21600
        })
    );
}

#[test]
fn a_later_confirmed_policy_coerces_already_loaded_answers() {
    let mut s = loaded_writable_wizard(None);
    assert!(s.first_run.wizard.answers.as_ref().is_some_and(|a| a.allow_remote_writes));
    s.first_run_replied(Ask::Health, Ok(json!({ "status": "ok", "remotePolicy": "view-only", "allowRemoteWrites": false })));
    let answers = s.first_run.wizard.answers.as_ref().expect("answers");
    assert_eq!(answers.host, "0.0.0.0");
    assert!(!answers.allow_remote_writes);
}

#[test]
fn administrator_remote_policy_states() {
    let mut s = web();
    assert!(!s.remote_controls_allowed());
    assert!(!s.remote_writes_allowed());
    assert_eq!(s.remote_policy_message(), "");
    for (policy, controls, writes, message) in [
        ("off", false, false, "Turned off by your administrator"),
        ("view-only", true, false, "Limited to view-only by your administrator"),
        ("unrestricted", true, true, ""),
    ] {
        s.first_run_replied(Ask::Health, Ok(json!({"status":"ok", "remotePolicy":policy})));
        assert_eq!(s.remote_controls_allowed(), controls);
        assert_eq!(s.remote_writes_allowed(), writes);
        assert_eq!(s.remote_policy_message(), message);
    }
}


#[test]
fn health_recovery_keeps_the_startup_connection() {
    let mut s = State::default();
    s.first_run_start(
        Config {
            base_url: "http://127.0.0.1:9".into(),
            token: Some("boot-token".into()),
            device_id: "device".into(),
            client_instance_id: "client".into(),
            seed: 0,
            host_local: None,
            device: None,
        },
        std::sync::Arc::new(|| {}),
    );
    for _ in 0..5 {
        s.first_run_replied(Ask::Health, Err(HttpError::Network("down".into())));
    }
    let projects = |s: &State| asked(s).iter().filter(|ask| **ask == Ask::Projects { submitted: false }).count();
    assert_eq!(projects(&s), 1, "the startup timeout probes the token once");
    s.first_run_replied(Ask::Projects { submitted: false }, Err(HttpError::Network("down".into())));
    assert_eq!(s.first_run.connect_attempts, 1, "the shell opened its one startup link");
    let projects_before_recovery = projects(&s);
    s.first_run_tick(30.0);
    s.first_run_replied(Ask::Health, Ok(json!({ "status": "ok", "remotePolicy": "view-only", "allowRemoteWrites": false })));
    assert_eq!(projects(&s), projects_before_recovery, "health recovery does not repeat the boot probe");
    assert_eq!(s.first_run.connect_attempts, 1, "health recovery does not replace the live startup link");
    assert_eq!(s.first_run.remote_policy.as_deref(), Some("view-only"));
    assert_eq!(s.first_run.writes, model::setup::Writes::Refused);
}

#[test]
fn failed_health_retries_preserve_the_live_startup_connection() {
    let mut s = State::default();
    s.first_run_start(
        Config {
            base_url: "http://127.0.0.1:9".into(),
            token: Some("boot-token".into()),
            device_id: "device".into(),
            client_instance_id: "client".into(),
            seed: 0,
            host_local: None,
            device: None,
        },
        std::sync::Arc::new(|| {}),
    );
    for _ in 0..5 {
        s.first_run_replied(Ask::Health, Err(HttpError::Network("down".into())));
    }
    let projects = |s: &State| asked(s).iter().filter(|ask| **ask == Ask::Projects { submitted: false }).count();
    assert_eq!(projects(&s), 1, "the startup timeout probes the token once");
    s.first_run_replied(Ask::Projects { submitted: false }, Err(HttpError::Network("down".into())));
    assert_eq!(s.first_run.connect_attempts, 1, "the shell opened its one startup link");
    s.status = client::link::Status::Live;
    let auth = s.first_run.auth;
    for now in [30.0, 60.0, 90.0] {
        s.first_run_tick(now);
        s.first_run_replied(Ask::Health, Err(HttpError::Network("down".into())));
        assert_eq!(projects(&s), 1);
        assert_eq!(s.first_run.auth, auth);
        assert_eq!(s.first_run.connect_attempts, 1);
        assert_eq!(s.status, client::link::Status::Live);
    }
}

#[test]
fn policy_retry_resolves_after_startup_timeout() {
    let mut s = web();
    for _ in 0..5 {
        s.first_run_replied(Ask::Health, Err(HttpError::Network("down".into())));
    }
    assert!(!s.remote_controls_allowed());
    assert!(!s.remote_writes_allowed());
    assert_eq!(s.remote_policy_message(), "");
    let health_requests = asked(&s).iter().filter(|ask| **ask == Ask::Health).count();
    s.first_run_tick(29.0);
    assert_eq!(asked(&s).iter().filter(|ask| **ask == Ask::Health).count(), health_requests);
    s.first_run_tick(30.0);
    assert_eq!(asked(&s).iter().filter(|ask| **ask == Ask::Health).count(), health_requests + 1);
    s.first_run_replied(Ask::Health, Ok(json!({"status":"ok"})));
    assert!(s.remote_controls_allowed());
    assert!(s.remote_writes_allowed());
}
