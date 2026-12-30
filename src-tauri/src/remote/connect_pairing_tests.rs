use super::*;

const SPKI: &str = "MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEaxfR8uEsQkf4vOblY6RA8ncDfYEt6zOg9KE5RdiYwpZP40Li_hp_m47n60p8D54WK84zV2sxXs7LtkBoN79R9Q";

fn linked(connect_url: &str, e2ee_only: bool) -> ConnectConfigFile {
    ConnectConfigFile {
        linked: true,
        connect_url: connect_url.to_string(),
        host_link_token: Some("tchl_secret".to_string()),
        e2ee_only,
        ..ConnectConfigFile::default()
    }
}

#[test]
fn linked_connected_host_yields_the_hosted_app_and_connect_origin() {
    let route = relay_pairing_route_for(&linked("https://connect.usetroupe.dev/", true), true)
        .expect("a linked host with a live relay can pair over it");
    assert_eq!(
        route,
        RelayPairingRoute {
            app_url: "https://app.usetroupe.dev".to_string(),
            connect_url: "https://connect.usetroupe.dev".to_string(),
            relay_only: true,
        }
    );
}

#[test]
fn self_hosted_connect_uses_its_advertised_app_url() {
    let mut cfg = linked("https://connect.example.org", false);
    cfg.app_public_url = Some("https://app.example.org/".to_string());
    let route = relay_pairing_route_for(&cfg, true).unwrap();
    assert_eq!(route.app_url, "https://app.example.org");
    assert_eq!(route.connect_url, "https://connect.example.org");
    assert!(!route.relay_only);
}

#[test]
fn no_relay_route_when_unlinked_offline_or_without_an_app() {
    assert_eq!(
        relay_pairing_route_for(&linked("https://connect.usetroupe.dev", true), false),
        None
    );

    let mut unlinked = linked("https://connect.usetroupe.dev", true);
    unlinked.linked = false;
    assert_eq!(relay_pairing_route_for(&unlinked, true), None);

    let mut no_token = linked("https://connect.usetroupe.dev", true);
    no_token.host_link_token = None;
    assert_eq!(relay_pairing_route_for(&no_token, true), None);

    // A self-hosted Connect server with no app URL has nowhere to land the device.
    assert_eq!(
        relay_pairing_route_for(&linked("https://connect.example.org", true), true),
        None
    );
}

#[test]
fn relay_pairing_url_keeps_every_secret_in_the_fragment() {
    let route = RelayPairingRoute {
        app_url: "https://app.usetroupe.dev".to_string(),
        connect_url: "https://connect.usetroupe.dev".to_string(),
        relay_only: true,
    };
    let url = relay_pairing_url(&route, "pairing-code", "host-id", SPKI).unwrap();
    assert_eq!(
        url,
        format!(
            "https://app.usetroupe.dev/pair#pair=pairing-code&host=host-id&key=XNJS-wzokyQ2-vjM0QQJgQ&spki={SPKI}&relay=https%3A%2F%2Fconnect.usetroupe.dev"
        )
    );
    let (before_fragment, _) = url.split_once('#').unwrap();
    assert!(!before_fragment.contains("pairing-code"));
    // #2844 review: never the chat route `/c/:sessionId`.
    assert_eq!(before_fragment, "https://app.usetroupe.dev/pair");
}

#[test]
fn relay_pairing_url_rejects_a_corrupt_host_key() {
    let route = RelayPairingRoute {
        app_url: "https://app.usetroupe.dev".to_string(),
        connect_url: "https://connect.usetroupe.dev".to_string(),
        relay_only: false,
    };
    assert!(relay_pairing_url(&route, "code", "host-id", "not base64!").is_err());
}

#[test]
fn reads_the_saved_config_and_live_relay_state() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(
        relay_pairing_route(dir.path()),
        None,
        "no config: no relay route"
    );

    linked("https://connect.usetroupe.dev", true)
        .save(dir.path())
        .unwrap();
    let rt = runtime_for_dir(dir.path());
    rt.relay_connected.store(false, Ordering::Relaxed);
    assert_eq!(
        relay_pairing_route(dir.path()),
        None,
        "relay down: no relay route"
    );

    rt.relay_connected.store(true, Ordering::Relaxed);
    let route = relay_pairing_route(dir.path()).expect("relay up: relay route");
    assert!(route.relay_only);
    rt.relay_connected.store(false, Ordering::Relaxed);
}

#[test]
fn a_relay_only_host_without_its_relay_has_no_pairing_route() {
    // #2844 review: the relay-only policy is read apart from relay availability.
    let cfg = linked("https://connect.usetroupe.dev", true);
    assert!(relay_only_pairing_for(&cfg));
    let relay_down = relay_pairing_route_for(&cfg, false);
    assert_eq!(relay_down, None);
    assert_eq!(
        pick_pairing_route(true, relay_down, Some("http://192.168.1.20:4123".to_string())),
        None,
        "a relay-only host must not fall back to a direct link"
    );
    let relay_up = relay_pairing_route_for(&cfg, true).unwrap();
    assert_eq!(
        pick_pairing_route(true, Some(relay_up.clone()), Some("http://lan".to_string())),
        Some(PairingRoute::Relay(relay_up))
    );
}

#[test]
fn other_hosts_prefer_a_direct_route_and_fall_back_to_the_relay() {
    let cfg = linked("https://connect.usetroupe.dev", false);
    assert!(!relay_only_pairing_for(&cfg));
    let mut unlinked = linked("https://connect.usetroupe.dev", true);
    unlinked.linked = false;
    assert!(!relay_only_pairing_for(&unlinked));
    let relay = relay_pairing_route_for(&cfg, true).unwrap();
    assert_eq!(
        pick_pairing_route(false, Some(relay.clone()), Some("http://lan".to_string())),
        Some(PairingRoute::Direct("http://lan".to_string()))
    );
    assert_eq!(
        pick_pairing_route(false, Some(relay.clone()), None),
        Some(PairingRoute::Relay(relay))
    );
    assert_eq!(pick_pairing_route(false, None, None), None);
}

#[test]
fn reads_the_relay_only_policy_from_the_saved_config() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(relay_only_pairing(dir.path()), Ok(false), "no Connect config: direct pairing");
    linked("https://connect.usetroupe.dev", true)
        .save(dir.path())
        .unwrap();
    assert_eq!(relay_only_pairing(dir.path()), Ok(true));
}

#[test]
fn an_unreadable_connect_config_fails_closed() {
    // #2844 review: a malformed connect.json is not permission to pair directly.
    let dir = tempfile::tempdir().unwrap();
    linked("https://connect.usetroupe.dev", true)
        .save(dir.path())
        .unwrap();
    let path = crate::web::auth::persistence::remote(dir.path())
        .unwrap()
        .join("connect.json");
    std::fs::write(&path, b"{ not json").unwrap();
    assert!(relay_only_pairing(dir.path()).is_err());
}
