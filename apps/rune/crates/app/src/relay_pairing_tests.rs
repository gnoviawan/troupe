use troupe_protocol::ws::RouteKind;

use super::*;

// The host's `pairing_url` fixture: this SPKI's fingerprint is `XNJS-wzokyQ2-vjM0QQJgQ`.
const SPKI: &str = "MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEaxfR8uEsQkf4vOblY6RA8ncDfYEt6zOg9KE5RdiYwpZP40Li_hp_m47n60p8D54WK84zV2sxXs7LtkBoN79R9Q";
const KEY: &str = "XNJS-wzokyQ2-vjM0QQJgQ";

fn relay_link(key: &str, relay: &str) -> String {
    format!(
        "https://app.usetroupe.dev/pair#pair=relay-code&host=host-relay&key={key}&spki={SPKI}&relay={relay}"
    )
}

#[test]
fn reads_a_relay_pairing_link() {
    let relay = relay_pairing_from_link(&relay_link(KEY, "https%3A%2F%2Fconnect.usetroupe.dev"))
        .unwrap()
        .expect("relay link");
    assert_eq!(relay.pairing.host_id, "host-relay");
    assert_eq!(relay.pairing.code, "relay-code");
    assert_eq!(relay.public_spki, SPKI);
    assert_eq!(relay.relay_url, "https://connect.usetroupe.dev");
}

#[test]
fn direct_links_and_addresses_are_not_relay_links() {
    assert!(
        relay_pairing_from_link("https://studio.example.com/#pair=abc&host=host-3&key=fp")
            .unwrap()
            .is_none()
    );
    assert!(
        relay_pairing_from_link("https://studio.example.com")
            .unwrap()
            .is_none()
    );
}

#[test]
fn refuses_a_relay_link_it_cannot_trust() {
    assert_eq!(
        relay_pairing_from_link(&relay_link(
            "AAAAAAAAAAAAAAAAAAAAAA",
            "https%3A%2F%2Fconnect.usetroupe.dev"
        ))
        .unwrap_err(),
        INVALID_RELAY_LINK
    );
    assert_eq!(
        relay_pairing_from_link(&relay_link(KEY, "http%3A%2F%2Fconnect.evil.example")).unwrap_err(),
        INVALID_RELAY_LINK
    );
    assert!(
        relay_pairing_from_link(&relay_link(KEY, "http%3A%2F%2Flocalhost%3A8787"))
            .unwrap()
            .is_some()
    );
}

#[test]
fn opening_a_relay_link_saves_the_host_with_its_key_and_relay_route() {
    let mut s = State::default();
    let relay = relay_pairing_from_link(&relay_link(KEY, "https%3A%2F%2Fconnect.usetroupe.dev"))
        .unwrap()
        .unwrap();
    s.open_relay_pairing(relay);
    let saved = s
        .remote_hosts
        .get("host-relay", crate::ids::now_ms() as u64)
        .expect("saved host");
    assert_eq!(saved.public_spki, SPKI);
    assert_eq!(saved.routes.len(), 1);
    assert_eq!(saved.routes[0].kind, RouteKind::Relay);
    assert_eq!(saved.routes[0].url, "https://connect.usetroupe.dev");
    assert_eq!(
        s.host_switcher.relay_pairing_hosts,
        vec!["host-relay".to_owned()]
    );
}

#[test]
fn a_relay_pairing_code_races_only_the_relay_route() {
    use client::device::{DeviceAuth, MemoryDeviceStore};

    let mut s = State::default();
    let now = crate::ids::now_ms() as u64;
    let identity = troupe_protocol::ws::AuthHost {
        id: "host-relay".to_owned(),
        display_name: "Studio".to_owned(),
        public_spki: SPKI.to_owned(),
        generation: 1,
    };
    let lan = troupe_protocol::ws::Route {
        url: "http://192.168.1.20:4123".to_owned(),
        kind: RouteKind::Lan,
        source: troupe_protocol::ws::RouteSource::Advertised,
    };
    s.remote_hosts.upsert_host(&identity, &[lan], now).unwrap();
    s.remote_hosts
        .add_manual_route(
            "host-relay",
            "https://connect.usetroupe.dev",
            RouteKind::Relay,
            now,
        )
        .unwrap();
    let pairing = relay_pairing_from_link(&relay_link(KEY, "https%3A%2F%2Fconnect.usetroupe.dev"))
        .unwrap()
        .unwrap()
        .pairing;
    let device =
        DeviceAuth::with_relay_pairing(std::sync::Arc::new(MemoryDeviceStore::default()), pairing);
    let config = client::Config {
        base_url: "https://connect.usetroupe.dev/v1/relay/host-relay".to_owned(),
        token: None,
        device_id: "install".to_owned(),
        client_instance_id: "rune-test".to_owned(),
        seed: 1,
        host_local: None,
        device: Some(device),
    };
    let race = s
        .route_race_config(&config)
        .expect("a relay pairing code races its relay route");
    assert_eq!(race.routes.len(), 1, "{:?}", race.routes);
    assert_eq!(race.routes[0].kind, RouteKind::Relay);
}

