use client::ws::{Command, Output};
use model::setup::Writes;
use rune::Runtime;
use serde_json::json;
use troupe_protocol::ws::{WsError, WsRequestType};

use crate::State;
use crate::first_run::Gate;
use crate::settings_server::AboutFetch;
use crate::tests::{loaded, present, runtime_with, tap};

fn settle(rt: &mut Runtime<State>) {
    rt.frame(0.016);
    rt.frame(0.032);
}

fn shows(rt: &Runtime<State>, words: &str) -> bool {
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .filter_map(|e| e.text)
        .any(|t| t.contains(words))
}

fn open_about() -> Runtime<State> {
    let mut s = loaded();
    s.first_run.remote_policy = Some("unrestricted".into());
    s.first_run.gate = Gate::Ok;
    s.first_run.writes = Writes::Admitted;
    let mut rt = runtime_with(s, (1280.0, 2400.0));
    rt.update_if(|s, _| {
        s.open_settings(Some("about"));
        true
    });
    settle(&mut rt);
    rt
}

fn config(allow_remote_writes: bool) -> serde_json::Value {
    json!({
        "config": {
            "host": "127.0.0.1",
            "port": 8195,
            "sessionsDir": "/srv/sessions",
            "projectsFile": "/srv/projects.json",
            "allowRemoteWrites": allow_remote_writes,
            "updateChannel": "none"
        },
        "lanHost": null
    })
}

fn load(rt: &mut Runtime<State>, allow_remote_writes: bool) {
    rt.update_if(|s, _| {
        s.about_fetched(AboutFetch::ServerConfig, Ok(config(allow_remote_writes)));
        true
    });
    settle(rt);
}

fn pairing_calls(rt: &Runtime<State>) -> Vec<(u64, serde_json::Value, bool)> {
    rt.state
        .sync
        .sent
        .iter()
        .filter_map(|cmd| match cmd {
            Command::Call {
                call,
                kind: WsRequestType::PairingCreate,
                payload,
                ledgered,
            } => Some((*call, payload.clone(), *ledgered)),
            _ => None,
        })
        .collect()
}

fn answer(rt: &mut Runtime<State>, call: u64, result: Result<Option<serde_json::Value>, WsError>) {
    rt.update_if(move |s, _| {
        s.apply(Output::Reply {
            call,
            result: result.clone(),
        });
        true
    });
    settle(rt);
}

fn unix_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[test]
fn a_loopback_host_shows_the_pairing_unavailable_state() {
    let mut rt = open_about();
    load(&mut rt, false);
    let calls = pairing_calls(&rt);
    assert_eq!(calls.len(), 1);
    assert!(calls[0].2, "pairing.create is ledgered");
    assert_eq!(calls[0].1, json!({ "access": "view-only" }));
    assert!(!shows(&rt, "This server is bound to localhost only"));
    answer(
        &mut rt,
        calls[0].0,
        Err(WsError {
            code: "PAIRING_UNAVAILABLE".into(),
            message: "no LAN listener or tunnel is sharing this host".into(),
            details: None,
        }),
    );
    assert!(shows(
        &rt,
        "Pairing is unavailable until a LAN listener or tunnel is running."
    ));
    assert!(present(&rt, "server-qr-access-row"));
    assert!(present(&rt, "server-qr-retry"));
    assert!(shows(&rt, "Try again"));
    assert!(shows(&rt, "View only"));
    assert!(shows(&rt, "Full control"));
    assert!(!shows(&rt, "This server is bound to localhost only"));
    assert!(
        rt.state.about.pairing.url.is_none(),
        "a refusal keeps no pairing URL"
    );
    let before = pairing_calls(&rt).len();
    tap(&mut rt, "server-qr-retry");
    assert_eq!(pairing_calls(&rt).len(), before + 1);
    assert_eq!(
        pairing_calls(&rt).last().unwrap().1,
        json!({ "access": "view-only" })
    );
}

