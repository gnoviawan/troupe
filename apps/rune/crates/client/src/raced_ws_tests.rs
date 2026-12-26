use std::sync::Arc;

use model::remote::{ROUTE_FALLBACK_DELAY_MS, SavedHostRoute, SavedRouteSource};
use rune_core::machine::Attempt;
use serde_json::{Value, json};
use troupe_protocol::ws::{RouteKind, WsRequestType};

use super::*;
use crate::cursor::Cursor;
use crate::device::{DeviceAuth, DeviceCredentialStore, MemoryDeviceStore, generate_device_key};
use crate::machine::{Config, Event, SocketEvent};
use crate::ws::Command;

fn route(url: &str, kind: RouteKind) -> SavedHostRoute {
    SavedHostRoute {
        url: url.into(),
        kind,
        source: SavedRouteSource::Advertised,
        first_seen_at: 1,
        last_seen_at: 1,
    }
}

fn race(routes: Vec<SavedHostRoute>) -> RouteRaceConfig {
    RouteRaceConfig {
        host_id: "host-1".into(),
        public_spki: "spki-1".into(),
        routes,
        page_protocol: None,
        last_successful_url: None,
        authenticate_payload: Arc::new(|_| Ok(json!({"version":2,"credential":"credential","signature":"signed"}))),
    }
}

fn config() -> Config {
    Config {
        base_url: "http://127.0.0.1:8190".into(),
        token: Some("shared-token".into()),
        device_id: "dev-1".into(),
        client_instance_id: "tab-1".into(),
        seed: 7,
        expected_host_id: None,
        host_local: None,
        device: None,
    }
}

fn challenge() -> String {
    json!({
        "sid":null,
        "seq":0,
        "type":"authChallenge",
        "payload":{
            "version":2,
            "hostId":"host-1",
            "publicSpki":"spki-1",
            "nonce":"nonce",
            "expiresAt":30_000,
            "carrier":"ws"
        }
    }).to_string()
}

fn auth_ok() -> String {
    json!({
        "id":"route-probe-authenticate",
        "ok":true,
        "payload":{
            "host":{"id":"host-1","displayName":"Host","publicSpki":"spki-1","generation":1},
            "routes":[{"url":"https://tunnel.example.com","kind":"tunnel","source":"advertised"}],
            "historyMode":"server"
        }
    }).to_string()
}


fn device_config() -> Config {
    enrolled_device().1
}

struct Harness {
    client: RacingWsClient,
    now: f64,
    opens: Vec<(Attempt, String)>,
    sent: Vec<(Attempt, Value)>,
    closes: Vec<Attempt>,
}

impl Harness {
    fn new(routes: Vec<SavedHostRoute>) -> Self {
        Self::with_config(routes, config())
    }

    fn with_config(routes: Vec<SavedHostRoute>, config: Config) -> Self {
        let inner = WsClient::new(config);
        Self {
            client: RacingWsClient::new(inner, Some(race(routes))),
            now: 0.0,
            opens: Vec::new(),
            sent: Vec::new(),
            closes: Vec::new(),
        }
    }

    fn step(&mut self, event: Event<Command>) -> Vec<Output> {
        let mut out = Vec::new();
        for effect in self.client.step(event, self.now) {
            match effect {
                Effect::Open { socket, url } => self.opens.push((socket, url)),
                Effect::Send { socket, text } => self.sent.push((socket, serde_json::from_str(&text).unwrap())),
                Effect::Sign { .. } => {}
                Effect::Close { socket } => self.closes.push(socket),
                Effect::WakeAt(_) => {}
                Effect::Output(output) => out.push(output),
            }
        }
        out
    }

    fn probe_text(&mut self, text: String) -> Vec<Output> {
        let attempt = self.opens.last().unwrap().0;
        self.step(Event::Socket(SocketEvent::Text(attempt, text)))
    }

    fn authenticate_probe(&mut self) {
        self.probe_text(challenge());
        self.probe_text(auth_ok());
    }
}

#[test]
fn direct_routes_start_first_and_the_session_opens_on_the_authenticated_winner() {
    let lan = route("http://192.168.1.20:8080", RouteKind::Lan);
    let tunnel = route("https://tunnel.example.com", RouteKind::Tunnel);
    let mut host = Harness::new(vec![lan, tunnel]);
    host.step(Event::Start);

    assert_eq!(host.opens.len(), 1);
    assert_eq!(host.opens[0].1, "ws://192.168.1.20:8080/ws");
    assert!(host.opens[0].0 >= Attempt(1 << 30), "probe sockets use their own attempt space");

    host.now = 0.249;
    host.step(Event::Tick);
    assert_eq!(host.opens.len(), 1);
    host.now = 0.250;
    host.step(Event::Tick);
    assert_eq!(ROUTE_FALLBACK_DELAY_MS, 250);
    assert_eq!(host.opens.len(), 2);
    assert_eq!(host.opens[1].1, "wss://tunnel.example.com/ws");

    host.authenticate_probe();
    assert_eq!(host.opens.len(), 2, "the already-authenticated winner is adopted rather than reopened");
    assert!(!host.closes.contains(&host.opens[1].0), "the winning probe socket stays open");
    assert!(host.closes.contains(&host.opens[0].0));
    let authenticates: Vec<&Value> = host.sent.iter().filter_map(|(_, frame)| (frame["type"] == "authenticate").then_some(frame)).collect();
    assert_eq!(authenticates.len(), 1, "the adopted socket is not authenticated a second time");
    assert_eq!(authenticates[0]["id"], "route-probe-authenticate");
    assert!(authenticates[0]["payload"].get("token").is_none(), "the shared bearer token never leaves on the route");
    let winner = host.client.winner().unwrap();
    assert_eq!(winner.route.url, "https://tunnel.example.com");
    assert_eq!(winner.host_id, "host-1");
    assert_eq!(winner.advertised_routes.as_ref().unwrap()[0].url, "https://tunnel.example.com");
}


