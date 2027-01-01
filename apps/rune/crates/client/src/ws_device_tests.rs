//! Signed-device `/ws` authentication. The host is scripted in memory; assertions
//! include exact request frames where the secret-bearing shape is the contract.

use std::sync::Arc;

use rune_core::machine::Attempt;
use serde_json::{Value, json};

use crate::device::{
    DeviceAuth, DeviceCredentialStore, DeviceKeyRecord, MemoryDeviceStore, Pairing,
    host_fingerprint,
};
use crate::link::Status;
use crate::machine::{Config, Effect, Event, HostLocalCredential, Machine, SocketEvent};
use crate::ws::{Command, Output, WsClient};

const HOST_KEY: &str =
    "MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEaxfR8uEsQkf4vOblY6RA8ncDfYEt6zOg9KE5RdiYwpZP40Li_hp_m47n60p8D54WK84zV2sxXs7LtkBoN79R9Q";

struct Host {
    client: WsClient,
    store: Arc<MemoryDeviceStore>,
    now: f64,
    socket: Option<Attempt>,
    sent: Vec<Value>,
    closed: Vec<Attempt>,
}

fn challenge() -> Value {
    json!({
        "sid": null,
        "seq": 0,
        "type": "authChallenge",
        "payload": {
            "version": 2,
            "hostId": "host",
            "publicSpki": HOST_KEY,
            "nonce": "nonce",
            "expiresAt": 30_000,
            "carrier": "ws"
        }
    })
}

fn auth_required() -> Value {
    json!({"sid":null,"seq":0,"type":"auth_required","payload":{}})
}

fn success(approval: &str) -> Value {
    json!({
        "version": 2,
        "host": {"id":"host","displayName":"Host","publicSpki":HOST_KEY,"generation":1},
        "device": {"id":"registry-device","approval":approval,"access":"full-control"},
        "capabilities": {"write":true,"hostLocal":false},
        "historyMode": "server",
        "protocolVersion": 7,
        "credential": "device-credential"
    })
}

impl Host {
    fn new() -> Self {
        paired_host()
    }

    fn step(&mut self, event: Event<Command>) -> Vec<Output> {
        let mut out = Vec::new();
        for effect in self.client.step(event, self.now) {
            match effect {
                Effect::Open { socket, .. } => self.socket = Some(socket),
                Effect::Send { text, .. } => self.sent.push(serde_json::from_str(&text).unwrap()),
                Effect::Output(output) => out.push(output),
                Effect::Close { socket } => self.closed.push(socket),
                Effect::Sign { .. } | Effect::WakeAt(_) => {}
            }
        }
        out
    }

    fn open(&mut self) {
        self.step(Event::Start);
        let socket = self.socket.unwrap();
        self.step(Event::Socket(SocketEvent::Opened(socket)));
    }

    fn frame(&mut self, frame: Value) -> Vec<Output> {
        let socket = self.socket.unwrap();
        self.step(Event::Socket(SocketEvent::Text(socket, frame.to_string())))
    }

    fn request(&self, kind: &str) -> Value {
        self.sent
            .iter()
            .rev()
            .find(|request| request["type"] == kind)
            .cloned()
            .unwrap_or_else(|| panic!("no {kind} request"))
    }

    fn requests(&self, kind: &str) -> Vec<Value> {
        self.sent
            .iter()
            .filter(|request| request["type"] == kind)
            .cloned()
            .collect()
    }

    fn reply(&mut self, kind: &str, payload: Value) -> Vec<Output> {
        let id = self.request(kind)["id"].clone();
        self.frame(json!({"id":id,"ok":true,"payload":payload}))
    }

    fn refuse(&mut self, kind: &str, code: &str) -> Vec<Output> {
        let id = self.request(kind)["id"].clone();
        self.frame(json!({"id":id,"ok":false,"err":{"code":code,"message":code}}))
    }

    fn close(&mut self) -> Vec<Output> {
        let socket = self.socket.unwrap();
        self.step(Event::Socket(SocketEvent::Closed { socket, code: Some(1006) }))
    }
}

