use rune_core::machine::Attempt;
use serde_json::{Value, json};
use troupe_protocol::ws::{AcpRuntimePolicy, HistoryMode};

use super::*;
use crate::machine::{Event, SocketEvent};

fn config(challenge_payload: Value) -> ProbeConfig {
    ProbeConfig {
        base_url: "http://192.168.1.20:8080".into(),
        expected_host_id: "host-1".into(),
        expected_public_spki: "spki-1".into(),
        authenticate_payload: std::sync::Arc::new(move |_| Ok(challenge_payload.clone())),
    }
}

fn start(probe: &mut RouteProbe) -> Vec<Effect<Output>> {
    probe.step(Event::Start, 0.0).into_iter().collect()
}

fn challenge(host: &str, key: &str) -> String {
    json!({
        "sid": null,
        "seq": 0,
        "type": "authChallenge",
        "payload": {
            "version": 2,
            "hostId": host,
            "publicSpki": key,
            "nonce": "nonce",
            "expiresAt": 30_000,
            "carrier": "ws"
        }
    })
    .to_string()
}

fn text(attempt: u32, text: String) -> Event<Command> {
    Event::Socket(SocketEvent::Text(Attempt(attempt), text))
}

#[test]
fn waits_for_the_pinned_challenge_before_sending_authentication_material() {
    let mut probe = RouteProbe::new(config(json!({"version":2,"credential":"secret","signature":"signed"})));
    let fx = start(&mut probe);
    assert_eq!(
        fx,
        vec![Effect::Open { socket: Attempt(1), url: "ws://192.168.1.20:8080/ws".into() }]
    );

    let fx = probe.step(
        text(1, json!({"sid":null,"seq":0,"type":"auth_required","payload":{}}).to_string()),
        0.1,
    );
    assert_eq!(fx.into_iter().collect::<Vec<_>>(), vec![]);
    let fx = probe.step(text(1, challenge("host-1", "spki-1")), 0.2).into_iter().collect::<Vec<_>>();
    let Effect::Send { socket, text } = &fx[0] else { panic!("challenge sends authenticate") };
    assert_eq!(*socket, Attempt(1));
    let frame: Value = serde_json::from_str(text).unwrap();
    assert_eq!(frame["id"], "route-probe-authenticate");
    assert_eq!(frame["type"], "authenticate");
    assert_eq!(frame["payload"], json!({"version":2,"credential":"secret","signature":"signed"}));
}

#[test]
fn a_challenge_for_another_host_or_key_never_sees_authentication_material() {
    for frame in [challenge("host-2", "spki-1"), challenge("host-1", "spki-2")] {
        let mut probe = RouteProbe::new(config(json!({"credential":"secret"})));
        start(&mut probe);
        let fx = probe.step(text(1, frame), 0.1).into_iter().collect::<Vec<_>>();
        assert_eq!(
            fx,
            vec![
                Effect::Close { socket: Attempt(1) },
                Effect::Output(Output::Failed(ProbeFailure {
                    code: None,
                    message: "route auth challenge did not match the pinned host identity".into(),
                })),
            ]
        );
    }
}

#[test]
fn an_authenticated_reply_must_report_the_pinned_host_and_key() {
    let mut probe = RouteProbe::new(config(json!({"version":2})));
    start(&mut probe);
    probe.step(text(1, challenge("host-1", "spki-1")), 0.1);
    let reply = json!({
        "id":"route-probe-authenticate",
        "ok":true,
        "payload":{
            "host":{"id":"host-1","displayName":"Host","publicSpki":"spki-1","generation":1},
            "routes":[{"url":"http://192.168.1.20:8080","kind":"lan","source":"advertised"}],
            "historyMode":"live_only",
            "runtimePolicy":{"turnTimeoutMs":0,"promptInactivityTimeoutMs":0,"pingIntervalMs":20_000,"pongTimeoutMs":75_000}
        }
    })
    .to_string();
    let fx = probe.step(text(1, reply), 0.2).into_iter().collect::<Vec<_>>();
    assert_eq!(fx.len(), 1);
    let Effect::Output(Output::Authenticated(success)) = &fx[0] else { panic!("probe authenticated") };
    assert_eq!(success.socket, Attempt(1));
    assert_eq!(success.host_id, "host-1");
    assert_eq!(success.public_spki.as_deref(), Some("spki-1"));
    assert_eq!(success.advertised_routes.as_ref().unwrap()[0].url, "http://192.168.1.20:8080");
    assert_eq!(success.history_mode, Some(HistoryMode::LiveOnly));
    assert_eq!(
        success.runtime_policy,
        Some(AcpRuntimePolicy {
            turn_timeout_ms: 0,
            prompt_inactivity_timeout_ms: 0,
            ping_interval_ms: 20_000,
            pong_timeout_ms: 75_000,
        })
    );
}

