//! The web pairing behaviour from #2591 ("mint pairing codes on the About connect card"),
//! ported onto device trust, which owns `pairing.create`. Since #2840 the panel lives in
//! Remote access > Add a device > Pair without GitHub.

use client::ws::{Command, Output};
use model::device_trust::{PAIRING_TTL_MS, PairingStatus};
use model::setup::Writes;
use rune::Runtime;
use serde_json::json;
use troupe_protocol::ws::{WsError, WsRequestType};

use crate::State;
use crate::first_run::Gate;
use crate::settings_server::AboutFetch;
use crate::tests::{loaded, present, runtime_with, tap};

const NOW_MS: u64 = 1_700_000_000_000;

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

fn open_pairing() -> Runtime<State> {
    let mut s = loaded();
    s.device_trust.now_ms_override = Some(NOW_MS);
    s.first_run.remote_policy = Some("unrestricted".into());
    s.first_run.gate = Gate::Ok;
    s.first_run.writes = Writes::Admitted;
    let mut rt = runtime_with(s, (1280.0, 2400.0));
    rt.update_if(|s, _| {
        open_pair(s);
        true
    });
    settle(&mut rt);
    rt
}

/// Remote access with the Add a device sheet on Pair without GitHub.
fn open_pair(s: &mut State) {
    s.open_settings(Some(crate::settings_remote_access::PAGE));
    s.remote_access_open_sheet();
    s.remote_access_choose(crate::settings_remote_access::AddChoice::Pair);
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

fn pairing_calls(rt: &Runtime<State>) -> Vec<(u64, serde_json::Value)> {
    rt.state
        .session.sync
        .sent
        .iter()
        .filter_map(|cmd| match cmd {
            Command::Call { call, kind: WsRequestType::PairingCreate, payload, .. } => Some((*call, payload.clone())),
            _ => None,
        })
        .collect()
}

fn answer(rt: &mut Runtime<State>, call: u64, result: Result<Option<serde_json::Value>, WsError>) {
    rt.update_if(move |s, _| {
        s.apply(Output::Reply { call, result: result.clone() });
        true
    });
    settle(rt);
}

fn ready(rt: &mut Runtime<State>, call: u64, secret: &str, expires_at: u64) {
    let url = format!("https://troupe.example/#pair={secret}&host=h&key=k");
    answer(rt, call, Ok(Some(json!({ "url": url, "expiresAt": expires_at }))));
}

fn refused(code: &str) -> Result<Option<serde_json::Value>, WsError> {
    Err(WsError { code: code.into(), message: "refused".into(), details: None })
}

/// Advances this device's wall clock and its monotonic frame clock together (the code
/// arrived at frame time 0, wall `NOW_MS`) and runs device trust's tick, as the app's poll does.
fn tick_at(rt: &mut Runtime<State>, now_ms: u64) {
    tick_with(rt, now_ms, now_ms.saturating_sub(NOW_MS) as f64 / 1_000.0);
}

/// Sets the wall clock to `wall_ms` and the frame clock to `now` (seconds) independently, then
/// runs device trust's tick; the view rebuilds only when the tick reports a change.
fn tick_with(rt: &mut Runtime<State>, wall_ms: u64, now: f64) {
    rt.update_if(move |s, tx| {
        s.device_trust.now_ms_override = Some(wall_ms);
        s.now = now;
        s.device_trust_tick(now, tx).0
    });
    settle(rt);
}

#[test]
fn a_loopback_host_shows_the_pairing_unavailable_state() {
    let mut rt = open_pairing();
    load(&mut rt, false);
    let calls = pairing_calls(&rt);
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].1, json!({ "access": "view-only" }));
    assert!(!shows(&rt, "This server is bound to localhost only"));
    answer(&mut rt, calls[0].0, refused("PAIRING_UNAVAILABLE"));
    assert!(shows(&rt, "Pairing is unavailable until a LAN listener or tunnel is running. While End-to-end encrypted relay only is on in Troupe Connect, sign in to Troupe Connect on the other device instead."));
    assert!(present(&rt, "device-trust-access-row"));
    assert!(present(&rt, "device-trust-pairing-retry"));
    assert!(shows(&rt, "Try again"));
    assert!(shows(&rt, "View only"));
    assert!(shows(&rt, "Full control"));
    assert!(!shows(&rt, "This server is bound to localhost only"));
    assert!(rt.state.device_trust.pairing.url.is_none(), "a refusal keeps no pairing URL");
    let before = pairing_calls(&rt).len();
    tap(&mut rt, "device-trust-pairing-retry");
    assert_eq!(pairing_calls(&rt).len(), before + 1);
    assert_eq!(pairing_calls(&rt).last().unwrap().1, json!({ "access": "view-only" }));
}

