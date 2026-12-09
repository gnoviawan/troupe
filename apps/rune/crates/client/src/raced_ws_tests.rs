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
    let store = Arc::new(MemoryDeviceStore::new());
    let mut record = generate_device_key().unwrap();
    record.host_public_spki = Some("spki-1".into());
    record.credential = Some("device-credential".into());
    record.device_id = Some("registry-device".into());
    store.save("host-1", &record);
    let device = DeviceAuth::new(store);
    assert!(device.restore("host-1"));
    Config { device: Some(device), ..config() }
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