fn paired_host() -> Host {
    let store = Arc::new(MemoryDeviceStore::new());
    let auth = DeviceAuth::new(store.clone());
    let config = Config {
        base_url: "http://host.test:8080".into(),
        token: Some("shared-token".into()),
        device_id: "install-device".into(),
        client_instance_id: "tab".into(),
        seed: 7,
        expected_host_id: None,
        host_local: None,
        device: Some(auth),
    };
    Host {
        client: WsClient::new(config),
        store,
        now: 0.0,
        socket: None,
        sent: Vec::new(),
        closed: Vec::new(),
    }
}

fn signed_connect(host: &mut Host, batched: bool) {
    host.open();
    assert!(host.sent.is_empty(), "no material leaves before the pinned challenge");
    if batched {
        host.frame(json!({"type":"events","events":[auth_required(),challenge()]}));
    } else {
        host.frame(auth_required());
        assert!(host.sent.is_empty(), "auth_required alone is not a trigger");
        host.frame(challenge());
    }
    assert_eq!(host.requests("authenticate").len(), 1);
}

#[test]
fn waits_two_seconds_then_falls_back_to_a_legacy_payload_without_version() {
    let mut host = Host::new();
    host.open();
    host.frame(auth_required());
    assert!(host.sent.is_empty());
    host.now = 1.999;
    host.step(Event::Tick);
    assert!(host.sent.is_empty());
    host.now = 2.0;
    host.step(Event::Tick);
    let payload = &host.request("authenticate")["payload"];
    assert_eq!(payload["token"], json!("shared-token"));
    assert_eq!(payload["deviceId"], json!("install-device"));
    assert_eq!(payload["clientInstanceId"], json!("tab"));
    assert!(payload.get("version").is_none());
}

#[test]
fn a_challenge_after_legacy_fallback_does_not_send_a_second_authenticate() {
    let mut host = Host::new();
    host.open();
    host.frame(auth_required());
    host.now = 2.0;
    host.step(Event::Tick);
    assert_eq!(host.requests("authenticate").len(), 1);
    assert_eq!(host.request("authenticate")["payload"]["token"], json!("shared-token"));
    host.frame(challenge());
    assert_eq!(host.requests("authenticate").len(), 1, "the fallback decision is final");
}

#[test]
fn a_challenge_that_cannot_be_signed_never_falls_back_to_legacy() {
    let store = Arc::new(MemoryDeviceStore::new());
    let auth = DeviceAuth::new(store.clone());
    let config = Config {
        base_url: "http://host.test:8080".into(),
        token: None,
        device_id: "install-device".into(),
        client_instance_id: "tab".into(),
        seed: 7,
        expected_host_id: None,
        host_local: None,
        device: Some(auth),
    };
    let mut host = Host { client: WsClient::new(config), store, now: 0.0, socket: None, sent: vec![], closed: vec![] };
    host.open();
    host.frame(auth_required());
    let out = host.frame(challenge());
    assert!(host.requests("authenticate").is_empty(), "fallback only exists when no challenge arrives");
    assert!(
        out.iter().any(|output| matches!(output, Output::Status(Status::Halted { code, .. }) if code == "DEVICE_AUTH_UNAVAILABLE")),
        "{out:?}"
    );
}

#[test]
fn separate_challenge_frames_authenticate_with_a_signed_v2_payload() {
    let mut host = paired_host();
    signed_connect(&mut host, false);
    let payload = &host.request("authenticate")["payload"];
    assert_eq!(payload["version"], json!(2));
    assert_eq!(payload["token"], json!("shared-token"));
    assert_eq!(payload["protocolVersion"], json!(7));
    assert_eq!(payload["clientInstanceId"], json!("tab"));
    assert!(payload["signature"].as_str().is_some_and(|s| !s.is_empty()));
    assert!(payload["publicSpki"].as_str().is_some_and(|s| !s.is_empty()));
    assert!(payload.get("hostLocalToken").is_none());
}

