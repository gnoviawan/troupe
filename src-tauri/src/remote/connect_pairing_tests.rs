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
