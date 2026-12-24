//! Computers that leave the Connect account (#3460), and reading the account with no panel
//! open (#3461).

use model::remote_cache::LOCAL_HOST_ID;
use serde_json::{Value, json};
use troupe_protocol::ws::{AuthHost, Route, RouteKind, RouteSource};

use crate::State;
use crate::settings_troupe_connect_api::{ConnectApiError, ConnectControlAsk};
use crate::settings_troupe_connect_tests::sample_session;
use crate::tests::{loaded, runtime_with};

const CONNECT: &str = "https://connect.usetroupe.dev";

fn identity(id: &str) -> AuthHost {
    AuthHost { id: id.into(), display_name: format!("{id} name"), public_spki: format!("spki-{id}"), generation: 1 }
}

fn save_from(s: &mut State, id: &str, url: &str, kind: RouteKind) {
    let route = Route { url: url.into(), kind, source: RouteSource::Advertised };
    s.remote_hosts.upsert_host(&identity(id), &[route], crate::ids::now_ms() as u64).unwrap();
}

/// This computer shown and signed in, with `host-a` and `host-b` saved from the account.
fn signed_in() -> State {
    let mut s = loaded();
    s.host_switcher.is_desktop = true;
    s.host_switcher.active_host_id = LOCAL_HOST_ID.into();
    s.troupe_connect.model.session = Some(sample_session());
    save_from(&mut s, "host-a", CONNECT, RouteKind::Relay);
    save_from(&mut s, "host-b", CONNECT, RouteKind::Relay);
    s
}

fn park(s: &mut State, id: &str) {
    let mut parked = State::default();
    parked.host_switcher.active_host_id = id.to_owned();
    s.fleet.parked.insert(id.to_owned(), Box::new(parked));
}

fn fleet_of(ids: &[&str]) -> Value {
    let hosts: Vec<Value> = ids
        .iter()
        .map(|id| {
            json!({
                "hostId": id, "displayName": format!("{id} name"), "publicSpki": format!("spki-{id}"),
                "online": true, "routes": [{ "url": CONNECT, "kind": "relay", "source": "advertised" }],
            })
        })
        .collect();
    json!({
        "user": { "githubUserId": 1, "githubLogin": "me", "avatarUrl": null },
        "entitlement": { "plan": "free", "maxHosts": 3, "activeHosts": ids.len() },
        "issuerPublicSpki": "", "hosts": hosts, "pendingRequests": [],
    })
}

fn answer(s: &mut State, result: Result<Value, ConnectApiError>) {
    s.troupe_connect.fleet_seq += 1;
    let ask = ConnectControlAsk::Fleet {
        connect_url: CONNECT.into(),
        seq: s.troupe_connect.fleet_seq,
        generation: s.troupe_connect.model.sign_in_generation,
    };
    s.troupe_connect_control_replied(ask, result);
}

fn saved(s: &State) -> Vec<String> {
    s.remote_hosts.hosts().into_iter().map(|h| h.id).collect()
}

fn failure(status: u16) -> ConnectApiError {
    ConnectApiError { status, code: None, message: "failed".into(), details: None }
}

#[test]
fn a_computer_that_left_the_account_is_forgotten_with_its_link() {
    let mut s = signed_in();
    park(&mut s, "host-a");
    park(&mut s, "host-b");

    answer(&mut s, Ok(fleet_of(&["host-a"])));

    assert_eq!(saved(&s), ["host-a"]);
    assert_eq!(s.fleet.parked.keys().collect::<Vec<_>>(), ["host-a"], "its link stops retrying");
    let told: Vec<String> = s.toasts.visible().iter().map(|t| t.title.clone()).collect();
    assert_eq!(told, ["host-b name was disconnected from your account."]);
}

#[test]
fn a_fleet_read_that_fails_forgets_nothing() {
    for status in [0, 401, 502] {
        let mut s = signed_in();
        answer(&mut s, Err(failure(status)));
        assert_eq!(saved(&s), ["host-a", "host-b"], "HTTP {status}");
    }
}

#[test]
fn computers_that_did_not_come_from_this_account_server_stay() {
    let mut s = signed_in();
    let now = crate::ids::now_ms() as u64;
    save_from(&mut s, "elsewhere", "https://other.example", RouteKind::Relay);
    save_from(&mut s, "lan-only", "http://192.168.1.9:8787", RouteKind::Lan);
    s.remote_hosts.upsert_host(&identity("paired"), &[], now).unwrap();
    s.remote_hosts.add_manual_route("paired", CONNECT, RouteKind::Relay, now).unwrap();

    answer(&mut s, Ok(fleet_of(&[])));

    assert_eq!(saved(&s), ["elsewhere", "lan-only", "paired"]);
}

