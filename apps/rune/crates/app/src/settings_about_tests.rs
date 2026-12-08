use client::Config;
use client::http::{HttpError, Method};
use client::ws::Command;
use model::setup::Writes;
use rune::Runtime;
use serde_json::json;
use troupe_protocol::ws::WsRequestType;

use crate::State;
use crate::first_run::{Ask, Gate};
use crate::settings_server::{AboutFetch, Load};
use crate::tests::{loaded, present, runtime_with, tap};

fn settle(rt: &mut Runtime<State>) {
    rt.frame(0.016);
    rt.frame(0.032);
}

fn about(size: (f32, f32), web: bool) -> Runtime<State> {
    let mut s = loaded();
    if web {
        s.first_run.remote_policy = Some("unrestricted".into());
        s.first_run.gate = Gate::Ok;
        s.first_run.writes = Writes::Admitted;
    }
    let mut rt = runtime_with(s, (size.0, size.1.max(2400.0)));
    rt.update_if(|s, _| {
        s.open_settings(Some("about"));
        true
    });
    settle(&mut rt);
    rt
}

fn label_of(rt: &Runtime<State>, key: &str) -> Option<String> {
    rt.elements()
        .iter()
        .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
        .and_then(|e| e.label.clone())
}

fn shows(rt: &Runtime<State>, words: &str) -> bool {
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .filter_map(|e| e.text)
        .any(|t| t.contains(words))
}

fn last_sent(rt: &Runtime<State>) -> Option<(AboutFetch, Method, String)> {
    rt.state
        .about
        .sent
        .last()
        .map(|(tag, r)| (tag.clone(), r.method, r.path.clone()))
}

fn reply(rt: &mut Runtime<State>, tag: AboutFetch, result: Result<serde_json::Value, HttpError>) {
    rt.update_if(move |s, _| {
        s.about_fetched(tag.clone(), result.clone());
        true
    });
    settle(rt);
}

fn config(host: &str) -> serde_json::Value {
    json!({
        "config": {
            "host": host,
            "port": 8195,
            "sessionsDir": "/srv/sessions",
            "projectsFile": "/srv/projects.json",
            "allowRemoteWrites": false,
            "updateChannel": "nightly",
            "updateIntervalSecs": 21600
        },
        "lanHost": "192.168.1.4"
    })
}

#[test]
fn desktop_about_names_the_build_version_not_the_crate_placeholder() {
    crate::settings_about::set_build_version("9.8.7");
    let rt = about((1280.0, 800.0), false);
    let label = label_of(&rt, "check-updates").expect("the version card");
    assert_eq!(label, "Troupe v9.8.7");
    assert!(
        !shows(&rt, "0.0.1"),
        "the troupe-app crate placeholder is never shown"
    );
    assert!(shows(&rt, "Check for updates automatically"));
    assert!(present(&rt, "auto-update"));
    assert!(
        !rt.state
            .about
            .sent
            .iter()
            .any(|(tag, _)| *tag == AboutFetch::ServerConfig),
        "the desktop reads no server settings"
    );
    assert!(!present(&rt, "server-card"));
}

#[test]
fn the_automatic_check_switch_writes_the_setting() {
    let mut rt = about((1280.0, 800.0), false);
    tap(&mut rt, "auto-update-switch");
    assert_eq!(rt.state.settings.get("autoUpdateEnabled"), &json!(false));
    assert!(!rt.state.automatic_checks_on());
}

#[test]
fn report_a_bug_in_about_opens_the_report_dialog() {
    let mut rt = about((1280.0, 800.0), false);
    assert_eq!(
        label_of(&rt, "report-bug-button").as_deref(),
        Some("Report a bug")
    );
    tap(&mut rt, "report-bug-button");
    assert!(
        rt.state.overlays.is_open(crate::bug_report::KEY),
        "the real dialog, not a stub toast"
    );
    assert!(
        !rt.state
            .toasts
            .visible()
            .iter()
            .any(|t| t.description.as_deref() == Some("Not in the Rune client yet"))
    );
}

#[test]
fn the_application_log_row_copies_the_server_log_on_the_web() {
    let mut rt = about((1280.0, 800.0), true);
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    assert!(present(&rt, "application-log"));
    assert!(
        present(&rt, "logs-notice"),
        "the web says where the log lives"
    );
    tap(&mut rt, "copy-log-button");
    assert_eq!(
        last_sent(&rt),
        Some((AboutFetch::CopyLog, Method::Post, "/log/diagnostics".into()))
    );
    let context = json!({ "appVersion": "0.6.0", "os": "linux", "arch": "x86_64", "channel": "nightly", "runId": "r", "collectedAt": "now", "logAvailable": true, "logTruncated": false, "logTail": "line one\n" });
    reply(&mut rt, AboutFetch::CopyLog, Ok(context));
    rt.update_if(|s, tx| {
        s.about_tick(tx);
        true
    });
    assert!(
        rt.state
            .toasts
            .visible()
            .iter()
            .any(|t| t.title == "Log contents copied")
    );
    assert_eq!(
        clipboard.text().as_deref().map(String::as_str),
        Some("line one\n")
    );
    assert!(!rt.state.about.copying_log);
}