#[test]
fn a_ready_code_shows_the_origin_and_hides_the_secret() {
    let mut rt = open_about();
    load(&mut rt, true);
    assert_eq!(pairing_calls(&rt)[0].1, json!({ "access": "full-control" }));
    let secret = "secret-pair-99";
    let url = format!("http://192.168.1.42:8080/#pair={secret}&host=host-1&key=fp-1");
    let call = pairing_calls(&rt)[0].0;
    answer(
        &mut rt,
        call,
        Ok(Some(
            json!({ "url": url, "expiresAt": unix_ms() + 125_000 }),
        )),
    );
    assert!(shows(&rt, "http://192.168.1.42:8080/"));
    assert!(
        !shows(&rt, secret),
        "the pairing secret is not visible text"
    );
    assert!(shows(&rt, "This single-use link grants full control"));
    assert!(shows(&rt, "Expires in 2:"));
    assert!(present(&rt, "server-qr-image"));
    assert!(present(&rt, "server-copy-link"));
    assert!(rt.state.about.share.is_none());
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    assert!(present(&rt, "server-copy-link"));
    rt.update_if(|s, tx| {
        s.copy_pairing_link(tx);
        true
    });
    settle(&mut rt);
    assert_eq!(
        clipboard.text().as_deref().map(String::as_str),
        Some(url.as_str())
    );
    assert!(shows(&rt, "Copied"));
    assert!(!shows(&rt, secret));
}

#[test]
fn view_only_access_asks_for_a_view_only_code() {
    let mut rt = open_about();
    load(&mut rt, true);
    let call = pairing_calls(&rt)[0].0;
    answer(
        &mut rt,
        call,
        Ok(Some(
            json!({ "url": "https://troupe.example/#pair=one&host=h&key=k", "expiresAt": unix_ms() + 120_000 }),
        )),
    );
    tap(&mut rt, "server-qr-access-view");
    let calls = pairing_calls(&rt);
    assert_eq!(calls.last().unwrap().1, json!({ "access": "view-only" }));
    let call = calls.last().unwrap().0;
    answer(
        &mut rt,
        call,
        Ok(Some(
            json!({ "url": "https://troupe.example/#pair=two&host=h&key=k", "expiresAt": unix_ms() + 120_000 }),
        )),
    );
    assert!(shows(&rt, "view-only access to live sessions"));
    assert!(!shows(&rt, "pair=two"));
}

#[test]
fn full_control_stays_disabled_when_the_server_refuses_remote_writes() {
    let mut rt = open_about();
    load(&mut rt, false);
    let before = pairing_calls(&rt).len();
    tap(&mut rt, "server-qr-access-full");
    assert_eq!(
        pairing_calls(&rt).len(),
        before,
        "a disabled Full control option sends no request"
    );
    assert_eq!(pairing_calls(&rt)[0].1, json!({ "access": "view-only" }));
}

#[test]
fn a_network_error_offers_try_again_and_a_refusal_does_not() {
    let mut rt = open_about();
    load(&mut rt, false);
    let call = pairing_calls(&rt)[0].0;
    answer(
        &mut rt,
        call,
        Err(WsError {
            code: "closed".into(),
            message: "down".into(),
            details: None,
        }),
    );
    assert!(shows(
        &rt,
        "Could not reach the server to create a pairing code."
    ));
    assert!(present(&rt, "server-qr-retry"));
    tap(&mut rt, "server-qr-retry");
    let call = pairing_calls(&rt).last().unwrap().0;
    answer(
        &mut rt,
        call,
        Err(WsError {
            code: "PAIRING_NOT_AUTHORIZED".into(),
            message: "no".into(),
            details: None,
        }),
    );
    assert!(shows(&rt, "This device isn't allowed to pair new devices."));
    assert!(!present(&rt, "server-qr-retry"));
}

#[test]
fn a_reply_already_expired_on_this_clock_stays_for_one_lifetime() {
    let mut rt = open_about();
    load(&mut rt, false);
    let call = pairing_calls(&rt)[0].0;
    answer(
        &mut rt,
        call,
        Ok(Some(
            json!({ "url": "https://troupe.example/#pair=skew&host=h&key=k", "expiresAt": 1 }),
        )),
    );
    assert_eq!(pairing_calls(&rt).len(), 1);
    assert_eq!(rt.state.about.pairing.ttl_ms, 120_000);
    assert!(rt.state.about.pairing.url.is_some());
    rt.update_if(|s, tx| {
        s.about_tick(tx);
        true
    });
    assert_eq!(
        pairing_calls(&rt).len(),
        1,
        "a past expires_at does not mint another code"
    );
    assert!(shows(&rt, "Expires in 2:00"));
}