/// The computers and addresses `outputs` say the session moved to.
fn moves(outputs: &[Output]) -> Vec<(&str, &str)> {
    outputs
        .iter()
        .filter_map(|output| match output {
            Output::Route { host_id, base_url } => Some((host_id.as_str(), base_url.as_str())),
            _ => None,
        })
        .collect()
}

#[test]
fn the_address_a_race_chose_is_reported_before_the_session_goes_live_on_it() {
    let lan = route("http://192.168.1.20:8080", RouteKind::Lan);
    let tunnel = route("https://tunnel.example.com", RouteKind::Tunnel);
    let mut host = Harness::new(vec![lan, tunnel]);
    host.step(Event::Start);
    host.now = 0.250;
    host.step(Event::Tick);
    host.probe_text(challenge());

    let outputs = host.probe_text(auth_ok());

    assert_eq!(moves(&outputs), [("host-1", "https://tunnel.example.com")]);
    let at = |found: fn(&Output) -> bool| outputs.iter().position(found).unwrap_or_else(|| panic!("{outputs:?}"));
    let moved = at(|o| matches!(o, Output::Route { .. }));
    assert!(moved < at(|o| matches!(o, Output::Authenticated(_))));
    assert!(moved < at(|o| matches!(o, Output::Status(crate::link::Status::Live))));
}

#[test]
fn a_switch_to_a_standby_route_reports_its_address() {
    let mut h = Harness::new(vec![route("http://lan.local", RouteKind::Lan), route("https://tunnel.example.com", RouteKind::Tunnel)]);
    h.step(Event::Start);
    h.now = 0.250;
    h.step(Event::Tick);
    h.authenticate_probe();
    assert_eq!(h.client.winner().unwrap().route.kind, RouteKind::Tunnel);
    // The LAN route answers a standby probe, stays healthy for 10 s and takes over.
    h.step(Event::Tick);
    assert_eq!(h.opens.last().unwrap().1, "ws://lan.local/ws");
    h.authenticate_probe();
    h.now = 10.250;
    let mut outputs = h.step(Event::Tick);
    h.now = 20.0;
    outputs.extend(h.step(Event::Tick));

    assert_eq!(moves(&outputs), [("host-1", "http://lan.local")]);
}

#[test]
fn a_signed_device_session_is_ready_immediately_on_the_adopted_route() {
    let lan = route("http://192.168.1.20:8080", RouteKind::Lan);
    let mut host = Harness::with_config(vec![lan], device_config());
    host.step(Event::Start);
    host.authenticate_probe();
    let main = host.opens.last().unwrap().0;

    host.step(Event::Command(Command::Subscribe { session_id: "s1".into(), cursor: Cursor::default() }));
    let subscribe = host
        .sent
        .iter()
        .find(|(socket, frame)| *socket == main && frame["type"] == "subscribe")
        .map(|(_, frame)| frame)
        .expect("the locally answered adoption authenticates without the two-second challenge wait");
    assert_eq!(subscribe["payload"]["sessionId"], json!("s1"));
    let authenticates: Vec<&Value> = host.sent.iter().filter_map(|(_, frame)| (frame["type"] == "authenticate").then_some(frame)).collect();
    assert_eq!(authenticates.len(), 1, "only the probe authenticates on the wire");
    assert!(authenticates[0]["payload"].get("token").is_none());
}

#[test]
fn raced_adoption_keeps_the_authenticated_device_id() {
    let lan = route("http://192.168.1.20:8080", RouteKind::Lan);
    let tunnel = route("https://tunnel.example.com", RouteKind::Tunnel);
    let mut host = Harness::with_config(vec![lan, tunnel], device_config());
    host.step(Event::Start);
    host.now = 0.250;
    host.step(Event::Tick);
    assert_eq!(host.opens.len(), 2, "both routes race");

    host.probe_text(challenge());
    let reply = json!({
        "id":"route-probe-authenticate",
        "ok":true,
        "payload":{
            "version":2,
            "host":{"id":"host-1","displayName":"Host","publicSpki":"spki-1","generation":1},
            "device":{"id":"registry-device","approval":"approved","access":"full-control"},
            "capabilities":{"write":true,"hostLocal":false},
            "historyMode":"server"
        }
    })
    .to_string();
    let outputs = host.probe_text(reply);
    let authenticated = outputs
        .iter()
        .find_map(|output| match output {
            Output::Authenticated(reply) => Some(reply),
            _ => None,
        })
        .expect("the adopted winner reports authentication to the app");
    let device = authenticated.device.as_ref().expect("route adoption keeps the current device");
    assert_eq!(device.id, "registry-device");
    assert_eq!(device.access, troupe_protocol::ws::DeviceAccess::FullControl);
}

#[test]
fn no_race_configuration_is_the_unchanged_ws_machine() {
    let inner = WsClient::new(config());
    let mut client = RacingWsClient::new(inner, None);
    let fx = client.step(Event::Start, 0.0).into_iter().collect::<Vec<_>>();
    let plain = WsClient::new(config()).step(Event::Start, 0.0).into_iter().collect::<Vec<_>>();
    assert_eq!(fx, plain);
}