#[test]
fn an_empty_server_log_says_it_could_not_copy() {
    let mut rt = about((1280.0, 800.0), true);
    tap(&mut rt, "copy-log-button");
    reply(
        &mut rt,
        AboutFetch::CopyLog,
        Err(HttpError::Network("down".into())),
    );
    assert!(
        rt.state
            .toasts
            .visible()
            .iter()
            .any(|t| t.title == "Could not copy the log")
    );
}

#[test]
fn web_about_loads_the_server_settings_and_draws_the_connect_qr() {
    let mut rt = about((1280.0, 800.0), true);
    assert_eq!(
        last_sent(&rt),
        Some((
            AboutFetch::ServerConfig,
            Method::Get,
            "/server/config".into()
        ))
    );
    assert!(present(&rt, "server-config-loading"));
    assert!(present(&rt, "server-restart-notice"));
    reply(&mut rt, AboutFetch::ServerConfig, Ok(config("0.0.0.0")));
    assert_eq!(rt.state.about.load, Load::Ready);
    for key in [
        "server-host-row",
        "server-port-row",
        "server-remote-writes-row",
        "server-channel-row",
        "server-save",
        "server-qr",
        "server-qr-access-row",
    ] {
        assert!(present(&rt, key), "{key}");
    }
    assert_eq!(
        pairing_payloads(&rt),
        vec![json!({ "access": "view-only" })]
    );
    assert!(
        rt.state.about.share.is_none(),
        "the card does not build a share URL"
    );
    assert!(
        !shows(&rt, "This server is bound to localhost only"),
        "the loopback share sentence stays off this card"
    );
    assert!(shows(&rt, "Nightly"), "the release channel");
    assert!(rt.state.about.qr.is_none());
}

fn pairing_payloads(rt: &Runtime<State>) -> Vec<serde_json::Value> {
    rt.state
        .sync
        .sent
        .iter()
        .filter_map(|cmd| match cmd {
            Command::Call {
                kind: WsRequestType::PairingCreate,
                payload,
                ledgered,
                ..
            } => {
                assert!(*ledgered, "pairing.create carries a command id");
                Some(payload.clone())
            }
            _ => None,
        })
        .collect()
}

fn token_web_about_with_policy(writes: Writes, policy: Option<&str>) -> Runtime<State> {
    let mut s = loaded();
    s.first_run.remote_policy = policy.map(str::to_owned);
    s.first_run.gate = Gate::Ok;
    s.first_run.writes = writes;
    s.first_run.config = Some(Config {
        base_url: "http://192.168.1.4:8195".into(),
        token: Some("stored-test-token".into()),
        device_id: "device".into(),
        client_instance_id: "client".into(),
        seed: 0,
        host_local: None,
        device: None,
    });
    let mut rt = runtime_with(s, (1280.0, 800.0));
    rt.update_if(|s, _| {
        s.open_settings(Some("about"));
        true
    });
    settle(&mut rt);
    rt
}

fn token_web_about(writes: Writes) -> Runtime<State> {
    token_web_about_with_policy(writes, Some("unrestricted"))
}

fn assert_connect(rt: &Runtime<State>) {
    assert_eq!(rt.state.about.load, Load::Ready);
    assert!(
        rt.state.about.config.is_some(),
        "the server form still loads"
    );
    assert!(
        rt.state.about.share.is_none(),
        "the card does not build a share URL"
    );
    assert!(
        rt.state.about.qr.is_none(),
        "the card does not draw a token QR"
    );
    assert!(
        !pairing_payloads(rt).is_empty(),
        "the card calls pairing.create"
    );
    for key in ["server-qr", "server-qr-card", "server-qr-access-row"] {
        assert!(present(rt, key), "{key}");
    }
    assert!(shows(rt, "Connect another device"));
    assert!(shows(rt, "Access"));
    assert!(
        !shows(rt, "stored-test-token"),
        "the token is never visible text"
    );
    assert!(
        present(rt, "server-card"),
        "the client keeps the server form"
    );
}

