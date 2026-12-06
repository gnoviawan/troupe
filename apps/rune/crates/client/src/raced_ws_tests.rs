use std::sync::Arc;

use model::remote::{ROUTE_FALLBACK_DELAY_MS, SavedHostRoute, SavedRouteSource};
use rune_core::machine::Attempt;
use serde_json::{Value, json};
use troupe_protocol::ws::{RouteKind, WsRequestType};

use super::*;
use crate::cursor::Cursor;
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
        authenticate_payload: Arc::new(|_| json!({"version":2,"credential":"credential","signature":"signed"})),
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

struct Harness {
    client: RacingWsClient,
    now: f64,
    opens: Vec<(Attempt, String)>,
    sent: Vec<(Attempt, Value)>,
    closes: Vec<Attempt>,
}

impl Harness {
    fn new(routes: Vec<SavedHostRoute>) -> Self {
        let inner = WsClient::new(config());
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
    assert_eq!(host.opens.len(), 3);
    assert_eq!(host.opens[2].0, Attempt(1), "the inner machine's original attempt opens after the race");
    assert_eq!(host.opens[2].1, "wss://tunnel.example.com/ws");
    assert!(host.closes.contains(&host.opens[0].0));
    let winner = host.client.winner().unwrap();
    assert_eq!(winner.route.url, "https://tunnel.example.com");
    assert_eq!(winner.host_id, "host-1");
    assert_eq!(winner.advertised_routes.as_ref().unwrap()[0].url, "https://tunnel.example.com");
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
    assert_eq!(main, Attempt(1));
    host.step(Event::Socket(SocketEvent::Opened(main)));

    let auth = host.sent.iter().find(|(socket, frame)| *socket == main && frame["type"] == "authenticate").unwrap().1.clone();
    host.step(Event::Socket(SocketEvent::Text(
        main,
        json!({"id":auth["id"],"ok":true,"payload":{"historyMode":"server"}}).to_string(),
    )));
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
    host.step(Event::Socket(SocketEvent::Opened(winner.0)));
    let auth = host.sent.iter().filter(|(socket, frame)| *socket == winner.0 && frame["type"] == "authenticate").last().unwrap().1.clone();
    host.step(Event::Socket(SocketEvent::Text(
        winner.0,
        json!({"id":auth["id"],"ok":true,"payload":{"historyMode":"server"}}).to_string(),
    )));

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