#[test]
fn after_a_route_reconnect_the_cursor_and_pending_command_resume_once_on_the_winner() {
    let lan = route("http://192.168.1.20:8080", RouteKind::Lan);
    let mut host = Harness::new(vec![lan]);
    host.step(Event::Start);
    host.authenticate_probe();
    let main = host.opens.last().unwrap().0;
    assert!(main >= Attempt(1 << 30), "the inner link adopts the probe socket");
    host.step(Event::Command(Command::Subscribe { session_id: "s1".into(), cursor: Cursor::default() }));
    let subscribe = host.sent.iter().find(|(_, frame)| frame["type"] == "subscribe").unwrap().1.clone();
    host.step(Event::Socket(SocketEvent::Text(
        main,
        json!({"id":subscribe["id"],"ok":true,"payload":{"sessionId":"s1","replayed":0,"logEpoch":"e1","headSeq":0}}).to_string(),
    )));
    host.step(Event::Socket(SocketEvent::Text(
        main,
        json!({"sid":"s1","seq":1,"type":"message_chunk","payload":{"content":{"type":"text","text":"one"}}}).to_string(),
    )));
    host.step(Event::Command(Command::Call {
        call: 9,
        kind: WsRequestType::SendPrompt,
        payload: json!({"agentId":"a1","sessionId":"s1","text":"hi"}),
        ledgered: true,
    }));
    let first_prompts = host.sent.iter().filter(|(_, frame)| frame["type"] == "send_prompt").count();
    assert_eq!(first_prompts, 1);

    host.step(Event::Socket(SocketEvent::Closed { socket: main, code: Some(1006) }));
    host.now += 10.0;
    host.step(Event::Tick);
    assert!(host.opens.last().unwrap().0 >= Attempt(1 << 30), "reconnect races again");
    host.authenticate_probe();
    let winner = host.opens.last().unwrap().clone();
    assert_eq!(winner.1, "ws://192.168.1.20:8080/ws");

    let subscribes: Vec<Value> = host.sent.iter()
        .filter(|(socket, frame)| *socket == winner.0 && frame["type"] == "subscribe")
        .map(|(_, frame)| frame.clone())
        .collect();
    assert_eq!(subscribes.len(), 1);
    assert_eq!(subscribes[0]["payload"], json!({"sessionId":"s1","lastSeq":1,"logEpoch":"e1"}));
    let prompts: Vec<Value> = host.sent.iter()
        .filter(|(socket, frame)| *socket == winner.0 && frame["type"] == "send_prompt")
        .map(|(_, frame)| frame.clone())
        .collect();
    assert_eq!(prompts.len(), 1);
    assert_eq!(prompts[0]["command_id"], "tab-1-w7-1");
}

#[test]
fn terminal_probe_refusals_halt_and_cancel_every_probe() {
    for code in ["DEVICE_REVOKED", "DEVICE_PENDING", "DEVICE_REJECTED", "PROTOCOL_VERSION_MISMATCH", "UNAUTHORIZED"] {
        let mut h = Harness::new(vec![route("http://lan.local", RouteKind::Lan), route("http://tail.local", RouteKind::Tailnet)]);
        h.step(Event::Start);
        let socket = h.opens[0].0;
        h.step(Event::Socket(SocketEvent::Opened(socket)));
        h.step(Event::Socket(SocketEvent::Text(socket, challenge())));
        let outputs = h.step(Event::Socket(SocketEvent::Text(socket, json!({"id":"route-probe-authenticate","ok":false,"err":{"code":code,"message":"refused"}}).to_string())));
        assert!(outputs.iter().any(|o| matches!(o, Output::Status(crate::link::Status::Halted { code: actual, .. }) if actual == code)), "{code}: {outputs:?}");
        assert!(h.opens.iter().all(|(socket, _)| h.closes.contains(socket)));
        let opens = h.opens.len();
        h.now = 100.0;
        h.step(Event::Tick);
        assert_eq!(h.opens.len(), opens);
    }
}

fn enrolled_device() -> (Arc<MemoryDeviceStore>, Config) {
    let store = Arc::new(MemoryDeviceStore::new());
    let mut record = generate_device_key().unwrap();
    record.host_public_spki = Some("spki-1".into());
    record.credential = Some("device-credential".into());
    record.device_id = Some("registry-device".into());
    store.save("host-1", &record);
    let device = DeviceAuth::new(store.clone());
    assert!(device.restore("host-1"));
    (store, Config { device: Some(device), ..config() })
}

/// #2983: the signed `/ws` challenge refuses a revoked key with `AUTH_*` codes. Each one used
/// to read as an unreachable route, so the race failed and ran again every minute, forever.
#[test]
fn auth_trust_refusal_of_a_probe_drops_the_key_and_stops_racing() {
    for code in ["AUTH_REVOKED", "AUTH_NOT_APPROVED", "AUTH_WRONG_KEY", "AUTH_UNKNOWN_CREDENTIAL", "DEVICE_REVOKED"] {
        let (store, config) = enrolled_device();
        let mut h = Harness::with_config(vec![route("http://lan.local", RouteKind::Lan), route("http://tail.local", RouteKind::Tailnet)], config);
        h.step(Event::Start);
        let socket = h.opens[0].0;
        h.step(Event::Socket(SocketEvent::Opened(socket)));
        h.step(Event::Socket(SocketEvent::Text(socket, challenge())));
        let outputs = h.step(Event::Socket(SocketEvent::Text(socket, json!({"id":"route-probe-authenticate","ok":false,"err":{"code":code,"message":code}}).to_string())));
        assert!(outputs.iter().any(|o| matches!(o, Output::Status(crate::link::Status::Halted { code: actual, .. }) if actual == code)), "{code}: {outputs:?}");
        assert!(store.load("host-1").is_none(), "{code}: the refused key is still saved");
        assert!(!h.client.inner().config().device.as_ref().unwrap().has_credential("host-1"), "{code}");
        assert!(h.opens.iter().all(|(socket, _)| h.closes.contains(socket)), "{code}");
        let opens = h.opens.len();
        for at in [61.0, 125.0, 600.0] {
            h.now = at;
            h.step(Event::Tick);
        }
        assert_eq!(h.opens.len(), opens, "{code}: a route was raced again after the refusal");
    }
}