fn saved_studio(s: &mut State, archived: bool) {
    let now = crate::ids::now_ms() as u64;
    let identity = troupe_protocol::ws::AuthHost {
        id: "host-relay".to_owned(),
        display_name: "Studio".to_owned(),
        public_spki: SPKI.to_owned(),
        generation: 1,
    };
    let lan = troupe_protocol::ws::Route {
        url: "http://192.168.1.20:4123".to_owned(),
        kind: RouteKind::Lan,
        source: troupe_protocol::ws::RouteSource::Advertised,
    };
    s.remote_hosts.upsert_host(&identity, &[lan], now).unwrap();
    if archived {
        s.remote_hosts.set_archived("host-relay", true, now).unwrap();
    }
}

#[test]
fn reads_the_pair_path_link_the_host_mints() {
    // #2844 review: links open `{app}/pair#…`, a path no app route claims.
    let relay = relay_pairing_from_link(
        "https://app.usetroupe.dev/pair#pair=relay-code&host=host-relay&key=XNJS-wzokyQ2-vjM0QQJgQ&spki=MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEaxfR8uEsQkf4vOblY6RA8ncDfYEt6zOg9KE5RdiYwpZP40Li_hp_m47n60p8D54WK84zV2sxXs7LtkBoN79R9Q&relay=https%3A%2F%2Fconnect.usetroupe.dev",
    )
    .unwrap()
    .expect("relay link");
    assert_eq!(relay.pairing.host_id, "host-relay");
}

#[test]
fn a_link_never_adds_or_changes_routes_on_an_already_saved_host() {
    let mut s = State::default();
    saved_studio(&mut s, false);
    let before = s
        .remote_hosts
        .get("host-relay", crate::ids::now_ms() as u64)
        .unwrap();
    let relay = relay_pairing_from_link(&relay_link(KEY, "https%3A%2F%2Fconnect.usetroupe.dev"))
        .unwrap()
        .unwrap();
    s.open_relay_pairing(relay);
    let after = s
        .remote_hosts
        .get("host-relay", crate::ids::now_ms() as u64)
        .unwrap();
    assert_eq!(after.routes, before.routes, "a pairing link changed a saved host's routes");
    assert!(after.routes.iter().all(|r| r.kind != RouteKind::Relay));
    assert_eq!(after.display_name, "Studio");
    // It is still selected.
    assert_eq!(s.host_switcher.relay_pairing_hosts, vec!["host-relay".to_owned()]);
}

#[test]
fn a_link_unarchives_an_archived_saved_host_so_the_route_race_runs() {
    let mut s = State::default();
    saved_studio(&mut s, true);
    let relay = relay_pairing_from_link(&relay_link(KEY, "https%3A%2F%2Fconnect.usetroupe.dev"))
        .unwrap()
        .unwrap();
    s.open_relay_pairing(relay);
    let after = s
        .remote_hosts
        .get("host-relay", crate::ids::now_ms() as u64)
        .unwrap();
    assert!(!after.archived);
}

#[test]
fn a_relay_this_app_does_not_trust_is_refused() {
    let mut s = State::default();
    let relay = relay_pairing_from_link(&relay_link(KEY, "https%3A%2F%2Fevil.example"))
        .unwrap()
        .unwrap();
    assert_eq!(
        s.check_relay_pairing_origin(&relay).unwrap_err(),
        UNTRUSTED_RELAY_LINK
    );
    s.open_relay_pairing(relay);
    assert!(
        s.remote_hosts
            .get("host-relay", crate::ids::now_ms() as u64)
            .is_none()
    );

    s.host_switcher.connect_input =
        rune::TextEdit::new(relay_link(KEY, "https%3A%2F%2Fevil.example").as_str());
    s.submit_add_host();
    assert_eq!(
        s.host_switcher.connect_error.as_deref(),
        Some(UNTRUSTED_RELAY_LINK)
    );

    // A loopback dev server is trusted only when it is the configured Connect server.
    let dev = relay_pairing_from_link(&relay_link(KEY, "http%3A%2F%2Flocalhost%3A8787"))
        .unwrap()
        .unwrap();
    assert!(s.check_relay_pairing_origin(&dev).is_err());
    s.troupe_connect.model.connect_url = "http://localhost:8787".to_owned();
    assert!(s.check_relay_pairing_origin(&dev).is_ok());
}
