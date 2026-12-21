use std::sync::Arc;

use client::Config;
use client::device::{DeviceCredentialStore, DeviceKeyRecord, MemoryDeviceStore};
use client::http::HttpError;
use model::setup::AuthGate;
use rune::{Env, Runtime};
use serde_json::json;

use crate::first_run::{Ask, Gate};
use crate::settings_troupe_connect_api::ConnectControlAsk;
use crate::settings_troupe_connect_tests::with_remote_fleet_target;
use crate::tests::present;
use crate::{State, view};

const ORIGIN: &str = "https://termul.example.com";
const HOST: &str = "host-remote-3";

/// A fresh browser on `page` whose base URL is `base`, before `/health` answers.
fn booting(page: &str, base: &str) -> State {
    let mut s = State::default();
    s.first_run.gate = Gate::Checking;
    s.first_run.auth = AuthGate::Checking;
    s.first_run.page_origin = Some(page.to_owned());
    s.first_run.config = Some(Config {
        base_url: base.to_owned(),
        token: None,
        device_id: "dev-1".into(),
        client_instance_id: String::new(),
        seed: 0,
        expected_host_id: None,
        host_local: None,
        device: None,
    });
    s
}

/// `/health` names this host, then the boot probe is refused: the token gate's moment.
fn refused_at_boot(s: &mut State) {
    s.first_run_replied(Ask::Health, Ok(json!({ "status": "ok", "setupRequired": false, "hostId": HOST })));
    assert_eq!(s.first_run.sent.last().map(|(a, _)| a.clone()), Some(Ask::Projects { submitted: false }));
    s.first_run_replied(
        Ask::Projects { submitted: false },
        Err(HttpError::Refused { status: 401, code: "UNAUTHORIZED".into(), message: "Unauthorized".into() }),
    );
    assert_eq!(s.first_run.auth, AuthGate::Unauthorized);
}

fn grant_requested(s: &State) -> bool {
    s.troupe_connect.sent_control.iter().any(|r| r.url.ends_with("/v1/grants"))
}

fn draw(s: State) -> Runtime<State> {
    let mut rt = Runtime::new(s, view, (1280.0, 800.0), Env::new(true, 1.0));
    rt.update_if(|_, _| true);
    rt.frame(0.0);
    rt.frame(0.016);
    rt
}

fn shows(rt: &Runtime<State>, words: &str) -> bool {
    rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text).any(|t| t.contains(words))
}

#[test]
fn a_direct_origin_with_a_connect_session_opens_its_host_instead_of_the_lobby() {
    let mut s = booting(ORIGIN, ORIGIN);
    with_remote_fleet_target(&mut s);
    refused_at_boot(&mut s);
    assert!(grant_requested(&s), "the host /health named is opened through switch_to_host");
    assert!(s.troupe_connect.switch_seq > 0);
    let rt = draw(s);
    assert!(!present(&rt, "token-fleet"), "no fleet lobby on a direct origin");
}

#[test]
fn a_direct_origin_opens_its_host_once_the_fleet_arrives() {
    let mut s = booting(ORIGIN, ORIGIN);
    with_remote_fleet_target(&mut s);
    let listed = s.troupe_connect.model.fleet_hosts.clone();
    s.troupe_connect.model.fleet_hosts.clear();
    refused_at_boot(&mut s);
    assert!(!grant_requested(&s), "nothing to open before the fleet is read");
    let fleet = json!({
        "user": { "githubUserId": 1, "githubLogin": "gnoviawan", "avatarUrl": null },
        "entitlement": { "plan": "free", "maxHosts": 3, "activeHosts": 1 },
        "issuerPublicSpki": "spki",
        "hosts": [serde_json::to_value(&listed[0]).unwrap()],
    });
    let connect_url = s.troupe_connect.model.connect_url.clone();
    let generation = s.troupe_connect.model.sign_in_generation;
    let seq = s.troupe_connect.fleet_seq;
    s.troupe_connect_control_replied(ConnectControlAsk::Fleet { connect_url, seq, generation }, Ok(fleet.clone()));
    assert!(grant_requested(&s), "the fleet read that lists this host opens it");
    // A refresh with the switch already under way does not start a second one.
    let switches = s.troupe_connect.switch_seq;
    let connect_url = s.troupe_connect.model.connect_url.clone();
    s.troupe_connect_control_replied(ConnectControlAsk::Fleet { connect_url, seq, generation }, Ok(fleet));
    assert_eq!(s.troupe_connect.switch_seq, switches);
}

