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

#[test]
fn webcrypto_pending_signature_completes_before_sealing_e2ee_relay_authenticate() {
    use base64::Engine;
    use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64;
    use ring::aead::{AES_256_GCM, Aad, LessSafeKey, UnboundKey};
    use ring::agreement::{ECDH_P256, EphemeralPrivateKey, UnparsedPublicKey as AgreementPublicKey, agree_ephemeral};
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
    let host_eph_priv = EphemeralPrivateKey::generate(&ECDH_P256, &rng).unwrap();
    let host_eph_pub = host_eph_priv.compute_public_key().unwrap();
    let eph_spki = encode_p256_spki(host_eph_pub.as_ref());
    let hello_sig = host_pair
        .sign(
            &rng,
            e2ee_hello_transcript("host-1", "chan-probe", &eph_spki).as_bytes(),
        )
        .unwrap();
    let hello = serde_json::to_string(&E2eeHelloFrame {
        kind: "e2ee_hello".into(),
        version: E2EE_VERSION,
        host_id: "host-1".into(),
        channel_id: "chan-probe".into(),
        host_public_spki: host_spki.clone(),
        ephemeral_spki: eph_spki,
        signature: B64.encode(hello_sig.as_ref()),
    })
    .unwrap();

    let cfg = ProbeConfig {
        base_url: "https://connect.example.com/v1/relay/host-1".into(),
        expected_host_id: "host-1".into(),
        expected_public_spki: host_spki.clone(),
        authenticate_payload: std::sync::Arc::new(|_| {
            Ok(json!({
                "version": 2,
                "connectGrant": "grant-secret-token",
                "publicSpki": "browser-device-spki",
                "signature": crate::device::WEBCRYPTO_SIGNATURE_PENDING,
            }))
        }),
    };
    let mut probe = RouteProbe::new_relay(cfg);
    let fx = start(&mut probe);
    assert_eq!(
        fx,
        vec![Effect::Open {
            socket: Attempt(1),
            url: "wss://connect.example.com/v1/relay/host-1/ws".into(),
        }]
    );

    let fx: Vec<_> = probe.step(text(1, hello), 0.1).into_iter().collect();
    let Effect::Send { text: client_reply_raw, .. } = &fx[0] else {
        panic!("expected e2ee_client reply");
    };
    let client_reply: E2eeClientFrame = serde_json::from_str(client_reply_raw).unwrap();
    let client_raw = decode_p256_spki_raw(&client_reply.ephemeral_spki).unwrap();
    let shared = agree_ephemeral(
        host_eph_priv,
        &AgreementPublicKey::new(&ECDH_P256, &client_raw),
        |s| s.to_vec(),
    )
    .unwrap();
    let prk = Salt::new(HKDF_SHA256, b"chan-probe").extract(&shared);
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

    let seal_h2c = |seq: u64, plain: &str| -> String {
        let mut buf = plain.as_bytes().to_vec();
        host_send
            .seal_in_place_append_tag(make_nonce(DIR_HOST_TO_CLIENT, seq), Aad::empty(), &mut buf)
            .unwrap();
        serde_json::to_string(&E2eeEncryptedFrame {
            kind: "e2ee_msg".into(),
            seq,
            ct: B64.encode(&buf),
        })
        .unwrap()
    };

    let chall_plain = challenge("host-1", &host_spki);
    let fx: Vec<_> = probe
        .step(text(1, seal_h2c(0, &chall_plain)), 0.2)
        .into_iter()
        .collect();
    assert_eq!(fx.len(), 1);
    let Effect::Sign {
        socket,
        public_spki,
        transcript,
        await_commit,
    } = &fx[0]
    else {
        panic!("expected Effect::Sign before E2EE sealing, got {fx:?}");
    };
    assert_eq!(*socket, Attempt(1));
    assert_eq!(public_spki, "browser-device-spki");
    assert!(*await_commit, "a Connect grant enrolls a new key, so it waits for IndexedDB");
    let expected_challenge: troupe_protocol::ws::AuthChallenge =
        serde_json::from_value(serde_json::from_str::<Value>(&chall_plain).unwrap()["payload"].clone())
            .unwrap();
    assert_eq!(
        transcript,
        &crate::device::transcript(&expected_challenge, "grant-secret-token", "browser-device-spki")
    );

    let fx: Vec<_> = probe
        .step(
            Event::Socket(SocketEvent::Signed {
                socket: Attempt(1),
                signature: Some("real-webcrypto-signature".into()),
            }),
            0.3,
        )
        .into_iter()
        .collect();
    assert_eq!(fx.len(), 1);
    let Effect::Send { text: auth_wire, .. } = &fx[0] else {
        panic!("expected sealed authenticate send");
    };
    assert!(!auth_wire.contains("grant-secret-token"));
    assert!(!auth_wire.contains("real-webcrypto-signature"));
    assert!(!auth_wire.contains(crate::device::WEBCRYPTO_SIGNATURE_PENDING));

    let enc: E2eeEncryptedFrame = serde_json::from_str(auth_wire).unwrap();
    assert_eq!(enc.kind, "e2ee_msg");
    assert_eq!(enc.seq, 0);
    let mut ct = B64.decode(&enc.ct).unwrap();
    let plain_bytes = host_recv
        .open_in_place(make_nonce(DIR_CLIENT_TO_HOST, 0), Aad::empty(), &mut ct)
        .unwrap();
    let auth_frame: Value = serde_json::from_slice(plain_bytes).unwrap();
    assert_eq!(auth_frame["type"], "authenticate");
    assert_eq!(auth_frame["payload"]["connectGrant"], "grant-secret-token");
    assert_eq!(auth_frame["payload"]["signature"], "real-webcrypto-signature");

    let ok_plain = json!({
        "id": "route-probe-authenticate",
        "ok": true,
        "payload": {
            "host": {"id": "host-1", "displayName": "Host", "publicSpki": host_spki, "generation": 1},
            "credential": "enrolled-cred-99"
        }
    })
    .to_string();
    let fx: Vec<_> = probe
        .step(text(1, seal_h2c(1, &ok_plain)), 0.4)
        .into_iter()
        .collect();
    let Effect::Output(Output::Authenticated(success)) = &fx[0] else {
        panic!("expected authenticated output");
    };
    assert_eq!(success.credential.as_deref(), Some("enrolled-cred-99"));
    let debug_str = format!("{success:?}");
    assert!(debug_str.contains("[REDACTED]"));
    assert!(!debug_str.contains("enrolled-cred-99"));
}