#[test]
fn a_ready_code_shows_the_origin_and_hides_the_secret() {
    let mut rt = open_pairing();
    load(&mut rt, true);
    assert_eq!(pairing_calls(&rt)[0].1, json!({ "access": "full-control" }));
    let secret = "secret-pair-99";
    let url = format!("http://192.168.1.42:8080/#pair={secret}&host=host-1&key=fp-1");
    let call = pairing_calls(&rt)[0].0;
    answer(&mut rt, call, Ok(Some(json!({ "url": url, "expiresAt": NOW_MS + 125_000 }))));
    assert!(shows(&rt, "http://192.168.1.42:8080/"));
    assert!(!shows(&rt, secret), "the pairing secret is not visible text");
    assert!(shows(&rt, "This single-use link grants full control"));
    assert!(shows(&rt, "Expires in 2:00"), "the countdown never runs past one host lifetime");
    assert!(present(&rt, "device-trust-pairing-qr"));
    assert!(present(&rt, "device-trust-pairing-copy"));
    assert!(rt.state.about.share.is_none());
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    assert!(present(&rt, "device-trust-pairing-copy"));
    rt.update_if(|s, tx| {
        s.copy_pairing_link(tx);
        true
    });
    settle(&mut rt);
    assert_eq!(clipboard.text().as_deref().map(String::as_str), Some(url.as_str()));
    assert!(shows(&rt, "Copied"));
    assert!(!shows(&rt, secret));
}

/// #2614: React's access selector clears "Copied" on every pick, including the option already
/// in effect (`ServerQrPanel`'s `onValueChange`), while the code and its expiry stay.
#[test]
fn picking_the_selected_access_clears_copied_and_keeps_the_code() {
    let mut rt = open_pairing();
    load(&mut rt, true);
    let call = pairing_calls(&rt)[0].0;
    ready(&mut rt, call, "secret-keep", NOW_MS + 120_000);
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    rt.update_if(|s, tx| {
        s.copy_pairing_link(tx);
        true
    });
    settle(&mut rt);
    assert!(shows(&rt, "Copied"));
    let generation = rt.state.device_trust.pairing.generation;
    let calls = pairing_calls(&rt).len();

    tap(&mut rt, "device-trust-access-full-control");
    settle(&mut rt);
    assert!(!shows(&rt, "Copied"), "the selected pick clears the indicator");
    assert!(shows(&rt, "Copy link"));
    assert_eq!(pairing_calls(&rt).len(), calls, "no new code is minted");
    assert!(rt.state.device_trust.pairing.url.is_some(), "the code stays");
    assert_eq!(rt.state.device_trust.pairing.generation, generation, "the same code, not a re-mint");
}

#[test]
fn view_only_access_asks_for_a_view_only_code() {
    let mut rt = open_pairing();
    load(&mut rt, true);
    let call = pairing_calls(&rt)[0].0;
    ready(&mut rt, call, "one", NOW_MS + 120_000);
    tap(&mut rt, "device-trust-access-view-only");
    let calls = pairing_calls(&rt);
    assert_eq!(calls.last().unwrap().1, json!({ "access": "view-only" }));
    let call = calls.last().unwrap().0;
    ready(&mut rt, call, "two", NOW_MS + 120_000);
    assert!(shows(&rt, "view-only access to live sessions"));
    assert!(!shows(&rt, "pair=two"));
}

#[test]
fn full_control_stays_disabled_when_the_server_refuses_remote_writes() {
    let mut rt = open_pairing();
    load(&mut rt, false);
    let before = pairing_calls(&rt).len();
    tap(&mut rt, "device-trust-access-full-control");
    assert_eq!(pairing_calls(&rt).len(), before, "a disabled Full control option sends no request");
    assert_eq!(pairing_calls(&rt)[0].1, json!({ "access": "view-only" }));
}

#[test]
fn a_network_error_offers_try_again_and_a_refusal_does_not() {
    let mut rt = open_pairing();
    load(&mut rt, false);
    let call = pairing_calls(&rt)[0].0;
    answer(&mut rt, call, refused("closed"));
    assert!(shows(&rt, "Could not reach the server to create a pairing code."));
    assert!(present(&rt, "device-trust-pairing-retry"));
    tap(&mut rt, "device-trust-pairing-retry");
    let call = pairing_calls(&rt).last().unwrap().0;
    answer(&mut rt, call, refused("PAIRING_NOT_AUTHORIZED"));
    assert!(shows(&rt, "This device isn't allowed to pair new devices."));
    assert!(!present(&rt, "device-trust-pairing-retry"));
}