fn assert_disabled_connect(rt: &Runtime<State>) {
    assert_eq!(rt.state.about.load, Load::Ready);
    assert!(
        rt.state.about.config.is_some(),
        "the server form still loads"
    );
    assert!(
        rt.state.about.share.is_none(),
        "a disabled panel builds no share URL"
    );
    assert!(
        rt.state.about.qr.is_none(),
        "a disabled panel builds no QR bitmap"
    );
    for key in ["server-qr-card", "server-qr-policy", "server-copy-link"] {
        assert!(present(rt, key), "{key}");
    }
    assert!(shows(rt, "Connect another device"));
    assert!(shows(rt, "Turned off by your administrator"));
    assert!(shows(rt, "Copy link"));
    assert!(
        present(rt, "server-card"),
        "the client keeps the server form"
    );
}

#[test]
fn a_read_only_web_client_still_gets_the_connect_qr_and_copy_link() {
    let mut rt = token_web_about(Writes::Refused);
    reply(&mut rt, AboutFetch::ServerConfig, Ok(config("0.0.0.0")));
    assert_connect(&rt);
}

#[test]
fn a_client_whose_write_probe_timed_out_still_gets_the_connect_qr_and_copy_link() {
    let mut rt = token_web_about(Writes::TimedOut);
    reply(&mut rt, AboutFetch::ServerConfig, Ok(config("0.0.0.0")));
    assert_connect(&rt);
}

#[test]
fn view_only_policy_shows_the_connect_qr_with_the_administrator_notice() {
    let mut rt = token_web_about_with_policy(Writes::Refused, Some("view-only"));
    reply(&mut rt, AboutFetch::ServerConfig, Ok(config("0.0.0.0")));
    assert_connect(&rt);
    assert_eq!(
        pairing_payloads(&rt),
        vec![json!({ "access": "view-only" })]
    );
    assert!(!rt.state.about.allow_writes);
}

#[test]
fn off_policy_shows_the_disabled_connect_panel() {
    let mut rt = token_web_about_with_policy(Writes::Refused, Some("off"));
    reply(&mut rt, AboutFetch::ServerConfig, Ok(config("0.0.0.0")));
    assert_disabled_connect(&rt);
    assert!(
        pairing_payloads(&rt).is_empty(),
        "an off policy does not call pairing.create"
    );
}

#[test]
fn unresolved_policy_shows_the_same_disabled_connect_panel() {
    let mut rt = token_web_about_with_policy(Writes::TimedOut, None);
    reply(&mut rt, AboutFetch::ServerConfig, Ok(config("0.0.0.0")));
    assert_eq!(rt.state.about.load, Load::Ready);
    assert!(rt.state.about.share.is_none());
    assert!(
        pairing_payloads(&rt).is_empty(),
        "pairing waits until the policy is known"
    );
    assert!(present(&rt, "server-qr-checking"));
    let named = rt
        .elements()
        .iter()
        .any(|e| !e.exiting && e.label.as_deref() == Some("Checking remote access policy"));
    assert!(named, "the wait names the policy check");
    assert!(!shows(&rt, "Turned off by your administrator"));
    assert!(!shows(&rt, "This server is bound to localhost only"));
}

fn admitted_about_with_connect_link() -> Runtime<State> {
    let mut rt = token_web_about(Writes::Admitted);
    reply(&mut rt, AboutFetch::ServerConfig, Ok(config("0.0.0.0")));
    assert!(
        !pairing_payloads(&rt).is_empty(),
        "the admitted client asks for a pairing code"
    );
    rt
}

fn assert_connect_link_kept(rt: &Runtime<State>, writes: Writes) {
    assert_eq!(rt.state.first_run.writes, writes);
    assert!(
        !pairing_payloads(rt).is_empty(),
        "write admission does not drop the pairing request"
    );
    assert!(
        rt.state.about.share.is_none(),
        "write admission does not build a share URL"
    );
}

#[test]
fn refused_write_admission_keeps_the_connect_link_and_qr() {
    let mut rt = admitted_about_with_connect_link();
    rt.update_if(|s, _| {
        s.first_run_replied(
            Ask::Health,
            Ok(json!({ "status": "ok", "allowRemoteWrites": false })),
        );
        true
    });
    assert_connect_link_kept(&rt, Writes::Refused);
}

#[test]
fn timed_out_write_admission_keeps_the_connect_link_and_qr() {
    let mut rt = admitted_about_with_connect_link();
    for _ in 0..5 {
        rt.update_if(|s, _| {
            s.first_run_replied(Ask::Health, Err(HttpError::Network("down".into())));
            true
        });
    }
    assert_connect_link_kept(&rt, Writes::TimedOut);
}