#[test]
fn signed_and_legacy_authenticate_both_carry_the_host_local_credential() {
    let secret = "host-local-secret";
    let mut signed = host_with_credential(|| Some(secret.to_owned()));
    signed_connect(&mut signed, false);
    let payload = &signed.request("authenticate")["payload"];
    assert_eq!(payload["version"], json!(2));
    assert_eq!(payload["token"], json!("shared-token"));
    assert_eq!(payload["hostLocalToken"], json!(secret));

    let mut legacy = host_with_credential(|| Some(secret.to_owned()));
    legacy.open();
    legacy.frame(auth_required());
    legacy.now = 2.0;
    legacy.step(Event::Tick);
    let payload = &legacy.request("authenticate")["payload"];
    assert!(payload.get("version").is_none());
    assert_eq!(payload["token"], json!("shared-token"));
    assert_eq!(payload["hostLocalToken"], json!(secret));
}

fn host_with_credential(read: impl Fn() -> Option<String> + Send + Sync + 'static) -> Host {
    let store = Arc::new(MemoryDeviceStore::new());
    let auth = DeviceAuth::new(store.clone());
    let config = Config {
        base_url: "http://127.0.0.1:8080".into(),
        token: Some("shared-token".into()),
        device_id: "install-device".into(),
        client_instance_id: "tab".into(),
        seed: 7,
        expected_host_id: None,
        host_local: Some(HostLocalCredential::new(read)),
        device: Some(auth),
    };
    Host {
        client: WsClient::new(config),
        store,
        now: 0.0,
        socket: None,
        sent: Vec::new(),
        closed: Vec::new(),
    }
}

#[test]
fn batched_auth_required_and_challenge_frames_authenticate_the_same_way() {
    let mut host = paired_host();
    signed_connect(&mut host, true);
    assert_eq!(host.request("authenticate")["payload"]["version"], json!(2));
}

#[test]
fn legacy_token_enrolls_once_then_the_exact_next_frame_uses_the_credential() {
    let mut host = paired_host();
    signed_connect(&mut host, false);
    assert_eq!(host.request("authenticate")["payload"]["token"], json!("shared-token"));
    let out = host.reply("authenticate", success("approved"));
    assert!(out.contains(&Output::Status(Status::Live)));
    assert_eq!(host.store.load("host").unwrap().credential.as_deref(), Some("device-credential"));
    assert_eq!(host.store.load("host").unwrap().device_id.as_deref(), Some("registry-device"));

    host.close();
    host.now += 10.0;
    host.step(Event::Tick);
    let socket = host.socket.unwrap();
    host.step(Event::Socket(SocketEvent::Opened(socket)));
    host.frame(challenge());
    let payload = &host.request("authenticate")["payload"];
    assert_eq!(payload["credential"], json!("device-credential"));
    assert_eq!(payload["deviceId"], json!("registry-device"));
    assert!(payload.get("token").is_none());
    assert!(payload.get("pairingCode").is_none());
}

#[test]
fn pairing_enrollment_sends_the_pairing_code_and_stores_the_reply() {
    let store = Arc::new(MemoryDeviceStore::new());
    let pairing = Pairing {
        code: "pair-secret".into(),
        host_id: "host".into(),
        fingerprint: host_fingerprint(HOST_KEY).unwrap(),
    };
    let auth = DeviceAuth::with_pairing(store.clone(), pairing);
    let config = Config {
        base_url: "http://host.test:8080".into(),
        token: Some("shared-token".into()),
        device_id: "install-device".into(),
        client_instance_id: "tab".into(),
        seed: 7,
        expected_host_id: None,
        host_local: None,
        device: Some(auth),
    };
    let mut host = Host { client: WsClient::new(config), store, now: 0.0, socket: None, sent: vec![], closed: vec![] };
    signed_connect(&mut host, false);
    let payload = &host.request("authenticate")["payload"];
    assert_eq!(payload["pairingCode"], json!("pair-secret"));
    assert!(payload.get("token").is_none());
    host.reply("authenticate", success("approved"));
    assert_eq!(host.store.load("host").unwrap().credential.as_deref(), Some("device-credential"));
}