/// #2983 review: once the HTTP or terminal carrier dropped the key, each probe's payload could
/// not be built, failed with no code, and the race ran again every minute forever.
#[test]
fn a_key_dropped_before_the_challenge_halts_the_race_for_good() {
    let (_store, config) = enrolled_device();
    let device = config.device.clone().unwrap();
    let race_cfg = RouteRaceConfig {
        authenticate_payload: Arc::new(device.route_payload_factory("tab-1".into(), "dev-1".into())),
        ..race(vec![route("http://lan.local", RouteKind::Lan), route("http://tail.local", RouteKind::Tailnet)])
    };
    let mut h = Harness {
        client: RacingWsClient::new(WsClient::new(config), Some(race_cfg)),
        now: 0.0,
        opens: Vec::new(),
        sent: Vec::new(),
        closes: Vec::new(),
    };
    h.step(Event::Start);
    let socket = h.opens[0].0;
    h.step(Event::Socket(SocketEvent::Opened(socket)));
    device.refused("host-1", "DEVICE_REVOKED");
    let outputs = h.step(Event::Socket(SocketEvent::Text(socket, challenge())));
    assert!(
        outputs.iter().any(|o| matches!(o, Output::Status(crate::link::Status::Halted { code, .. }) if code == "AUTH_UNKNOWN_CREDENTIAL")),
        "{outputs:?}"
    );
    assert!(h.opens.iter().all(|(socket, _)| h.closes.contains(socket)), "every probe is closed");
    let opens = h.opens.len();
    for at in [61.0, 125.0, 600.0] {
        h.now = at;
        h.step(Event::Tick);
    }
    assert_eq!(h.opens.len(), opens, "a route was raced again with no key to answer it");
}

#[test]
fn a_race_with_no_key_left_halts_before_opening_any_route() {
    let (_store, config) = enrolled_device();
    config.device.as_ref().unwrap().refused("host-1", "AUTH_REVOKED");
    let mut h = Harness::with_config(vec![route("http://lan.local", RouteKind::Lan), route("http://tail.local", RouteKind::Tailnet)], config);
    let outputs = h.step(Event::Start);
    assert!(
        outputs.iter().any(|o| matches!(o, Output::Status(crate::link::Status::Halted { code, .. }) if code == "AUTH_UNKNOWN_CREDENTIAL")),
        "{outputs:?}"
    );
    for at in [61.0, 600.0] {
        h.now = at;
        h.step(Event::Tick);
    }
    assert!(h.opens.is_empty(), "{:?}", h.opens);
}

/// A saved computer this device was never allowed on has no race. Only a race signs in over a
/// relay's encrypted channel, and the relay counts each socket against this device's address:
/// asking there again and again kept the first approval out.
#[test]
fn a_relay_address_with_no_key_halts_before_opening_it() {
    let config = Config {
        base_url: "https://connect.example.com/v1/relay/host-1".into(),
        token: None,
        device: Some(DeviceAuth::new(Arc::new(MemoryDeviceStore::new()))),
        ..config()
    };
    let client = RacingWsClient::new(WsClient::new(config), None);
    let mut h = Harness { client, ..Harness::new(Vec::new()) };
    let outputs = h.step(Event::Start);
    assert!(
        outputs.iter().any(|o| matches!(o, Output::Status(crate::link::Status::Halted { code, .. }) if code == "AUTH_UNKNOWN_CREDENTIAL")),
        "{outputs:?}"
    );
    for at in [61.0, 600.0] {
        h.now = at;
        h.step(Event::Tick);
    }
    assert!(h.opens.is_empty(), "{:?}", h.opens);
}

#[test]
fn pending_probe_keeps_the_key() {
    let (store, config) = enrolled_device();
    let mut h = Harness::with_config(vec![route("http://lan.local", RouteKind::Lan)], config);
    h.step(Event::Start);
    let socket = h.opens[0].0;
    h.step(Event::Socket(SocketEvent::Opened(socket)));
    h.step(Event::Socket(SocketEvent::Text(socket, challenge())));
    h.step(Event::Socket(SocketEvent::Text(socket, json!({"id":"route-probe-authenticate","ok":false,"err":{"code":"DEVICE_PENDING","message":"pending"}}).to_string())));
    assert_eq!(store.load("host-1").and_then(|r| r.credential).as_deref(), Some("device-credential"));
}

#[test]
fn standby_rotates_past_stale_lan_to_healthy_tailnet() {
    let mut h = Harness::new(vec![route("http://lan.local", RouteKind::Lan), route("http://tail.local", RouteKind::Tailnet), route("https://tunnel.example.com", RouteKind::Tunnel)]);
    h.step(Event::Start);
    h.now = 0.250;
    h.step(Event::Tick);
    let tunnel = h.opens.last().unwrap().0;
    h.step(Event::Socket(SocketEvent::Opened(tunnel)));
    h.step(Event::Socket(SocketEvent::Text(tunnel, challenge())));
    h.step(Event::Socket(SocketEvent::Text(tunnel, auth_ok())));
    h.step(Event::Tick);
    h.now = 3.250;
    h.step(Event::Tick);
    let tail = h.opens.last().unwrap().0;
    assert!(h.opens.last().unwrap().1.contains("tail.local"));
    h.step(Event::Socket(SocketEvent::Opened(tail)));
    h.step(Event::Socket(SocketEvent::Text(tail, challenge())));
    h.step(Event::Socket(SocketEvent::Text(tail, auth_ok())));
    h.now = 13.249;
    h.step(Event::Tick);
    assert_eq!(h.client.winner().unwrap().route.kind, RouteKind::Tunnel);
    h.now = 13.250;
    h.step(Event::Tick);
    h.now = 20.0;
    h.step(Event::Tick);
    assert_eq!(h.client.winner().unwrap().route.kind, RouteKind::Tailnet);
}