#[test]
fn a_clock_behind_the_host_does_not_outrun_the_code() {
    let mut rt = open_about();
    load(&mut rt, false);
    let call = pairing_calls(&rt)[0].0;
    answer(
        &mut rt,
        call,
        Ok(Some(json!({
            "url": "https://troupe.example/#pair=late&host=h&key=k",
            "expiresAt": unix_ms() + 720_000
        }))),
    );
    assert_eq!(rt.state.about.pairing.ttl_ms, 120_000);
    assert!(shows(&rt, "Expires in 2:00"));
}

#[test]
fn an_expired_code_mints_another() {
    let mut rt = open_about();
    load(&mut rt, false);
    let call = pairing_calls(&rt)[0].0;
    answer(
        &mut rt,
        call,
        Ok(Some(
            json!({ "url": "https://troupe.example/#pair=old&host=h&key=k", "expiresAt": unix_ms() + 3_000 }),
        )),
    );
    assert!(shows(&rt, "Expires in 0:0"));
    rt.update_if(|s, tx| {
        s.now += 4.0;
        s.about_tick(tx);
        true
    });
    settle(&mut rt);
    assert_eq!(pairing_calls(&rt).len(), 2);
    assert!(
        rt.state.about.pairing.url.is_none(),
        "the expired secret is dropped before the next code"
    );
}

#[test]
fn a_view_only_policy_shows_the_administrator_sentence_on_the_ready_card() {
    let mut rt = open_about();
    rt.update_if(|s, _| {
        s.first_run.remote_policy = Some("view-only".into());
        true
    });
    load(&mut rt, true);
    let call = pairing_calls(&rt).last().unwrap().0;
    assert_eq!(
        pairing_calls(&rt).last().unwrap().1,
        json!({ "access": "view-only" })
    );
    answer(
        &mut rt,
        call,
        Ok(Some(
            json!({ "url": "https://troupe.example/#pair=v&host=h&key=k", "expiresAt": unix_ms() + 120_000 }),
        )),
    );
    assert!(shows(&rt, "Limited to view-only by your administrator"));
    assert!(shows(&rt, "view-only access to live sessions"));
}

#[test]
fn leaving_about_drops_the_pairing_secret() {
    let mut rt = open_about();
    load(&mut rt, true);
    let call = pairing_calls(&rt)[0].0;
    answer(
        &mut rt,
        call,
        Ok(Some(
            json!({ "url": "https://troupe.example/#pair=gone&host=h&key=k", "expiresAt": unix_ms() + 120_000 }),
        )),
    );
    assert!(rt.state.about.pairing.url.is_some());
    rt.update_if(|s, _| {
        s.open_settings(Some("preferences"));
        true
    });
    rt.update_if(|s, tx| {
        s.about_tick(tx);
        true
    });
    assert!(rt.state.about.pairing.url.is_none());
}

#[test]
fn lost_write_admission_drops_the_full_control_code() {
    let mut rt = open_about();
    load(&mut rt, true);
    let call = pairing_calls(&rt)[0].0;
    answer(
        &mut rt,
        call,
        Ok(Some(json!({
            "url": "https://troupe.example/#pair=full&host=h&key=k",
            "expiresAt": unix_ms() + 120_000
        }))),
    );
    assert_eq!(pairing_calls(&rt)[0].1, json!({ "access": "full-control" }));
    assert!(rt.state.about.pairing.url.is_some());
    let before = pairing_calls(&rt).len();
    rt.update_if(|s, tx| {
        s.about.allow_writes = false;
        s.about_tick(tx);
        true
    });
    assert!(pairing_calls(&rt).len() > before);
    assert_eq!(
        pairing_calls(&rt).last().unwrap().1,
        json!({ "access": "view-only" })
    );
    assert!(
        rt.state.about.pairing.url.is_none(),
        "the full-control code is no longer copyable"
    );
}

#[test]
fn reopening_about_during_a_save_still_mints_a_code() {
    let mut rt = open_about();
    load(&mut rt, false);
    let before = pairing_calls(&rt).len();
    rt.update_if(|s, _| {
        s.close_settings();
        s.first_run.wizard.submitting = true;
        s.open_settings(Some("about"));
        true
    });
    assert!(
        pairing_calls(&rt).len() > before,
        "the card mints after the settings overlay is open"
    );
    assert_ne!(
        rt.state.about.pairing.status,
        crate::settings_pairing::Status::Idle
    );
}