#[test]
fn pending_enrollment_polls_status_then_closes_for_a_fresh_credential_auth() {
    let mut host = paired_host();
    signed_connect(&mut host, false);
    let mut pending = success("pending");
    pending["approvalCode"] = json!("482913");
    let out = host.reply("authenticate", pending);
    assert!(out.contains(&Output::DeviceWaiting {
        approval_code: Some("482913".into()),
    }));
    assert!(!out.contains(&Output::Status(Status::Live)));

    host.now = 1.0;
    host.step(Event::Tick);
    assert_eq!(host.request("get_auth_status")["payload"], json!({}));
    host.reply("get_auth_status", json!({"deviceId":"registry-device","approval":"pending","access":"full-control"}));
    host.now = 2.0;
    host.step(Event::Tick);
    host.reply("get_auth_status", json!({"deviceId":"registry-device","approval":"approved","access":"full-control"}));
    assert_eq!(host.closed, vec![host.socket.unwrap()]);
    host.close();
    host.now += 10.0;
    host.step(Event::Tick);
    let socket = host.socket.unwrap();
    let out = host.step(Event::Socket(SocketEvent::Opened(socket)));
    assert!(!out.contains(&Output::Status(Status::Live)));
    let out = host.frame(challenge());
    assert!(!out.contains(&Output::Status(Status::Live)));
    let payload = &host.request("authenticate")["payload"];
    assert_eq!(payload["deviceId"], json!("registry-device"));
    assert_eq!(payload["credential"], json!("device-credential"));
    assert!(payload.get("token").is_none());
    assert!(!host.sent.iter().any(|request| request["type"] == "subscribe"));
    let out = host.reply("authenticate", success("approved"));
    assert!(out.contains(&Output::Status(Status::Live)));

    assert!(host.store.load("host").is_some());
}

#[test]
fn a_socket_drop_while_waiting_keeps_the_credential() {
    let mut host = paired_host();
    signed_connect(&mut host, false);
    host.reply("authenticate", success("pending"));
    assert!(host.store.load("host").is_some());
    host.close();
    assert!(host.store.load("host").is_some());
    assert_eq!(host.store.load("host").unwrap().credential.as_deref(), Some("device-credential"));
}

#[test]
fn every_terminal_refusal_code_clears_the_credential_and_halts() {
    for code in [
        "AUTH_REVOKED",
        "AUTH_NOT_APPROVED",
        "AUTH_WRONG_KEY",
        "AUTH_UNKNOWN_CREDENTIAL",
        "DEVICE_REVOKED",
        "DEVICE_REJECTED",
    ] {
        let mut host = paired_host();
        signed_connect(&mut host, false);
        host.reply("authenticate", success("approved"));
        assert!(host.store.load("host").is_some());
        host.close();
        host.now += 10.0;
        host.step(Event::Tick);
        let socket = host.socket.unwrap();
        host.step(Event::Socket(SocketEvent::Opened(socket)));
        host.frame(challenge());
        let out = host.refuse("authenticate", code);
        assert!(host.store.load("host").is_none(), "{code} clears trust");
        assert!(
            out.iter().any(|output| matches!(output, Output::Status(Status::Halted { code: c, .. }) if c == code)),
            "{code} halts"
        );
    }
}

#[test]
fn a_host_key_change_halts_before_any_signed_frame_is_sent() {
    let mut host = paired_host();
    signed_connect(&mut host, false);
    host.reply("authenticate", success("approved"));
    host.close();
    host.now += 10.0;
    host.step(Event::Tick);
    let socket = host.socket.unwrap();
    host.step(Event::Socket(SocketEvent::Opened(socket)));
    let mut changed = challenge();
    changed["payload"]["publicSpki"] = json!("different-key");
    let before = host.sent.len();
    let out = host.frame(changed);
    assert_eq!(host.sent.len(), before, "no authentication material leaves");
    assert!(
        out.iter().any(|output| matches!(output, Output::Status(Status::Halted { code, .. }) if code == "HOST_KEY_CHANGED"))
    );
}

