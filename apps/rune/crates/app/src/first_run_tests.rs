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
    assert!(s.first_run.wizard.phone_card, "first run ends on Open Troupe from your phone");
    assert_eq!(s.first_run.sent.last().unwrap().0, Ask::Validate, "nothing applies before the card is answered");
    s.first_run_finish(false);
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

/// #3349: nothing else redraws the page while it waits, so the poll that handles a reply must ask
/// for the redraw. Without it "Loading..." stayed up until the window was resized.
#[test]
fn a_poll_that_handles_a_reply_redraws_so_the_token_screen_appears() {
    let refused = || Err(HttpError::Refused { status: 401, code: "UNAUTHORIZED".into(), message: "Unauthorized".into() });
    let mut rt = Runtime::new(web(), view, (1280.0, 800.0), Env::new(true, 1.0));
    let poll = |rt: &mut Runtime<State>| {
        let redraw = rt.update_if(|s, tx| crate::poll(s, 0.0, tx));
        rt.frame(0.0);
        redraw
    };
    assert!((0..20).any(|_| !poll(&mut rt)), "the app comes to rest while it waits");
    assert!(!crate::tests::present(&rt, "token-continue"), "still loading");

    rt.state.first_run_queue_reply(Ask::Health, Ok(json!({ "status": "ok" })));
    assert!(poll(&mut rt), "the health reply redraws");
    rt.state.first_run_queue_reply(Ask::Projects { submitted: false }, refused());
    assert!(poll(&mut rt), "the refused probe redraws");
    assert!(crate::tests::present(&rt, "token-continue"), "the token screen shows with no resize");

    rt.state.first_run.token = rune::TextEdit::new("wrong");
    rt.state.submit_token();
    rt.state.first_run_queue_reply(Ask::Projects { submitted: true }, refused());
    assert!(poll(&mut rt), "a wrong token redraws");
    assert_eq!(rt.state.first_run.token_error, Some(Submit::Invalid));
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
    assert!(crate::tests::present(&rt, "onboarding-privacy"));
    rt.update_if(|s, _| {
        s.privacy_fetched(crate::privacy::PrivacyFetch::Consent(1), Err(client::http::HttpError::Network("down".into())));
        true
    });
    rt.frame(0.05);
    crate::tests::tap(&mut rt, "onboarding-privacy-continue");
    assert!(crate::tests::present(&rt, "onboarding-project"));
    crate::tests::tap(&mut rt, "onboarding-skip");
    assert!(!rt.state.onboarding_shown());
    let steps: Vec<_> = rt.state.session.privacy.sent.iter().filter(|r| r.path.ends_with("/onboarding-step")).filter_map(|r| r.body.clone()).collect();
    assert_eq!(
        steps,
        [
            json!({ "step": "welcome", "outcome": "completed" }),
            json!({ "step": "agents", "outcome": "skipped" }),
            json!({ "step": "privacy", "outcome": "skipped" }),
            json!({ "step": "project", "outcome": "skipped" }),
        ]
    );
    assert!(rt.state.settings.get("onboardingCompletedAt").as_str().is_some_and(|at| at.ends_with('Z')));
}

/// The welcome step at `size`.
fn welcome(size: (f32, f32)) -> Runtime<State> {
    let mut s = connected();
    s.first_run.latched = Some(model::setup::Decision::Show);
    let mut rt = Runtime::new(s, view, size, Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.016);
    rt
}

