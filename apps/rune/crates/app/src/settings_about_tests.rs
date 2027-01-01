use client::http::{HttpError, Method};
use client::Config;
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
    rt.elements().iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting).and_then(|e| e.label.clone())
}

fn shows(rt: &Runtime<State>, words: &str) -> bool {
    rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text).any(|t| t.contains(words))
}

fn last_sent(rt: &Runtime<State>) -> Option<(AboutFetch, Method, String)> {
    rt.state.about.sent.last().map(|(tag, r)| (tag.clone(), r.method, r.path.clone()))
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
    assert!(!shows(&rt, "0.0.1"), "the troupe-app crate placeholder is never shown");
    assert!(shows(&rt, "Check for updates automatically"));
    assert!(present(&rt, "auto-update"));
    assert!(!rt.state.about.sent.iter().any(|(tag, _)| *tag == AboutFetch::ServerConfig), "the desktop reads no server settings");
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
    assert_eq!(label_of(&rt, "report-bug-button").as_deref(), Some("Report a bug"));
    tap(&mut rt, "report-bug-button");
    assert!(rt.state.overlays.is_open(crate::bug_report::KEY), "the real dialog, not a stub toast");
    assert!(!rt.state.toasts.visible().iter().any(|t| t.title == "Report a bug"), "no toast stands in for the dialog");
}

#[test]
fn the_application_log_row_copies_the_server_log_on_the_web() {
    let mut rt = about((1280.0, 800.0), true);
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    assert!(present(&rt, "application-log"));
    assert!(present(&rt, "logs-notice"), "the web says where the log lives");
    tap(&mut rt, "copy-log-button");
    assert_eq!(last_sent(&rt), Some((AboutFetch::CopyLog, Method::Post, "/log/diagnostics".into())));
    let context = json!({ "appVersion": "0.6.0", "os": "linux", "arch": "x86_64", "channel": "nightly", "runId": "r", "collectedAt": "now", "logAvailable": true, "logTruncated": false, "logTail": "line one\n" });
    reply(&mut rt, AboutFetch::CopyLog, Ok(context));
    rt.update_if(|s, tx| {
        s.about_tick(tx);
        true
    });
    assert!(rt.state.toasts.visible().is_empty(), "the button says it, not a toast");
    assert_eq!(rt.state.copy_words(super::COPY_LOG, "Copy").0, "Copied");
    assert_eq!(clipboard.text().as_deref().map(String::as_str), Some("line one\n"));
    assert!(!rt.state.about.copying_log);
}

#[test]
fn an_empty_server_log_says_it_could_not_copy() {
    let mut rt = about((1280.0, 800.0), true);
    tap(&mut rt, "copy-log-button");
    reply(&mut rt, AboutFetch::CopyLog, Err(HttpError::Network("down".into())));
    assert!(rt.state.toasts.visible().iter().any(|t| t.title == "Could not copy the log"));
}