fn authenticated_with(extra: Value) -> ProbeSuccess {
    let mut probe = RouteProbe::new(config(json!({"version":2})));
    start(&mut probe);
    probe.step(text(1, challenge("host-1", "spki-1")), 0.1);
    let mut payload = json!({
        "host":{"id":"host-1","displayName":"Host","publicSpki":"spki-1","generation":1},
        "device":{"id":"dev-1","approval":"pending"}
    });
    if let (Some(p), Some(e)) = (payload.as_object_mut(), extra.as_object()) {
        p.extend(e.clone());
    }
    let reply = json!({ "id":"route-probe-authenticate", "ok":true, "payload": payload }).to_string();
    let fx = probe.step(text(1, reply), 0.2).into_iter().collect::<Vec<_>>();
    let Effect::Output(Output::Authenticated(success)) = fx.into_iter().next().expect("output") else {
        panic!("probe authenticated")
    };
    success
}

#[test]
fn a_pending_approval_code_survives_route_adoption_and_stays_out_of_debug() {
    let success = authenticated_with(json!({ "approvalCode": "482913" }));
    assert_eq!(success.approval_code.as_deref(), Some("482913"));
    assert!(!format!("{success:?}").contains("482913"), "the code is redacted in Debug");
    let replayed = crate::raced_ws::authenticated_payload(&success);
    assert_eq!(replayed["approvalCode"], json!("482913"), "the racer's synthetic reply keeps it");

    let success = authenticated_with(json!({}));
    assert_eq!(success.approval_code, None);
    assert!(crate::raced_ws::authenticated_payload(&success).get("approvalCode").is_none());
}

#[test]
fn a_browser_signed_credential_does_not_wait_for_the_indexeddb_commit() {
    let mut probe = RouteProbe::new(config(json!({
        "version": 2,
        "credential": "issued-credential",
        "publicSpki": "browser-device-spki",
        "signature": crate::device::WEBCRYPTO_SIGNATURE_PENDING,
    })));
    start(&mut probe);
    let fx = probe.step(text(1, challenge("host-1", "spki-1")), 0.2).into_iter().collect::<Vec<_>>();
    let [Effect::Sign { await_commit, .. }] = fx.as_slice() else {
        panic!("expected one Effect::Sign, got {fx:?}");
    };
    assert!(!await_commit, "a failing IndexedDB must not hold back an issued credential");
}