#[test]
fn device_pending_refusal_keeps_the_credential_shows_waiting_and_reconnects() {
    let mut host = paired_host();
    signed_connect(&mut host, false);
    host.reply("authenticate", success("approved"));
    host.close();
    host.now += 10.0;
    host.step(Event::Tick);
    let socket = host.socket.unwrap();
    host.step(Event::Socket(SocketEvent::Opened(socket)));
    host.frame(challenge());
    let out = host.refuse("authenticate", "DEVICE_PENDING");
    assert!(out.contains(&Output::DeviceWaiting { approval_code: None }));
    assert!(host.store.load("host").is_some());
    assert!(
        !out.iter().any(|output| matches!(output, Output::Status(Status::Halted { .. }))),
        "pending is not a terminal trust refusal"
    );
}

fn other_host_record() -> DeviceKeyRecord {
    DeviceKeyRecord {
        private_pkcs8: "other-private-key".into(),
        public_spki: "other-public-spki".into(),
        host_public_spki: Some(HOST_KEY.into()),
        credential: Some("other-host-credential".into()),
        device_id: Some("other-device-id".into()),
    }
}

#[test]
fn cancel_pending_after_rejection_close_preserves_other_hosts_credentials() {
    let mut host = paired_host();
    host.store.save("other-host", &other_host_record());

    signed_connect(&mut host, false);
    host.reply("authenticate", success("pending"));
    assert!(host.store.load("host").is_some());
    assert!(host.store.load("other-host").is_some());

    // Host rejects the pending device on status poll -> fatal halt closes the socket and resets auth to Idle.
    host.now = 1.0;
    host.step(Event::Tick);
    let out = host.reply(
        "get_auth_status",
        json!({"deviceId":"registry-device","approval":"rejected","access":"full-control"}),
    );
    assert!(
        out.iter().any(|o| matches!(o, Output::Status(Status::Halted { code, .. }) if code == "DEVICE_REJECTED"))
    );
    host.close();

    // User clicks "Pair again" while auth is Idle -> must never wipe other hosts.
    host.step(Event::Command(Command::CancelPendingDevice));
    assert!(host.store.load("host").is_none(), "rejected host cleared");
    assert_eq!(
        host.store.load("other-host").and_then(|r| r.credential),
        Some("other-host-credential".into()),
        "unrelated host credentials must survive Pair again"
    );
}

#[test]
fn cancel_pending_during_disconnect_gap_clears_only_pending_host() {
    let mut host = paired_host();
    host.store.save("other-host", &other_host_record());

    signed_connect(&mut host, false);
    host.reply("authenticate", success("pending"));
    assert!(host.store.load("host").is_some());
    assert!(host.store.load("other-host").is_some());

    // Socket drops while waiting for approval -> reset_auth transitions auth to Idle.
    host.close();

    // User clicks "Cancel" during the reconnect gap -> clears only the pending host.
    host.step(Event::Command(Command::CancelPendingDevice));
    assert!(
        host.store.load("host").is_none(),
        "pending host credential cleared even after socket close"
    );
    assert_eq!(
        host.store.load("other-host").and_then(|r| r.credential),
        Some("other-host-credential".into()),
        "unrelated host credentials must survive Cancel"
    );
}