#[test]
fn the_welcome_outline_centres_each_number_in_its_badge() {
    for size in [(1280.0, 800.0), (390.0, 844.0)] {
        let rt = welcome(size);
        let elements = rt.elements();
        for n in 1..=model::setup::OUTLINE.len() {
            let number = elements.iter().find(|e| e.text.as_deref() == Some(&n.to_string())).expect("the number");
            let key = format!("onboarding-outline-{n}");
            let badge = elements.iter().find(|e| e.key.as_deref() == Some(&key)).expect("the badge");
            let centre = |r: [f32; 4]| (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
            let ((nx, ny), (bx, by)) = (centre(number.rect), centre(badge.rect));
            assert!(number.rect[2] < badge.rect[2], "the number is its own box inside the badge");
            assert!((nx - bx).abs() <= 0.5 && (ny - by).abs() <= 0.5, "{n} at {size:?}: {nx},{ny} in a badge centred on {bx},{by}");
        }
    }
}

#[test]
fn the_project_choices_keep_their_words_inside_the_card() {
    let mut s = connected();
    s.first_run.latched = Some(model::setup::Decision::Show);
    s.onboarding_step(model::setup::PROJECT_STEP);
    let mut rt = Runtime::new(s, view, (1280.0, 800.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.016);
    let elements = rt.elements();
    for (key, detail) in [("onboarding-open", "A project already on this computer"), ("onboarding-create", "An empty folder or a template, with Git")] {
        let card = elements.iter().find(|e| e.key.as_deref() == Some(key)).expect(key).rect;
        let words = elements.iter().find(|e| e.text.as_deref() == Some(detail)).expect(detail).rect;
        assert!(words[0] + words[2] <= card[0] + card[2] - 11.5, "{detail}: {words:?} in {card:?}");
    }
    // The longer line wraps: on one line it drew past the card's padding.
    let long = elements.iter().find(|e| e.text.as_deref() == Some("An empty folder or a template, with Git")).expect("the detail").rect;
    assert_eq!(long[3], 32.0, "two 16 px lines");
}

#[test]
fn the_welcome_appearance_track_sets_the_theme() {
    let mut rt = welcome((1280.0, 800.0));
    crate::tests::tap(&mut rt, "onboarding-appearance/1");
    assert_eq!(rt.state.settings.get("appearanceMode"), &json!("light"));
    crate::tests::tap(&mut rt, "onboarding-appearance/0");
    assert_eq!(rt.state.settings.get("appearanceMode"), &json!("dark"));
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

/// The first-run screens return before the shell's overlays, so they draw the text field
/// menu themselves: a right-click on the token field opens it there.
#[test]
fn a_right_click_on_the_token_field_opens_the_text_field_menu() {
    ui::overlay::text_menu::close();
    let mut s = web();
    s.first_run.gate = Gate::Ok;
    s.first_run.auth = AuthGate::Unauthorized;
    let mut rt = Runtime::new(s, view, (1280.0, 800.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.016);
    let (x, y) = rt.find("access-token").expect("the token field");
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    rt.frame(0.032);
    rt.frame(0.048);
    let menu = format!("{}-menu", ui::overlay::text_menu::MENU);
    assert!(crate::tests::present(&rt, &menu), "the menu draws over the token screen");
    ui::overlay::text_menu::close();
}

#[test]
fn a_halt_for_the_token_brings_the_screen_back_after_a_network_error_probe() {
    let mut s = web();
    s.first_run_replied(Ask::Health, Ok(json!({ "status": "ok" })));
    s.first_run_replied(Ask::Projects { submitted: false }, Err(HttpError::Network("blip".into())));
    assert_eq!(s.first_run.auth, AuthGate::NetworkError);
    s.session.status = client::link::Status::Halted { code: "unauthorized".into(), message: "bad token".into() };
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
    s.onboarding_step(model::setup::PROJECT_STEP);
    let mut rt = Runtime::new(s, view, (1280.0, 800.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.016);
    crate::tests::tap(&mut rt, "onboarding-create");
    assert!(rt.state.overlays.is_open(crate::rail::NEW_PROJECT));
    assert!(crate::tests::present(&rt, "new-project-dialog"), "the modal draws over the onboarding screen");
    assert!(crate::tests::present(&rt, "onboarding-project"));
}


fn setup_wizard(size: (f32, f32)) -> Runtime<State> {
    let mut s = web();
    s.first_run_replied(Ask::Health, Ok(json!({ "setupRequired": true })));
    s.first_run_replied(Ask::Status, Ok(defaults()));
    crate::tests::runtime_with(s, size)
}

/// The body of the request sent last, which must be `ask`.
fn sent_body(s: &State, ask: Ask) -> serde_json::Value {
    let (last, request) = s.first_run.sent.last().expect("a request");
    assert_eq!(*last, ask);
    request.body.clone().expect("a body")
}

fn finish_wizard(s: &mut State) -> serde_json::Value {
    s.submit_wizard();
    assert!(sent_body(s, Ask::Validate).get("privacy").is_none(), "the dry run takes the server's answers alone");
    s.first_run_replied(Ask::Validate, Ok(json!({ "ok": true, "fieldErrors": {} })));
    s.first_run_finish(false);
    sent_body(s, Ask::Apply)["privacy"].clone()
}

#[test]
fn the_wizard_asks_both_privacy_questions_and_sends_the_defaults() {
    let mut rt = setup_wizard((1280.0, 1600.0));
    let shown: Vec<String> = rt.elements().into_iter().filter_map(|e| e.text).collect();
    for key in ["wizard.title", "wizard.body", "answers.usage.label", "answers.errors.label"] {
        assert!(shown.iter().any(|t| t == model::privacy::copy(key)), "{key} shows");
    }
    assert_eq!(finish_wizard(&mut rt.state), json!({ "usageStats": true, "errorReports": false }));
}

#[test]
fn the_wizards_privacy_switches_set_what_it_sends_and_lock_while_saving() {
    let mut rt = setup_wizard((390.0, 1600.0));
    crate::tests::tap(&mut rt, "setup-privacy-usage-switch");
    crate::tests::tap(&mut rt, "setup-privacy-errors-switch");
    rt.update_if(|s, _| {
        s.first_run.wizard.submitting = true;
        true
    });
    rt.frame(0.05);
    crate::tests::tap(&mut rt, "setup-privacy-usage-switch");
    rt.state.first_run.wizard.submitting = false;
    assert_eq!(finish_wizard(&mut rt.state), json!({ "usageStats": false, "errorReports": true }));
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

    // First run validates with devices view only; its last card decides writes (#2840 D15).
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
            "allowRemoteWrites": false,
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
            expected_host_id: None,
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
            expected_host_id: None,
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
    s.session.status = client::link::Status::Live;
    let auth = s.first_run.auth;
    for now in [30.0, 60.0, 90.0] {
        s.first_run_tick(now);
        s.first_run_replied(Ask::Health, Err(HttpError::Network("down".into())));
        assert_eq!(projects(&s), 1);
        assert_eq!(s.first_run.auth, auth);
        assert_eq!(s.first_run.connect_attempts, 1);
        assert_eq!(s.session.status, client::link::Status::Live);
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

#[test]
fn health_records_whether_the_host_is_a_standalone_server() {
    let mut s = web();
    s.first_run_replied(Ask::Health, Ok(json!({ "status": "ok", "standaloneServer": true })));
    assert!(s.first_run.standalone_server);
    s.first_run_replied(Ask::Health, Ok(json!({ "status": "ok" })));
    assert!(!s.first_run.standalone_server);
}

/// A right-click on a field with an error keeps the error; typing in it clears it.
#[test]
fn a_right_click_on_the_port_keeps_its_error_and_typing_clears_it() {
    ui::overlay::text_menu::close();
    let mut s = web();
    s.first_run_replied(Ask::Health, Ok(json!({ "setupRequired": true })));
    s.first_run_replied(Ask::Status, Ok(defaults()));
    s.first_run.wizard.port = rune::TextEdit::new("70000");
    s.submit_wizard();
    assert!(s.first_run.wizard.errors.contains_key("port"));
    let mut rt = Runtime::new(s, view, (1280.0, 800.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.016);
    let (x, y) = rt.find("setup-port").expect("the port field");
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    rt.frame(0.032);
    rt.frame(0.048);
    assert!(rt.state.first_run.wizard.errors.contains_key("port"), "opening the menu keeps the error");
    rt.key(rune::KeyEvent { key: rune::Key::Escape, mods: rune::Mods::default() });
    rt.frame(0.064);
    rt.key(rune::KeyEvent { key: rune::Key::Text("1".into()), mods: rune::Mods::default() });
    rt.frame(0.080);
    assert!(!rt.state.first_run.wizard.errors.contains_key("port"), "a change clears it");
    ui::overlay::text_menu::close();
}

fn apply_body(s: &State) -> serde_json::Value {
    s.first_run
        .sent
        .iter()
        .rev()
        .find(|(ask, _)| *ask == Ask::Apply)
        .and_then(|(_, request)| request.body.clone())
        .expect("the apply payload")
}

fn at_phone_card(policy: Option<&str>) -> State {
    let mut s = loaded_writable_wizard(policy);
    s.submit_wizard();
    s.first_run_replied(Ask::Validate, Ok(json!({ "ok": true, "fieldErrors": {} })));
    s
}

/// #2840 D15: "Open Troupe from your phone" replaces the writes switch. Set up lets devices make
/// changes and lands on the setup flow; Not now keeps them view only.
#[test]
fn the_phone_card_decides_remote_writes_and_the_landing() {
    let mut set_up = at_phone_card(Some("unrestricted"));
    assert!(set_up.first_run.wizard.phone_card);
    set_up.first_run_finish(true);
    assert_eq!(apply_body(&set_up)["allowRemoteWrites"], json!(true));
    assert!(set_up.first_run.wizard.open_remote_setup);
    assert_eq!(
        crate::remote_access_setup::landing_url("http://10.0.0.2:8195/#token=abc".into(), set_up.first_run.wizard.open_remote_setup),
        "http://10.0.0.2:8195/#token=abc&setup=remote-access"
    );

    let mut not_now = at_phone_card(Some("unrestricted"));
    not_now.first_run_finish(false);
    assert_eq!(apply_body(&not_now)["allowRemoteWrites"], json!(false));
    assert!(!not_now.first_run.wizard.open_remote_setup);

    // A view-only administrator policy keeps devices view only even after Set up.
    let mut view_only = at_phone_card(Some("view-only"));
    view_only.first_run_finish(true);
    assert_eq!(apply_body(&view_only)["allowRemoteWrites"], json!(false));
}

#[test]
fn an_administrator_off_policy_skips_the_phone_card() {
    let s = at_phone_card(Some("off"));
    assert!(!s.first_run.wizard.phone_card);
    assert_eq!(s.first_run.sent.last().unwrap().0, Ask::Apply);
    assert_eq!(apply_body(&s)["allowRemoteWrites"], json!(false));
}

#[test]
fn a_refused_apply_from_the_phone_card_returns_to_the_form() {
    let mut s = at_phone_card(Some("unrestricted"));
    s.first_run_finish(true);
    s.first_run_replied(Ask::Apply, Ok(json!({ "ok": false, "fieldErrors": { "port": "In use" } })));
    assert!(!s.first_run.wizard.phone_card);
    assert_eq!(s.first_run.wizard.errors.get("port").map(String::as_str), Some("In use"));
}

#[test]
fn the_wizard_has_no_writes_switch_and_the_card_draws_in_its_place() {
    let mut s = loaded_writable_wizard(Some("unrestricted"));
    s.first_run.gate = Gate::Setup;
    let mut rt = Runtime::new(s, view, (1280.0, 800.0), Env::new(true, 1.0));
    rt.frame(0.016);
    let painted: Vec<String> = rt.elements().into_iter().filter_map(|e| e.text).collect();
    assert!(!painted.iter().any(|t| t == "Let other devices make changes"));
    rt.update_if(|s, _| {
        s.first_run.wizard.phone_card = true;
        true
    });
    rt.frame(0.016);
    assert!(crate::tests::present(&rt, "first-run-phone-card"));
    let painted: Vec<String> = rt.elements().into_iter().filter_map(|e| e.text).collect();
    for words in [
        "Open Troupe from your phone",
        "Sign in with GitHub, scan a code on your phone, and allow it. Takes about a minute, or do it later in Settings.",
        "Set up",
        "Not now",
    ] {
        assert!(painted.iter().any(|t| t == words), "{words}");
    }
    crate::tests::tap(&mut rt, "first-run-phone-set-up");
    assert!(rt.state.first_run.wizard.open_remote_setup);
    assert_eq!(rt.state.first_run.sent.last().unwrap().0, Ask::Apply);
}

#[test]
fn the_update_install_confirm_draws_over_onboarding() {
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
    s.updater.phase = model::updater::Phase::Ready { version: "0.7.1".into() };
    let mut rt = Runtime::new(s, view, (1280.0, 800.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.update_if(|s, _| {
        s.updater_install_ask();
        true
    });
    rt.frame(0.016);
    // The update toast draws over onboarding, so its Install's confirm does too.
    crate::tests::tap(&mut rt, "confirm");
    assert!(rt.state.updater.toasts.install_confirmed);
}