#[test]
fn a_removed_computer_on_screen_gives_way_to_this_computer() {
    let mut s = signed_in();
    s.host_switcher.active_host_id = "host-b".into();
    park(&mut s, LOCAL_HOST_ID);

    answer(&mut s, Ok(fleet_of(&["host-a"])));

    assert_eq!(s.host_switcher.active_host_id, LOCAL_HOST_ID);
    assert_eq!(saved(&s), ["host-a"]);
    assert!(!s.fleet.parked.contains_key("host-b"));
}

#[test]
fn an_open_remove_dialog_for_another_computer_stays_open() {
    let mut s = signed_in();
    s.request_remove_host("host-a");

    answer(&mut s, Ok(fleet_of(&["host-a"])));

    assert_eq!(saved(&s), ["host-a"]);
    assert!(s.overlays.is_open(crate::host_switcher::REMOVE_CONFIRM));
    assert_eq!(s.host_switcher.pending_remove.as_ref().map(|h| h.id.as_str()), Some("host-a"));
}

fn asked(s: &State) -> (usize, usize) {
    let count = |want: fn(&ConnectControlAsk) -> bool| s.troupe_connect.sent_control.iter().filter(|c| want(&c.ask)).count();
    (count(|a| matches!(a, ConnectControlAsk::Fleet { .. })), count(|a| matches!(a, ConnectControlAsk::GithubRepos { .. })))
}

#[test]
fn the_account_is_read_every_30_s_with_no_panel_open() {
    let mut rt = runtime_with(signed_in(), (1280.0, 800.0));
    let (fleet, repos) = asked(&rt.state);

    rt.frame(29.0);
    assert_eq!(asked(&rt.state), (fleet, repos), "not before it is due");
    rt.frame(31.0);
    assert_eq!(asked(&rt.state), (fleet + 1, repos), "the fleet alone, not the repositories");
    assert!(!rt.state.troupe_connect.model.loading);
    rt.frame(62.0);
    assert_eq!(asked(&rt.state), (fleet + 2, repos));
}

#[test]
fn a_dropped_link_reads_the_account_at_once_but_not_more_than_every_5_s() {
    use client::link::Status;
    let mut s = signed_in();
    park(&mut s, "host-b");
    let link = |s: &mut State, status: Status| s.fleet.parked.get_mut("host-b").unwrap().session.status = status;
    link(&mut s, Status::Live);
    let mut rt = runtime_with(s, (1280.0, 800.0));
    let (before, _) = asked(&rt.state);
    rt.frame(10.0);

    link(&mut rt.state, Status::HostOffline);
    rt.frame(10.1);
    assert_eq!(asked(&rt.state).0, before + 1, "the drop asks at once");

    link(&mut rt.state, Status::Live);
    rt.frame(10.2);
    link(&mut rt.state, Status::HostOffline);
    rt.frame(10.3);
    assert_eq!(asked(&rt.state).0, before + 1, "a flapping link waits");
    rt.frame(15.2);
    assert_eq!(asked(&rt.state).0, before + 2);
}

#[test]
fn a_background_read_that_fails_shows_no_error() {
    let mut rt = runtime_with(signed_in(), (1280.0, 800.0));
    rt.frame(31.0);
    let ask = rt.state.troupe_connect.sent_control.last().expect("a read").ask.clone();
    assert!(matches!(ask, ConnectControlAsk::Fleet { .. }));

    rt.state.troupe_connect_control_replied(ask, Err(failure(0)));

    assert_eq!(rt.state.troupe_connect.model.error, None);
}

/// #3462: the Projects list shows a computer that joined the account without a restart.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn a_computer_that_joins_the_account_connects_without_a_restart() {
    let mut s = signed_in();
    s.waker = Some(std::sync::Arc::new(|| {}));
    s.remote_hosts = Default::default();
    let mut fleet = fleet_of(&["host-new"]);
    // A port nothing listens on, so the test opens no connection to a real server.
    fleet["hosts"][0]["routes"] = json!([{ "url": "http://127.0.0.1:9", "kind": "tunnel", "source": "advertised" }]);

    answer(&mut s, Ok(fleet.clone()));
    assert_eq!(s.fleet.parked.keys().collect::<Vec<_>>(), ["host-new"]);
    assert_eq!(s.host_switcher.active_host_id, LOCAL_HOST_ID, "it is not shown");

    s.fleet.parked.get_mut("host-new").unwrap().session.server = "kept".into();
    answer(&mut s, Ok(fleet));
    assert_eq!(s.fleet.parked["host-new"].session.server, "kept", "a later read leaves its link alone");
}