#[test]
fn pairing_expired_refusal_clears_secret_and_halts_and_stored_credential_check_works() {
    let store = Arc::new(MemoryDeviceStore::new());
    let auth = DeviceAuth::new(Arc::clone(&store) as Arc<dyn DeviceCredentialStore>);
    assert!(!auth.has_stored_credential());
    store.save("other-host", &other_host_record());
    assert!(auth.has_stored_credential());

    let pairing_store = Arc::new(MemoryDeviceStore::new());
    let pairing_auth = DeviceAuth::with_pairing(
        pairing_store.clone(),
        Pairing {
            code: "expired-secret".into(),
            host_id: "host".into(),
            fingerprint: host_fingerprint(HOST_KEY).unwrap(),
        },
    );
    assert!(pairing_auth.has_pairing());
    let mut host = Host {
        client: WsClient::new(Config {
            base_url: "http://host.test:8080".into(),
            token: None,
            device_id: "install-device".into(),
            client_instance_id: "tab".into(),
            seed: 7,
            expected_host_id: None,
            host_local: None,
            device: Some(pairing_auth.clone()),
        }),
        store: pairing_store,
        now: 0.0,
        socket: None,
        sent: Vec::new(),
        closed: Vec::new(),
    };
    signed_connect(&mut host, false);
    let out = host.refuse("authenticate", "PAIRING_EXPIRED");
    assert!(
        out.iter().any(|o| matches!(o, Output::Status(Status::Halted { code, .. }) if code == "PAIRING_EXPIRED")),
        "expired pairing code must halt instead of looping forever"
    );
    assert!(!pairing_auth.has_pairing(), "expired pairing secret must be cleared");
}

#[test]
fn host_key_changed_recovery_clears_only_mismatched_host_and_preserves_other_hosts() {
    let mut host = paired_host();
    host.store.save(
        "host",
        &DeviceKeyRecord {
            host_public_spki: Some("stale-host-public-spki".into()),
            credential: Some("stale-host-credential".into()),
            ..other_host_record()
        },
    );
    host.store.save("other-host", &other_host_record());

    host.open();
    let out = host.frame(json!({"type":"events","events":[auth_required(),challenge()]}));
    assert!(
        out.iter().any(|o| matches!(o, Output::Status(Status::Halted { code, .. }) if code == "HOST_KEY_CHANGED")),
        "mismatched host key must halt with HOST_KEY_CHANGED"
    );
    assert!(host.sent.is_empty(), "must not send authenticate when host key changed");

    // User clicks "Clear saved trust and enter token" -> clears ONLY the mismatched host.
    host.step(Event::Command(Command::CancelPendingDevice));
    assert!(host.store.load("host").is_none(), "mismatched host trust cleared");
    assert_eq!(
        host.store.load("other-host").and_then(|r| r.credential),
        Some("other-host-credential".into()),
        "unrelated host credentials must survive HOST_KEY_CHANGED recovery"
    );
}

#[test]
fn host_key_changed_from_a_pairing_fragment_discards_the_pairing_and_keeps_the_hosts_credential() {
    let store = Arc::new(MemoryDeviceStore::new());
    // A valid credential for the host this origin now serves.
    store.save("host", &other_host_record());
    // A pairing fragment minted by a different host.
    let auth = DeviceAuth::with_pairing(
        Arc::clone(&store) as Arc<dyn DeviceCredentialStore>,
        Pairing {
            code: "host-a-pairing-secret".into(),
            host_id: "host-a".into(),
            fingerprint: "host-a-fingerprint".into(),
        },
    );
    let mut host = Host {
        client: WsClient::new(Config {
            base_url: "http://host.test:8080".into(),
            token: None,
            device_id: "install-device".into(),
            client_instance_id: "tab".into(),
            seed: 7,
            expected_host_id: None,
            host_local: None,
            device: Some(auth.clone()),
        }),
        store,
        now: 0.0,
        socket: None,
        sent: Vec::new(),
        closed: Vec::new(),
    };

    host.open();
    let out = host.frame(json!({"type":"events","events":[auth_required(),challenge()]}));
    assert!(
        out.iter().any(|o| matches!(o, Output::Status(Status::Halted { code, .. }) if code == "HOST_KEY_CHANGED")),
        "a pairing fragment for another host halts with HOST_KEY_CHANGED"
    );
    assert!(host.sent.is_empty(), "nothing is signed for the mismatched pairing");

    // "Clear saved trust and enter token" discards the mismatched pairing, not this host's trust.
    host.step(Event::Command(Command::CancelPendingDevice));
    assert!(!auth.has_pairing(), "the other host's pairing secret is discarded");
    assert_eq!(
        host.store.load("host").and_then(|r| r.credential),
        Some("other-host-credential".into()),
        "the served host's valid credential survives the recovery"
    );
}