fn pairing_creates(rt: &Runtime<State>) -> Vec<serde_json::Value> {
    rt.state
        .session.sync
        .sent
        .iter()
        .filter_map(|cmd| match cmd {
            Command::Call { kind: WsRequestType::PairingCreate, payload, .. } => Some(payload.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn web_about_loads_the_server_settings_and_links_to_remote_access() {
    let mut rt = about((1280.0, 800.0), true);
    assert_eq!(last_sent(&rt), Some((AboutFetch::ServerConfig, Method::Get, "/server/config".into())));
    assert!(present(&rt, "server-config-loading"));
    assert!(present(&rt, "server-restart-notice"));
    reply(&mut rt, AboutFetch::ServerConfig, Ok(config("0.0.0.0")));
    assert_eq!(rt.state.about.load, Load::Ready);
    for key in ["server-host-row", "server-port-row", "server-who-can-connect", "server-channel-row", "server-save"] {
        assert!(present(&rt, key), "{key}");
    }
    assert!(shows(&rt, "Nightly"), "the release channel");
    // #2840 spec section 8: the writes switch, the QR card and the devices left About.
    assert!(shows(&rt, "Devices and access are in Remote access."));
    for gone in ["server-remote-writes-row", "server-qr", "server-qr-card", "paired-devices", "tunnel-address"] {
        assert!(!present(&rt, gone), "{gone} left About");
    }
    assert!(pairing_creates(&rt).is_empty(), "About mints no pairing code");
    tap(&mut rt, "server-who-can-connect-link");
    settle(&mut rt);
    assert_eq!(rt.state.settings_page().id, crate::settings_remote_access::PAGE);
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
        expected_host_id: None,
        host_local: None,
        device: None,
    });
    let mut rt = runtime_with(s, (1280.0, 800.0));
    // Pairing lives in Remote access > Add a device > Pair without GitHub (#2840).
    rt.update_if(|s, _| {
        s.open_settings(Some(crate::settings_remote_access::PAGE));
        s.remote_access_open_sheet();
        s.remote_access_choose(crate::settings_remote_access::AddChoice::Pair);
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
    assert!(rt.state.about.config.is_some(), "the server form still loads");
    assert!(rt.state.about.share.is_none(), "no reusable #token= share link is built");
    assert!(rt.state.about.qr.is_none(), "no token-link QR bitmap is built");
    assert!(!pairing_creates(rt).is_empty(), "the card pairs through pairing.create");
    for key in ["remote-access-pair-panel", "device-trust-access-row"] {
        assert!(present(rt, key), "{key}");
    }
    assert!(shows(rt, "Pair without GitHub"));
    assert!(!shows(rt, "stored-test-token"), "the token is never visible text");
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
fn view_only_policy_pairs_view_only_from_the_connect_card() {
    let mut rt = token_web_about_with_policy(Writes::Refused, Some("view-only"));
    reply(&mut rt, AboutFetch::ServerConfig, Ok(config("0.0.0.0")));
    assert_connect(&rt);
    assert_eq!(pairing_creates(&rt), vec![json!({ "access": "view-only" })]);
    assert!(!rt.state.about.allow_writes);
}

#[test]
fn off_policy_shows_the_disabled_connect_panel() {
    let mut rt = token_web_about_with_policy(Writes::Refused, Some("off"));
    reply(&mut rt, AboutFetch::ServerConfig, Ok(config("0.0.0.0")));
    assert!(rt.state.about.share.is_none());
    assert!(pairing_creates(&rt).is_empty(), "no pairing.create under an off policy");
    for key in ["remote-access-pair-panel", "device-trust-pairing-policy-off", "device-trust-pairing-copy", "device-trust-policy-off"] {
        assert!(present(&rt, key), "{key}");
    }
    assert!(shows(&rt, "Turned off by your administrator"));
    assert!(shows(&rt, "Your administrator turned off remote access."));
}

#[test]
fn unresolved_policy_defers_pairing_in_the_connect_card() {
    let mut rt = token_web_about_with_policy(Writes::TimedOut, None);
    reply(&mut rt, AboutFetch::ServerConfig, Ok(config("0.0.0.0")));
    assert!(rt.state.about.share.is_none());
    assert!(pairing_creates(&rt).is_empty(), "no pairing.create until the policy resolves");
    assert!(present(&rt, "device-trust-pairing-unresolved"));
    assert!(!shows(&rt, "Turned off by your administrator"));
    assert!(!shows(&rt, "This server is bound to localhost only"));
}

fn admitted_about_with_connect_link() -> Runtime<State> {
    let mut rt = token_web_about(Writes::Admitted);
    reply(&mut rt, AboutFetch::ServerConfig, Ok(config("0.0.0.0")));
    assert!(rt.state.device_trust.pairing_open, "the admitted client has a live pairing panel");
    rt
}

fn assert_connect_link_kept(rt: &Runtime<State>, writes: Writes) {
    assert_eq!(rt.state.first_run.writes, writes);
    assert!(rt.state.device_trust.pairing_open, "write admission does not remove the pairing panel");
    assert!(rt.state.about.share.is_none(), "nor brings back a reusable share link");
}

#[test]
fn refused_write_admission_keeps_the_connect_link_and_qr() {
    let mut rt = admitted_about_with_connect_link();
    rt.update_if(|s, _| {
        s.first_run_replied(Ask::Health, Ok(json!({ "status": "ok", "allowRemoteWrites": false })));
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
    reply(&mut rt, AboutFetch::ServerConfig, Err(HttpError::Network("down".into())));
    assert_eq!(rt.state.about.load, Load::Failed);
    assert!(rt.state.about.share.is_none(), "no token-bearing share URL");
    assert!(rt.state.about.qr.is_none(), "no token-link QR bitmap");
}

#[test]
fn a_second_about_open_while_server_settings_load_sends_no_second_load() {
    let mut rt = about((1280.0, 800.0), true);
    // About reads only the server config now; the tunnel polls on Remote access (#2840).
    assert_eq!(rt.state.about.sent.len(), 1);
    assert_eq!(rt.state.about.load, Load::Loading);
    rt.update_if(|s, _| {
        s.about_opened();
        true
    });
    assert_eq!(rt.state.about.sent.len(), 1, "the load already in flight is not replaced");
    assert_eq!(rt.state.about.load, Load::Loading);
}

#[test]
fn a_loopback_server_still_pairs_from_the_add_a_device_sheet() {
    let mut rt = about((390.0, 844.0), true);
    reply(&mut rt, AboutFetch::ServerConfig, Ok(config("127.0.0.1")));
    assert!(!present(&rt, "server-who-can-connect"), "the access link row shows only off loopback");
    assert!(pairing_creates(&rt).is_empty(), "About mints no pairing code");
    rt.update_if(|s, _| {
        s.open_settings(Some(crate::settings_remote_access::PAGE));
        s.remote_access_open_sheet();
        s.remote_access_choose(crate::settings_remote_access::AddChoice::Pair);
        true
    });
    settle(&mut rt);
    reply(&mut rt, AboutFetch::ServerConfig, Ok(config("127.0.0.1")));
    assert!(!present(&rt, "server-qr-unavailable"), "pairing.create picks the address, not the page");
    assert_eq!(pairing_creates(&rt).len(), 1);
    assert!(rt.state.about.qr.is_none());
}

#[test]
fn a_failed_load_offers_try_again() {
    let mut rt = about((1280.0, 800.0), true);
    reply(&mut rt, AboutFetch::ServerConfig, Err(HttpError::Network("down".into())));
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
    // The form grows in from the loading card's height; until it settles the next group
    // still overlaps the Save row.
    for i in 0..30 {
        rt.frame(0.05 * f64::from(i + 2));
    }
    tap(&mut rt, "server-save");
    assert_eq!(rt.state.first_run.wizard.errors.get("port").map(String::as_str), Some("Enter a whole number between 1 and 65535."));
    assert_eq!(last_sent(&rt).map(|(tag, ..)| tag), Some(AboutFetch::ServerConfig), "nothing posted");
    rt.update_if(|s, _| {
        s.first_run.wizard.port = rune::TextEdit::new("8196");
        s.wizard_edited("port");
        s.submit_server_config();
        true
    });
    let (tag, request) = rt.state.about.sent.last().cloned().expect("a save");
    assert_eq!((tag, request.method, request.path.as_str()), (AboutFetch::Apply, Method::Post, "/server/config"));
    assert_eq!(request.body.as_ref().map(|b| b["port"].clone()), Some(json!(8196)), "a whole number, as the server's u16 wants");
    assert!(rt.state.first_run.wizard.submitting);
    let sent = rt.state.about.sent.len();
    rt.update_if(|s, _| {
        s.about_opened();
        true
    });
    assert_eq!(rt.state.about.sent.len(), sent, "reopening About mid-save does not reload the form");
    reply(&mut rt, AboutFetch::Apply, Ok(json!({ "ok": false, "fieldErrors": { "sessionsDir": "Not a folder." } })));
    assert_eq!(rt.state.first_run.wizard.errors.get("sessionsDir").map(String::as_str), Some("Not a folder."));
    assert!(present(&rt, "server-sessions-dir"), "the Advanced card opens to show the error");
    rt.update_if(|s, _| {
        s.submit_server_config();
        true
    });
    reply(&mut rt, AboutFetch::Apply, Ok(json!({ "host": "127.0.0.1", "port": 8196 })));
    assert!(present(&rt, "setup-restarting"), "the restart screen takes over");
}

/// Audit S8: the Server group's Advanced card sits in the group's right column with the
/// settings card above it, not in a second, nested heading column.
#[test]
fn the_server_advanced_card_lines_up_with_the_card_above() {
    let mut rt = about((1280.0, 800.0), true);
    reply(&mut rt, AboutFetch::ServerConfig, Ok(config("127.0.0.1")));
    for i in 0..30 {
        rt.frame(0.05 * f64::from(i + 2));
    }
    let rect = |key: &str| rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting).map(|e| e.rect).unwrap_or_else(|| panic!("no {key}"));
    let (card, advanced) = (rect("server-card"), rect("server-advanced"));
    assert_eq!((advanced[0], advanced[2]), (card[0], card[2]), "same left edge and width");
    assert!(shows(&rt, "Advanced"), "the card's header names it");
}