#[test]
fn a_direct_origin_without_a_session_shows_this_computer_not_the_lobby() {
    let mut s = booting(ORIGIN, ORIGIN);
    refused_at_boot(&mut s);
    assert!(!grant_requested(&s));
    let rt = draw(s);
    assert!(present(&rt, "token-direct"), "the focused screen for this computer");
    assert!(shows(&rt, "termul.example.com"), "the title names this computer");
    assert!(present(&rt, "token-direct-signin"), "Sign in with Troupe Connect is the primary action");
    assert!(shows(&rt, "Sign in with Troupe Connect"));
    assert!(!present(&rt, "token-connect-card"), "not the generic lobby card");
    assert!(!present(&rt, "token-fleet"));
    assert!(present(&rt, "token-or"), "or, then the server token, as React");
    assert!(present(&rt, "access-token"), "the server token stays as the secondary path");
}

#[test]
fn a_direct_origin_whose_server_has_no_host_id_still_shows_this_computer() {
    // A server that never set up remote access answers `/health` with `hostId: null`.
    let mut s = booting(ORIGIN, ORIGIN);
    s.first_run_replied(Ask::Health, Ok(json!({ "status": "ok", "setupRequired": false, "hostId": null })));
    s.first_run_replied(
        Ask::Projects { submitted: false },
        Err(HttpError::Refused { status: 401, code: "UNAUTHORIZED".into(), message: "Unauthorized".into() }),
    );
    assert_eq!(s.first_run.auth, AuthGate::Unauthorized);
    let rt = draw(s);
    assert!(present(&rt, "token-direct"), "the page is still this computer's server");
    assert!(!present(&rt, "token-connect-card"));
    assert!(present(&rt, "access-token"));
}

#[test]
fn a_direct_origin_signed_in_to_an_account_without_this_host_says_so_and_lists_no_fleet() {
    let mut s = booting(ORIGIN, ORIGIN);
    with_remote_fleet_target(&mut s);
    s.troupe_connect.model.fleet_hosts.retain(|h| h.host_id != HOST);
    s.troupe_connect.fleet_floor = 1;
    refused_at_boot(&mut s);
    assert!(!grant_requested(&s));
    let rt = draw(s);
    assert!(present(&rt, "token-direct-not-linked"));
    assert!(!present(&rt, "token-fleet"));
    assert!(present(&rt, "access-token"));
}

#[test]
fn the_hosted_app_keeps_its_fleet_lobby() {
    let hosted = "https://app.usetroupe.dev";
    let mut s = booting(hosted, hosted);
    with_remote_fleet_target(&mut s);
    refused_at_boot(&mut s);
    assert!(!grant_requested(&s), "the hosted app never opens a host on its own");
    let rt = draw(s);
    assert!(present(&rt, "token-fleet"));
    assert!(!present(&rt, "token-direct"));
}

/// Signed out, the hosted app asks only to sign in: it has no server, so no server token (React
/// `WebTokenGateScreen` when hosted).
#[test]
fn the_hosted_app_signed_out_asks_to_sign_in_and_never_for_a_server_token() {
    let hosted = "https://app.usetroupe.dev";
    let mut s = booting(hosted, hosted);
    refused_at_boot(&mut s);
    let rt = draw(s);
    assert!(present(&rt, "token-connect-card"), "the sign-in card");
    assert!(!present(&rt, "access-token"));
    assert!(!shows(&rt, "Server access token required"));
    assert!(!present(&rt, "token-continue"));
    assert!(!present(&rt, "token-or"));
}

#[test]
fn a_host_switched_away_from_the_page_origin_keeps_the_lobby() {
    let mut s = booting(ORIGIN, "https://other.example.net");
    with_remote_fleet_target(&mut s);
    refused_at_boot(&mut s);
    assert!(!grant_requested(&s));
    let rt = draw(s);
    assert!(present(&rt, "token-fleet"));
    assert!(!present(&rt, "token-direct"));
}

fn record(credential: Option<&str>) -> DeviceKeyRecord {
    DeviceKeyRecord {
        private_pkcs8: "private".into(),
        public_spki: "public".into(),
        host_public_spki: None,
        credential: credential.map(str::to_owned),
        device_id: None,
    }
}

#[test]
fn a_credential_for_another_host_does_not_skip_the_boot_probe() {
    let store = Arc::new(MemoryDeviceStore::new());
    store.save("other-host", &record(Some("other-credential")));
    let mut s = booting(ORIGIN, ORIGIN);
    if let Some(c) = s.first_run.config.as_mut() {
        c.device = Some(client::DeviceAuth::new(store as Arc<dyn DeviceCredentialStore>));
    }
    s.first_run_replied(Ask::Health, Ok(json!({ "status": "ok", "setupRequired": false, "hostId": HOST })));
    assert_eq!(
        s.first_run.sent.last().map(|(a, _)| a.clone()),
        Some(Ask::Projects { submitted: false }),
        "no credential for this host: probe instead of dead-ending in DEVICE_AUTH_UNAVAILABLE"
    );
    assert_eq!(s.first_run.connect_attempts, 0);
}