#[test]
fn the_authenticate_reply_says_whether_this_device_may_ask_to_make_changes() {
    let decode = |payload: Value| -> crate::ws::AuthenticatedReply {
        serde_json::from_value::<crate::ws::AuthenticatedReplyWire>(payload).unwrap().into()
    };
    let offered = decode(json!({ "canRequestChanges": true }));
    assert!(offered.can_request_changes);
    assert!(!offered.changes_requested);
    let open = decode(json!({ "changesRequested": true, "approvalCode": "482913" }));
    assert!(!open.can_request_changes);
    assert_eq!(open.changes_code.as_deref(), Some("482913"));
    assert!(!decode(json!({})).can_request_changes);
}

/// A `/ws` config built for one host never signs a challenge that names another: a server
/// relaying that host's challenge gets no signed authenticate to replay.
#[test]
fn a_config_for_another_host_halts_before_signing() {
    let mut host = paired_host();
    // An enrolled credential for "host" that a relayed challenge could otherwise get signed.
    let mut record = crate::device::generate_device_key().unwrap();
    record.host_public_spki = Some(HOST_KEY.into());
    record.credential = Some("host-credential".into());
    record.device_id = Some("registry-device".into());
    host.store.install("host", record);
    host.client = WsClient::new(Config { expected_host_id: Some("host-x".into()), ..host.client.config().clone() });
    host.open();
    let out = host.frame(challenge());
    assert!(host.requests("authenticate").is_empty(), "no authentication material leaves");
    assert!(
        out.iter().any(|output| matches!(
            output,
            Output::Status(Status::Halted { code, message })
                if code == "HOST_ID_MISMATCH" && message.contains("pair it again or forget it")
        )),
        "{out:?}"
    );
    assert!(host.store.load("host").is_some(), "the other host's credential is kept");
}

/// Signing in on a URL pins nothing beyond that config: a host that later answers there with
/// a new identity (reinstalled, tunnel repointed) is not halted for a config with no expected
/// host.
#[test]
fn a_signed_in_url_does_not_lock_out_a_new_identity_there() {
    let mut host = paired_host();
    signed_connect(&mut host, false);
    host.reply("authenticate", success("approved"));
    let mut fresh = paired_host();
    fresh.client = WsClient::new(host.client.config().clone());
    fresh.open();
    let mut reinstalled = challenge();
    reinstalled["payload"]["hostId"] = json!("host-reinstalled");
    let out = fresh.frame(reinstalled);
    assert!(
        !out.iter().any(|output| matches!(output, Output::Status(Status::Halted { code, .. }) if code == "HOST_ID_MISMATCH")),
        "{out:?}"
    );
}

/// `host_pin_props_tests.rs`: every address, expected host and challenge.
#[test]
fn a_signature_leaves_on_ws_only_for_the_host_the_config_is_for() {
    use crate::host_pin_props_tests::{A, B, cases};
    for case in cases() {
        let mut host = paired_host();
        for id in [A, B] {
            let mut record = crate::device::generate_device_key().unwrap();
            record.host_public_spki = Some(HOST_KEY.into());
            record.credential = Some(format!("credential-{id}"));
            record.device_id = Some("registry-device".into());
            host.store.install(id, record);
        }
        let config = Config { base_url: case.base_url(), expected_host_id: case.expected.map(str::to_owned), ..host.client.config().clone() };
        host.client = WsClient::new(config);
        host.open();
        let mut named = challenge();
        named["payload"]["hostId"] = json!(case.challenge);
        host.frame(named);
        let sent: Vec<Value> = host.sent.iter().map(|frame| frame["payload"].clone()).collect();
        if case.allowed() {
            assert_eq!(sent.len(), 1, "{case:?}");
            assert_eq!(sent[0]["credential"], format!("credential-{}", case.challenge), "{case:?}");
            assert!(sent[0]["signature"].is_string(), "{case:?}");
        } else {
            assert!(sent.is_empty(), "{case:?}: {sent:?}");
        }
        assert!([A, B].iter().all(|id| host.store.load(id).is_some()), "{case:?}: a credential is gone");
    }
}