#[test]
fn adopted_connect_grant_probe_enrolls_device_credential_and_clears_grant() {
    let store = Arc::new(MemoryDeviceStore::new());
    let device = DeviceAuth::new(store.clone());
    device
        .ensure_key_record("host-1", Some("spki-1"))
        .expect("generate device key");
    device.set_connect_grant("host-1", Some("grant-token-1".into()));
    assert!(device.has_connect_grant("host-1"));
    assert!(device.can_authenticate_route("host-1"));

    let routes = vec![route("http://192.168.1.20:8080", RouteKind::Lan)];
    let race_cfg = RouteRaceConfig {
        host_id: "host-1".into(),
        public_spki: "spki-1".into(),
        routes: routes.clone(),
        page_protocol: None,
        last_successful_url: None,
        authenticate_payload: Arc::new(device.route_payload_factory("tab-1".into(), "dev-1".into())),
    };
    let cfg = Config {
        device: Some(device.clone()),
        token: None,
        ..config()
    };
    let mut h = Harness {
        client: RacingWsClient::new(WsClient::new(cfg), Some(race_cfg)),
        now: 0.0,
        opens: Vec::new(),
        sent: Vec::new(),
        closes: Vec::new(),
    };
    h.step(Event::Start);
    h.probe_text(challenge());
    h.probe_text(
        json!({
            "id": "route-probe-authenticate",
            "ok": true,
            "payload": {
                "version": 2,
                "host": {"id": "host-1", "displayName": "Host", "publicSpki": "spki-1", "generation": 1},
                "device": {"id": "dev-enrolled", "approval": "approved", "access": "full-control"},
                "credential": "persisted-device-cred",
                "historyMode": "server"
            }
        })
        .to_string(),
    );

    assert!(!device.has_connect_grant("host-1"), "grant cleared after enrollment");
    assert!(device.restore("host-1"), "enrolled credential persisted to store");
    assert_eq!(
        store.load("host-1").and_then(|r| r.credential).as_deref(),
        Some("persisted-device-cred")
    );
}