#[test]
fn a_credential_for_this_host_connects_straight_away() {
    let store = Arc::new(MemoryDeviceStore::new());
    store.save(HOST, &record(Some("this-credential")));
    let mut s = booting(ORIGIN, ORIGIN);
    if let Some(c) = s.first_run.config.as_mut() {
        c.device = Some(client::DeviceAuth::new(store as Arc<dyn DeviceCredentialStore>));
    }
    s.first_run_replied(Ask::Health, Ok(json!({ "status": "ok", "setupRequired": false, "hostId": HOST })));
    assert_eq!(s.first_run.auth, AuthGate::Ok, "this host's credential signs its challenge");
    assert!(
        !s.first_run.sent.iter().any(|(a, _)| *a == Ask::Projects { submitted: false }),
        "no token probe when this host's credential is stored"
    );
}

/// Replies to the `/v1/grants` request the switch to `host_id` sent.
fn grant_arrives(s: &mut State, host_id: &str) {
    assert!(grant_requested(s), "a grant is minted to enroll this device");
    let (seq, generation) = (s.troupe_connect.switch_seq, s.troupe_connect.model.sign_in_generation);
    s.troupe_connect_control_replied(
        ConnectControlAsk::MintHostGrant { seq, host_id: host_id.into(), generation },
        Ok(json!({ "grant": "connect_grant_jwt" })),
    );
}

#[test]
fn opening_this_pages_own_host_keeps_talking_to_the_page_origin() {
    let mut s = booting(ORIGIN, ORIGIN);
    with_remote_fleet_target(&mut s);
    refused_at_boot(&mut s);
    let target = s.troupe_connect_switch_target(HOST).expect("a switch target");
    assert_eq!(target.base_url, ORIGIN);
    assert!(target.remote_host.is_none(), "no route race for the page's own host");
    grant_arrives(&mut s, HOST);
    let config = s.first_run.config.as_ref().expect("a config");
    assert_eq!(config.base_url, ORIGIN, "the page's own origin, not the relay");
    assert!(config.device.is_some(), "the enrolled device signs the challenge");
    assert_eq!(s.session.server, ORIGIN);
    assert!(s.session.remote_host.is_none(), "this page is not a remote host");
    assert_eq!(s.first_run.auth, AuthGate::Ok);
}

#[test]
fn switching_to_another_host_from_a_direct_page_uses_that_hosts_routes() {
    let mut s = booting(ORIGIN, ORIGIN);
    with_remote_fleet_target(&mut s);
    // This page is some other server; host-remote-3 is a different computer in the fleet.
    s.first_run_replied(Ask::Health, Ok(json!({ "status": "ok", "setupRequired": false, "hostId": "host-page" })));
    s.first_run_replied(
        Ask::Projects { submitted: false },
        Err(HttpError::Refused { status: 401, code: "UNAUTHORIZED".into(), message: "Unauthorized".into() }),
    );
    assert!(!grant_requested(&s), "the page's host is not in the fleet");
    s.troupe_connect_switch_to_host(HOST);
    let target = s.troupe_connect_switch_target(HOST).expect("a switch target");
    assert!(target.remote_host.is_some(), "another host races its own routes");
    grant_arrives(&mut s, HOST);
    let config = s.first_run.config.as_ref().expect("a config");
    assert_ne!(config.base_url, ORIGIN);
    assert!(config.base_url.starts_with("https://connect.usetroupe.dev"), "{}", config.base_url);
    assert_eq!(s.session.remote_host.as_ref().map(|h| h.id.as_str()), Some(HOST));
}

#[test]
fn a_server_without_a_host_id_ignores_credentials_for_other_hosts() {
    let store = Arc::new(MemoryDeviceStore::new());
    store.save("other-host", &record(Some("other-credential")));
    let mut s = booting(ORIGIN, ORIGIN);
    if let Some(c) = s.first_run.config.as_mut() {
        c.device = Some(client::DeviceAuth::new(store as Arc<dyn DeviceCredentialStore>));
    }
    s.first_run_replied(Ask::Health, Ok(json!({ "status": "ok", "setupRequired": false, "hostId": null })));
    assert_eq!(
        s.first_run.sent.last().map(|(a, _)| a.clone()),
        Some(Ask::Projects { submitted: false }),
        "no host identity: no browser holds a credential for it, so probe"
    );
    assert_eq!(s.first_run.connect_attempts, 0);
}