#[test]
fn a_failed_config_reload_clears_the_connect_link_and_qr() {
    let mut rt = admitted_about_with_connect_link();
    rt.update_if(|s, _| {
        s.load_server_config();
        true
    });
    reply(
        &mut rt,
        AboutFetch::ServerConfig,
        Err(HttpError::Network("down".into())),
    );
    assert_eq!(rt.state.about.load, Load::Failed);
    assert!(
        rt.state.about.share.is_none(),
        "a failed reload clears the token-bearing share URL"
    );
    assert!(
        rt.state.about.qr.is_none(),
        "a failed reload clears the pairing QR bitmap"
    );
}

#[test]
fn a_second_about_open_while_server_settings_load_sends_no_second_load() {
    let mut rt = about((1280.0, 800.0), true);
    assert_eq!(rt.state.about.sent.len(), 3);
    assert_eq!(rt.state.about.load, Load::Loading);
    rt.update_if(|s, _| {
        s.about_opened();
        true
    });
    assert_eq!(
        rt.state.about.sent.len(),
        3,
        "the load already in flight is not replaced"
    );
    assert_eq!(rt.state.about.load, Load::Loading);
}

#[test]
fn a_loopback_server_explains_why_there_is_no_qr() {
    let mut rt = about((390.0, 844.0), true);
    reply(&mut rt, AboutFetch::ServerConfig, Ok(config("127.0.0.1")));
    assert!(!present(&rt, "server-qr-unavailable"));
    assert!(!shows(&rt, "This server is bound to localhost only"));
    assert_eq!(
        pairing_payloads(&rt).len(),
        1,
        "loopback still calls pairing.create"
    );
    assert!(
        !present(&rt, "server-remote-writes-row"),
        "remote writes are asked only off loopback"
    );
    assert!(rt.state.about.qr.is_none());
}

#[test]
fn a_failed_load_offers_try_again() {
    let mut rt = about((1280.0, 800.0), true);
    reply(
        &mut rt,
        AboutFetch::ServerConfig,
        Err(HttpError::Network("down".into())),
    );
    assert!(shows(&rt, "Could not load the server settings."));
    let before = rt.state.about.sent.len();
    tap(&mut rt, "server-retry");
    assert_eq!(rt.state.about.sent.len(), before + 1);
    assert_eq!(rt.state.about.load, Load::Loading);
}

#[test]
fn save_and_restart_posts_the_answers_and_hands_off_to_the_restart_screen() {
    let mut rt = about((1280.0, 800.0), true);
    reply(&mut rt, AboutFetch::ServerConfig, Ok(config("127.0.0.1")));
    rt.update_if(|s, _| {
        s.first_run.wizard.port = rune::TextEdit::new("99999");
        true
    });
    tap(&mut rt, "server-save");
    assert_eq!(
        rt.state
            .first_run
            .wizard
            .errors
            .get("port")
            .map(String::as_str),
        Some("Enter a whole number between 1 and 65535.")
    );
    assert_eq!(
        last_sent(&rt).map(|(tag, ..)| tag),
        Some(AboutFetch::ServerConfig),
        "nothing posted"
    );
    rt.update_if(|s, _| {
        s.first_run.wizard.port = rune::TextEdit::new("8196");
        s.wizard_edited("port");
        s.submit_server_config();
        true
    });
    let (tag, request) = rt.state.about.sent.last().cloned().expect("a save");
    assert_eq!(
        (tag, request.method, request.path.as_str()),
        (AboutFetch::Apply, Method::Post, "/server/config")
    );
    assert_eq!(
        request.body.as_ref().map(|b| b["port"].clone()),
        Some(json!(8196)),
        "a whole number, as the server's u16 wants"
    );
    assert!(rt.state.first_run.wizard.submitting);
    let sent = rt.state.about.sent.len();
    rt.update_if(|s, _| {
        s.about_opened();
        true
    });
    assert_eq!(
        rt.state.about.sent.len(),
        sent,
        "reopening About mid-save does not reload the form"
    );
    reply(
        &mut rt,
        AboutFetch::Apply,
        Ok(json!({ "ok": false, "fieldErrors": { "sessionsDir": "Not a folder." } })),
    );
    assert_eq!(
        rt.state
            .first_run
            .wizard
            .errors
            .get("sessionsDir")
            .map(String::as_str),
        Some("Not a folder.")
    );
    assert!(
        present(&rt, "server-sessions-dir"),
        "the Advanced card opens to show the error"
    );
    rt.update_if(|s, _| {
        s.submit_server_config();
        true
    });
    reply(
        &mut rt,
        AboutFetch::Apply,
        Ok(json!({ "host": "127.0.0.1", "port": 8196 })),
    );
    assert!(
        present(&rt, "setup-restarting"),
        "the restart screen takes over"
    );
}