#[test]
fn e2ee_relay_switches_mid_chat_to_healthy_lan_without_losing_events() {
    use base64::Engine;
    use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64;
    use model::remote::ROUTE_STANDBY_HEALTH_MS;
    use ring::aead::{AES_256_GCM, Aad, LessSafeKey, UnboundKey};
    use ring::agreement::{
        ECDH_P256, EphemeralPrivateKey, UnparsedPublicKey as AgreementPublicKey, agree_ephemeral,
    };
    use ring::hkdf::{HKDF_SHA256, Salt};
    use ring::rand::SystemRandom;
    use ring::signature::{ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair, KeyPair};
    use crate::e2ee::{
        Aes256KeyLen, DIR_CLIENT_TO_HOST, DIR_HOST_TO_CLIENT, E2EE_VERSION, E2eeClientFrame,
        E2eeEncryptedFrame, E2eeHelloFrame, decode_p256_spki_raw, e2ee_hello_transcript,
        encode_p256_spki, make_nonce,
    };

    let rng = SystemRandom::new();
    let host_pkcs8 =
        EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &rng).unwrap();
    let host_pair =
        EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, host_pkcs8.as_ref(), &rng)
            .unwrap();
    let host_spki = encode_p256_spki(host_pair.public_key().as_ref());

    let store = Arc::new(MemoryDeviceStore::new());
    let mut record = generate_device_key().unwrap();
    record.host_public_spki = Some(host_spki.clone());
    record.credential = Some("device-credential".into());
    record.device_id = Some("registry-device".into());
    store.save("host-1", &record);
    let device = DeviceAuth::new(store);
    assert!(device.restore("host-1"));

    let routes = vec![
        route("http://192.168.1.20:8080", RouteKind::Lan),
        route("https://connect.example.com", RouteKind::Relay),
    ];
    let race_cfg = RouteRaceConfig {
        host_id: "host-1".into(),
        public_spki: host_spki.clone(),
        routes,
        page_protocol: None,
        last_successful_url: None,
        authenticate_payload: Arc::new(device.route_payload_factory("tab-1".into(), "dev-1".into())),
    };
    let mut h = Harness {
        client: RacingWsClient::new(
            WsClient::new(Config {
                device: Some(device),
                token: None,
                ..config()
            }),
            Some(race_cfg),
        ),
        now: 0.0,
        opens: Vec::new(),
        sent: Vec::new(),
        closes: Vec::new(),
    };

    // 1. Initial LAN attempt fails and fallback delay elapses -> E2EE Relay probe starts.
    h.step(Event::Start);
    assert_eq!(h.opens.len(), 1);
    let initial_lan = h.opens[0].0;
    assert_eq!(h.opens[0].1, "ws://192.168.1.20:8080/ws");
    h.now = 0.250;
    h.step(Event::Tick);
    h.step(Event::Socket(SocketEvent::Closed {
        socket: initial_lan,
        code: Some(1006),
    }));
    assert_eq!(h.opens.len(), 2);
    let relay_socket = h.opens[1].0;
    assert_eq!(
        h.opens[1].1,
        "wss://connect.example.com/v1/relay/host-1/ws"
    );

    // 2. Perform signed E2EE handshake on relay_socket.
    let host_eph_priv = EphemeralPrivateKey::generate(&ECDH_P256, &rng).unwrap();
    let host_eph_pub = host_eph_priv.compute_public_key().unwrap();
    let eph_spki = encode_p256_spki(host_eph_pub.as_ref());
    let hello_sig = host_pair
        .sign(
            &rng,
            e2ee_hello_transcript("host-1", "chan-failover", &eph_spki).as_bytes(),
        )
        .unwrap();
    let hello = serde_json::to_string(&E2eeHelloFrame {
        kind: "e2ee_hello".into(),
        version: E2EE_VERSION,
        host_id: "host-1".into(),
        channel_id: "chan-failover".into(),
        host_public_spki: host_spki.clone(),
        ephemeral_spki: eph_spki,
        signature: B64.encode(hello_sig.as_ref()),
    })
    .unwrap();
    h.step(Event::Socket(SocketEvent::Opened(relay_socket)));
    h.step(Event::Socket(SocketEvent::Text(relay_socket, hello)));

    let client_reply_val = h
        .sent
        .iter()
        .find(|(s, f)| *s == relay_socket && f["type"] == "e2ee_client")
        .expect("e2ee_client frame sent")
        .1
        .clone();
    let client_reply: E2eeClientFrame = serde_json::from_value(client_reply_val).unwrap();
    let client_raw = decode_p256_spki_raw(&client_reply.ephemeral_spki).unwrap();
    let shared = agree_ephemeral(
        host_eph_priv,
        &AgreementPublicKey::new(&ECDH_P256, &client_raw),
        |s| s.to_vec(),
    )
    .unwrap();
    let prk = Salt::new(HKDF_SHA256, b"chan-failover").extract(&shared);
    let mut c2h = [0u8; 32];
    prk.expand(&[b"troupe-e2ee-c2h-v1"], Aes256KeyLen)
        .and_then(|okm| okm.fill(&mut c2h))
        .unwrap();
    let mut h2c = [0u8; 32];
    prk.expand(&[b"troupe-e2ee-h2c-v1"], Aes256KeyLen)
        .and_then(|okm| okm.fill(&mut h2c))
        .unwrap();
    let host_recv = LessSafeKey::new(UnboundKey::new(&AES_256_GCM, &c2h).unwrap());
    let host_send = LessSafeKey::new(UnboundKey::new(&AES_256_GCM, &h2c).unwrap());
    let mut h2c_seq = 0_u64;
    let mut seal_h2c = |plain: Value| -> String {
        let mut buf = plain.to_string().into_bytes();
        host_send
            .seal_in_place_append_tag(
                make_nonce(DIR_HOST_TO_CLIENT, h2c_seq),
                Aad::empty(),
                &mut buf,
            )
            .unwrap();
        let frame = serde_json::to_string(&E2eeEncryptedFrame {
            kind: "e2ee_msg".into(),
            seq: h2c_seq,
            ct: B64.encode(&buf),
        })
        .unwrap();
        h2c_seq += 1;
        frame
    };
    let open_c2h = |frame_val: &Value| -> Value {
        let enc: E2eeEncryptedFrame = serde_json::from_value(frame_val.clone()).unwrap();
        assert_eq!(enc.kind, "e2ee_msg");
        let mut ct = B64.decode(&enc.ct).unwrap();
        let plain = host_recv
            .open_in_place(make_nonce(DIR_CLIENT_TO_HOST, enc.seq), Aad::empty(), &mut ct)
            .unwrap();
        serde_json::from_slice(plain).unwrap()
    };

    let pinned_challenge = json!({
        "sid": null,
        "seq": 0,
        "type": "authChallenge",
        "payload": {
            "version": 2,
            "hostId": "host-1",
            "publicSpki": host_spki,
            "nonce": "nonce-relay",
            "expiresAt": 30_000,
            "carrier": "ws"
        }
    });
    let pinned_auth_ok = json!({
        "id": "route-probe-authenticate",
        "ok": true,
        "payload": {
            "version": 2,
            "host": {"id": "host-1", "displayName": "Host", "publicSpki": host_spki, "generation": 1},
            "device": {"id": "registry-device", "approval": "approved", "access": "full-control"},
            "historyMode": "server"
        }
    });
    h.step(Event::Socket(SocketEvent::Text(
        relay_socket,
        seal_h2c(pinned_challenge.clone()),
    )));
    let adopted = h.step(Event::Socket(SocketEvent::Text(
        relay_socket,
        seal_h2c(pinned_auth_ok.clone()),
    )));
    assert_eq!(h.client.winner().unwrap().route.kind, RouteKind::Relay);
    assert_eq!(moves(&adopted), [("host-1", "https://connect.example.com/v1/relay/host-1")]);

    // 3. Subscribe chat "s1" and send a prompt over E2EE relay; assert zero plaintext on relay wire.
    h.step(Event::Command(Command::Subscribe {
        session_id: "s1".into(),
        cursor: Cursor::default(),
    }));
    h.step(Event::Command(Command::Call {
        call: 1,
        kind: WsRequestType::SendPrompt,
        payload: json!({"sessionId": "s1", "text": "secret-prompt-over-relay"}),
        ledgered: true,
    }));

    let relay_post_handshake: Vec<&Value> = h
        .sent
        .iter()
        .filter(|(s, f)| *s == relay_socket && f["type"] != "e2ee_client")
        .map(|(_, f)| f)
        .collect();
    assert_eq!(
        relay_post_handshake.len(),
        3,
        "authenticate + subscribe + send_prompt all sealed"
    );
    for wire_frame in &relay_post_handshake {
        assert_eq!(wire_frame["type"], "e2ee_msg");
        let raw = wire_frame.to_string();
        assert!(!raw.contains("secret-prompt-over-relay"));
        assert!(!raw.contains("subscribe"));
        assert!(!raw.contains("\"s1\""));
    }
    let decrypted_sub = open_c2h(relay_post_handshake[1]);
    assert_eq!(decrypted_sub["type"], "subscribe");
    assert_eq!(decrypted_sub["payload"]["sessionId"], "s1");

    // Host replies to subscribe and streams seq: 1 over encrypted relay.
    h.step(Event::Socket(SocketEvent::Text(
        relay_socket,
        seal_h2c(json!({
            "id": decrypted_sub["id"],
            "ok": true,
            "payload": {"sessionId": "s1", "replayed": 0, "logEpoch": "e1", "headSeq": 0}
        })),
    )));
    let ev1_out = h.step(Event::Socket(SocketEvent::Text(
        relay_socket,
        seal_h2c(json!({
            "sid": "s1",
            "seq": 1,
            "type": "message_chunk",
            "payload": {"content": {"type": "text", "text": "chunk-1"}}
        })),
    )));
    assert_eq!(
        ev1_out
            .iter()
            .filter(|o| matches!(o, Output::Event(ev) if ev.seq == 1))
            .count(),
        1
    );
    assert_eq!(h.client.inner().cursor("s1").unwrap().last_seq, 1);

    // 4. Standby probes LAN, waits full ROUTE_STANDBY_HEALTH_MS (10s), and switches voluntarily.
    h.now = 1.0;
    h.step(Event::Tick);
    let standby_lan = h.opens.last().unwrap().0;
    assert_ne!(standby_lan, relay_socket);
    assert_eq!(h.opens.last().unwrap().1, "ws://192.168.1.20:8080/ws");
    h.step(Event::Socket(SocketEvent::Opened(standby_lan)));
    h.step(Event::Socket(SocketEvent::Text(
        standby_lan,
        pinned_challenge.to_string(),
    )));
    h.step(Event::Socket(SocketEvent::Text(
        standby_lan,
        pinned_auth_ok.to_string(),
    )));

    let health_s = ROUTE_STANDBY_HEALTH_MS as f64 / 1_000.0;
    assert_eq!(ROUTE_STANDBY_HEALTH_MS, 10_000);
    h.now = 1.0 + health_s - 0.001;
    h.step(Event::Tick);
    assert_eq!(
        h.client.winner().unwrap().route.kind,
        RouteKind::Relay,
        "must wait full ROUTE_STANDBY_HEALTH_MS before switching"
    );

    h.now = 1.0 + health_s;
    h.step(Event::Tick);
    assert!(
        h.closes.contains(&relay_socket),
        "voluntary switch retires the encrypted relay socket"
    );

    // Stray late frame on retired relay_socket is ignored completely.
    let stray = h.step(Event::Socket(SocketEvent::Text(
        relay_socket,
        seal_h2c(json!({
            "sid": "s1",
            "seq": 99,
            "type": "message_chunk",
            "payload": {"content": {"type": "text", "text": "stale"}}
        })),
    )));
    assert!(stray.is_empty());

    // Inner backoff completes -> adopts already-authenticated standby_lan with adopted_e2ee cleared.
    h.now = 20.0;
    h.step(Event::Tick);
    assert_eq!(h.client.winner().unwrap().route.kind, RouteKind::Lan);

    let lan_sub = h
        .sent
        .iter()
        .find(|(s, f)| *s == standby_lan && f["type"] == "subscribe")
        .expect("re-subscribes in plaintext on direct LAN after relay cipher retirement")
        .1
        .clone();
    assert_eq!(
        lan_sub["payload"],
        json!({"sessionId": "s1", "lastSeq": 1, "logEpoch": "e1"})
    );

    h.step(Event::Socket(SocketEvent::Text(
        standby_lan,
        json!({
            "id": lan_sub["id"],
            "ok": true,
            "payload": {"sessionId": "s1", "replayed": 0, "logEpoch": "e1", "headSeq": 1}
        })
        .to_string(),
    )));
    // Duplicate seq: 1 is dropped; seq: 2 is delivered cleanly on LAN.
    let dup_out = h.step(Event::Socket(SocketEvent::Text(
        standby_lan,
        json!({
            "sid": "s1",
            "seq": 1,
            "type": "message_chunk",
            "payload": {"content": {"type": "text", "text": "chunk-1"}}
        })
        .to_string(),
    )));
    assert!(
        !dup_out.iter().any(|o| matches!(o, Output::Event(_))),
        "replayed seq 1 must not duplicate"
    );
    let ev2_out = h.step(Event::Socket(SocketEvent::Text(
        standby_lan,
        json!({
            "sid": "s1",
            "seq": 2,
            "type": "message_chunk",
            "payload": {"content": {"type": "text", "text": "chunk-2"}}
        })
        .to_string(),
    )));
    assert_eq!(
        ev2_out
            .iter()
            .filter(|o| matches!(o, Output::Event(ev) if ev.seq == 2))
            .count(),
        1
    );
    assert_eq!(h.client.inner().cursor("s1").unwrap().last_seq, 2);
}