#[test]
fn a_reply_already_expired_on_this_clock_stays_for_one_lifetime() {
    let mut rt = open_pairing();
    load(&mut rt, false);
    let call = pairing_calls(&rt)[0].0;
    ready(&mut rt, call, "skew", 1);
    assert_eq!(pairing_calls(&rt).len(), 1);
    assert_eq!(rt.state.device_trust.pairing.remaining_ms, PAIRING_TTL_MS);
    assert!(rt.state.device_trust.pairing.url.is_some());
    tick_at(&mut rt, NOW_MS);
    assert_eq!(pairing_calls(&rt).len(), 1, "a past expires_at does not mint another code");
    assert!(shows(&rt, "Expires in 2:00"));
}

#[test]
fn a_clock_behind_the_host_does_not_outrun_the_code() {
    let mut rt = open_pairing();
    load(&mut rt, false);
    let call = pairing_calls(&rt)[0].0;
    ready(&mut rt, call, "late", NOW_MS + 720_000);
    assert_eq!(rt.state.device_trust.pairing.remaining_ms, PAIRING_TTL_MS);
    assert!(shows(&rt, "Expires in 2:00"));
}

#[test]
fn moving_the_wall_clock_back_does_not_extend_the_code() {
    let mut rt = open_pairing();
    load(&mut rt, false);
    let call = pairing_calls(&rt)[0].0;
    ready(&mut rt, call, "back", NOW_MS + 120_000);
    assert!(shows(&rt, "Expires in 2:00"));
    // Thirty seconds pass while the wall clock is set back five minutes.
    tick_with(&mut rt, NOW_MS - 300_000, 30.0);
    assert!(shows(&rt, "Expires in 1:30"), "the countdown follows elapsed time, not the wall clock");
    tick_with(&mut rt, NOW_MS - 300_000 + 90_000, 120.0);
    assert_eq!(pairing_calls(&rt).len(), 2, "the code still expires one host lifetime after receipt");
}

#[test]
fn an_expired_code_mints_another() {
    let mut rt = open_pairing();
    load(&mut rt, false);
    let call = pairing_calls(&rt)[0].0;
    ready(&mut rt, call, "old", NOW_MS + 3_000);
    assert!(shows(&rt, "Expires in 0:03"));
    tick_at(&mut rt, NOW_MS + 4_000);
    assert_eq!(pairing_calls(&rt).len(), 2);
    assert!(rt.state.device_trust.pairing.url.is_none(), "the expired secret is dropped before the next code");
}

#[test]
fn a_view_only_policy_shows_the_administrator_sentence_on_the_ready_card() {
    let mut rt = open_pairing();
    rt.update_if(|s, _| {
        s.first_run.remote_policy = Some("view-only".into());
        true
    });
    load(&mut rt, true);
    let (call, payload) = pairing_calls(&rt).last().cloned().unwrap();
    assert_eq!(payload, json!({ "access": "view-only" }));
    ready(&mut rt, call, "v", NOW_MS + 120_000);
    assert!(shows(&rt, "Limited to view-only by your administrator"));
    assert!(shows(&rt, "view-only access to live sessions"));
}

#[test]
fn leaving_remote_access_drops_the_pairing_secret() {
    let mut rt = open_pairing();
    load(&mut rt, true);
    let call = pairing_calls(&rt)[0].0;
    ready(&mut rt, call, "gone", NOW_MS + 120_000);
    assert!(rt.state.device_trust.pairing.url.is_some());
    rt.update_if(|s, _| {
        s.open_settings(Some("preferences"));
        true
    });
    assert!(rt.state.device_trust.pairing.url.is_none());
}

/// #2591 cleared `about.allow_writes`; device trust reads the share link's write admission
/// instead (React `shareLinkAllowsWrites`). Off a kept page origin that is the server's
/// `allowRemoteWrites`, so the test drops write capability through a config reload.
#[test]
fn lost_write_admission_drops_the_full_control_code() {
    let mut rt = open_pairing();
    load(&mut rt, true);
    let call = pairing_calls(&rt)[0].0;
    ready(&mut rt, call, "full", NOW_MS + 120_000);
    assert_eq!(pairing_calls(&rt)[0].1, json!({ "access": "full-control" }));
    assert!(rt.state.device_trust.pairing.url.is_some());
    let before = pairing_calls(&rt).len();
    load(&mut rt, false);
    assert!(pairing_calls(&rt).len() > before);
    assert_eq!(pairing_calls(&rt).last().unwrap().1, json!({ "access": "view-only" }));
    assert!(rt.state.device_trust.pairing.url.is_none(), "the full-control code is no longer copyable");
}

#[test]
fn reopening_remote_access_during_a_save_still_mints_a_code() {
    let mut rt = open_pairing();
    load(&mut rt, false);
    let before = pairing_calls(&rt).len();
    rt.update_if(|s, _| {
        s.close_settings();
        s.first_run.wizard.submitting = true;
        open_pair(s);
        true
    });
    assert!(pairing_calls(&rt).len() > before, "the sheet mints on the reopen itself");
    assert_ne!(rt.state.device_trust.pairing.status, PairingStatus::Idle);
}