#[test]
fn a_wrong_host_reply_is_closed_and_never_wins() {
    let mut probe = RouteProbe::new(config(json!({"version":2})));
    start(&mut probe);
    probe.step(text(1, challenge("host-1", "spki-1")), 0.1);
    let reply = json!({
        "id":"route-probe-authenticate",
        "ok":true,
        "payload":{"host":{"id":"host-2","displayName":"Other","publicSpki":"spki-1","generation":1}}
    })
    .to_string();
    let fx = probe.step(text(1, reply), 0.2).into_iter().collect::<Vec<_>>();
    assert_eq!(
        fx,
        vec![
            Effect::Close { socket: Attempt(1) },
            Effect::Output(Output::Failed(ProbeFailure {
                code: None,
                message: "authenticated route reported a different host id".into(),
            })),
        ]
    );
}

#[test]
fn authentication_refusals_keep_their_wire_code() {
    let mut probe = RouteProbe::new(config(json!({"version":2})));
    start(&mut probe);
    probe.step(text(1, challenge("host-1", "spki-1")), 0.1);
    let reply = json!({
        "id":"route-probe-authenticate",
        "ok":false,
        "err":{"code":"DEVICE_PENDING","message":"waiting for approval"}
    })
    .to_string();
    let fx = probe.step(text(1, reply), 0.2).into_iter().collect::<Vec<_>>();
    assert_eq!(
        fx,
        vec![
            Effect::Close { socket: Attempt(1) },
            Effect::Output(Output::Failed(ProbeFailure {
                code: Some("DEVICE_PENDING".into()),
                message: "waiting for approval".into(),
            })),
        ]
    );
}

#[test]
fn secure_saved_base_urls_map_to_secure_socket_urls() {
    assert_eq!(RouteProbe::socket_url("https://host.example.com"), Some("wss://host.example.com/ws".into()));
    assert_eq!(RouteProbe::socket_url("http://192.168.1.20:8080"), Some("ws://192.168.1.20:8080/ws".into()));
}

#[test]
fn a_batched_auth_required_and_challenge_still_authenticates() {
    let mut probe = RouteProbe::new(config(json!({"version":2,"credential":"secret","signature":"signed"})));
    start(&mut probe);
    let batched = json!({
        "type":"events",
        "events":[
            {"sid":null,"seq":0,"type":"auth_required","payload":{}},
            serde_json::from_str::<Value>(&challenge("host-1", "spki-1")).unwrap(),
        ]
    })
    .to_string();
    let fx = probe.step(text(1, batched), 0.1).into_iter().collect::<Vec<_>>();
    assert!(matches!(fx.first(), Some(Effect::Send { .. })), "batched challenge sends authenticate");
    let Effect::Send { text, .. } = &fx[0] else { return };
    let frame: Value = serde_json::from_str(text).unwrap();
    assert_eq!(frame["payload"]["credential"], json!("secret"));
}

#[test]
fn a_payload_factory_error_closes_before_authentication_material_leaves() {
    let mut cfg = config(json!({"credential":"secret"}));
    cfg.authenticate_payload = std::sync::Arc::new(|_| Err("host key changed".into()));
    let mut probe = RouteProbe::new(cfg);
    start(&mut probe);
    let fx = probe.step(text(1, challenge("host-1", "spki-1")), 0.1).into_iter().collect::<Vec<_>>();
    assert!(matches!(fx.first(), Some(Effect::Close { .. })));
    assert!(!fx.iter().any(|effect| matches!(effect, Effect::Send { .. })));
}