/// #2844 review: a fresh device that redeems a relay pairing code inside the
/// relay probe's E2EE channel adopts that route with the issued credential.
/// Before the fix the inner machine refused the local challenge for want of a
/// credential (`DEVICE_AUTH_UNAVAILABLE`) and never saved the one issued.
#[test]
fn a_relay_pairing_enrollment_is_adopted_with_its_issued_credential() {
    use base64::Engine;
    use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64;
    use ring::aead::{AES_256_GCM, Aad, LessSafeKey, UnboundKey};
    use ring::agreement::{
        ECDH_P256, EphemeralPrivateKey, UnparsedPublicKey as AgreementPublicKey, agree_ephemeral,
    };
    use ring::hkdf::{HKDF_SHA256, Salt};
    use ring::rand::SystemRandom;
    use ring::signature::{ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair, KeyPair};
    use crate::e2ee::{
        Aes256KeyLen, DIR_CLIENT_TO_HOST, DIR_HOST_TO_CLIENT, E2EE_VERSION, E2eeClientFrame,
        E2eeEncryptedFrame, E2eeHelloFrame, decode_p256_spki_raw, e2ee_hello_transcript,
        encode_p256_spki, make_nonce,
    };

    let rng = SystemRandom::new();
    let host_pkcs8 = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &rng).unwrap();
    let host_pair =
        EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, host_pkcs8.as_ref(), &rng).unwrap();
    let host_spki = encode_p256_spki(host_pair.public_key().as_ref());

    let store = Arc::new(MemoryDeviceStore::new());
    let device = DeviceAuth::with_relay_pairing(
        store.clone(),
        crate::device::Pairing {
            code: "relay-code".into(),
            host_id: "host-1".into(),
            fingerprint: crate::device::host_fingerprint(&host_spki).unwrap(),
        },
    );
    // Saved routes include LAN; while the code is unspent only the relay races.
    let routes = vec![
        route("http://192.168.1.20:8080", RouteKind::Lan),
        route("https://connect.example.com", RouteKind::Relay),
    ];
    let race_cfg = RouteRaceConfig {
        host_id: "host-1".into(),
        public_spki: host_spki.clone(),
        routes,
        page_protocol: None,
        last_successful_url: None,
        authenticate_payload: Arc::new(device.route_payload_factory("tab-1".into(), "dev-1".into())),
    };
    let mut h = Harness {
        client: RacingWsClient::new(
            WsClient::new(Config { device: Some(device.clone()), token: None, ..config() }),
            Some(race_cfg),
        ),
        now: 0.0,
        opens: Vec::new(),
        sent: Vec::new(),
        closes: Vec::new(),
    };
    h.step(Event::Start);
    for _ in 0..4 {
        if !h.opens.is_empty() {
            break;
        }
        h.now += 1.0;
        h.step(Event::Tick);
    }
    assert_eq!(h.opens.len(), 1, "only the relay route races: {:?}", h.opens);
    let (relay_socket, url) = h.opens[0].clone();
    assert_eq!(url, "wss://connect.example.com/v1/relay/host-1/ws");

    let host_eph = EphemeralPrivateKey::generate(&ECDH_P256, &rng).unwrap();
    let eph_spki = encode_p256_spki(host_eph.compute_public_key().unwrap().as_ref());
    let sig = host_pair
        .sign(&rng, e2ee_hello_transcript("host-1", "chan-pair", &eph_spki).as_bytes())
        .unwrap();
    let hello = serde_json::to_string(&E2eeHelloFrame {
        kind: "e2ee_hello".into(),
        version: E2EE_VERSION,
        host_id: "host-1".into(),
        channel_id: "chan-pair".into(),
        host_public_spki: host_spki.clone(),
        ephemeral_spki: eph_spki,
        signature: B64.encode(sig.as_ref()),
    })
    .unwrap();
    h.step(Event::Socket(SocketEvent::Opened(relay_socket)));
    h.step(Event::Socket(SocketEvent::Text(relay_socket, hello)));
    let reply = h
        .sent
        .iter()
        .find(|(s, f)| *s == relay_socket && f["type"] == "e2ee_client")
        .expect("e2ee_client frame sent")
        .1
        .clone();
    let reply: E2eeClientFrame = serde_json::from_value(reply).unwrap();
    let client_raw = decode_p256_spki_raw(&reply.ephemeral_spki).unwrap();
    let shared =
        agree_ephemeral(host_eph, &AgreementPublicKey::new(&ECDH_P256, &client_raw), |s| s.to_vec()).unwrap();
    let prk = Salt::new(HKDF_SHA256, b"chan-pair").extract(&shared);
    let key = |info: &[u8]| {
        let mut k = [0u8; 32];
        prk.expand(&[info], Aes256KeyLen).and_then(|okm| okm.fill(&mut k)).unwrap();
        LessSafeKey::new(UnboundKey::new(&AES_256_GCM, &k).unwrap())
    };
    let host_recv = key(b"troupe-e2ee-c2h-v1");
    let host_send = key(b"troupe-e2ee-h2c-v1");
    let mut seq = 0_u64;
    let mut seal = |plain: Value| -> String {
        let mut buf = plain.to_string().into_bytes();
        host_send
            .seal_in_place_append_tag(make_nonce(DIR_HOST_TO_CLIENT, seq), Aad::empty(), &mut buf)
            .unwrap();
        let frame = serde_json::to_string(&E2eeEncryptedFrame { kind: "e2ee_msg".into(), seq, ct: B64.encode(&buf) })
            .unwrap();
        seq += 1;
        frame
    };
    let open = |frame: &Value| -> Value {
        let enc: E2eeEncryptedFrame = serde_json::from_value(frame.clone()).unwrap();
        let mut ct = B64.decode(&enc.ct).unwrap();
        let plain = host_recv
            .open_in_place(make_nonce(DIR_CLIENT_TO_HOST, enc.seq), Aad::empty(), &mut ct)
            .unwrap();
        serde_json::from_slice(plain).unwrap()
    };

    let challenge = json!({
        "sid": null, "seq": 0, "type": "authChallenge",
        "payload": { "version": 2, "hostId": "host-1", "publicSpki": host_spki,
                     "nonce": "nonce-pair", "expiresAt": 30_000, "carrier": "ws" }
    });
    h.step(Event::Socket(SocketEvent::Text(relay_socket, seal(challenge))));
    let auth = h
        .sent
        .iter()
        .filter(|(s, f)| *s == relay_socket && f["type"] == "e2ee_msg")
        .map(|(_, f)| open(f))
        .find(|f| f["type"] == "authenticate")
        .expect("the probe authenticates inside the E2EE channel");
    assert_eq!(auth["payload"]["pairingCode"], "relay-code");

    let enrolled = json!({
        "id": "route-probe-authenticate",
        "ok": true,
        "payload": {
            "version": 2,
            "host": {"id": "host-1", "displayName": "Host", "publicSpki": host_spki, "generation": 1},
            "device": {"id": "dev-enrolled", "approval": "approved", "access": "full-control"},
            "credential": "issued-credential",
            "historyMode": "server"
        }
    });
    let outputs = h.step(Event::Socket(SocketEvent::Text(relay_socket, seal(enrolled))));
    assert_eq!(h.client.winner().unwrap().route.kind, RouteKind::Relay);
    assert!(
        !format!("{outputs:?}").contains("DEVICE_AUTH_UNAVAILABLE"),
        "the adopted route was refused locally: {outputs:?}"
    );
    assert_eq!(
        store.load("host-1").and_then(|r| r.credential).as_deref(),
        Some("issued-credential"),
        "the issued credential is saved"
    );

    // The adopted session is live: a subscribe goes out, sealed, on the relay socket.
    h.step(Event::Command(Command::Subscribe { session_id: "s1".into(), cursor: Cursor::default() }));
    let subscribed = h
        .sent
        .iter()
        .filter(|(s, f)| *s == relay_socket && f["type"] == "e2ee_msg")
        .map(|(_, f)| open(f))
        .any(|f| f["type"] == "subscribe");
    assert!(subscribed, "the adopted relay session did not authenticate");
}
