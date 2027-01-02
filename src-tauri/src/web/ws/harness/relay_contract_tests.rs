//! AD-16 cross-carrier contract: every body here is written once, generic over
//! [`Wire`], and runs through BOTH the `FaultCarrier` peer (`/ws`) and the
//! desktop Channel peer, so the two carriers cannot drift apart: handshake,
//! reply-vs-echo order, request order, lost-reply recovery, host stop, hang-up
//! cleanup and unknown frames. Fault knobs (stall / drop / delay) stay
//! `FaultCarrier`-only (see `relay_fault_tests`).

use agent_client_protocol::v1::schema::StopReason;

use super::carrier::Peer;
use super::wire::{authenticate, command_request, request, send_request, ChannelPeer, Wire};
use super::*;
use crate::acp::manager::FakeTurn;
use crate::web::connection_runtime::{CLOSE_GOING_AWAY, CLOSE_REASON_HOST_STOPPING};
use crate::web::store::{StorePolicy, WebStore};

/// A host whose agent finishes every prompt turn immediately.
fn completing_host() -> Host {
    Host::new(|acp, sessions| {
        acp.install_test_agent_with_turns(
            AgentId(AGENT.to_string()),
            sessions,
            (0..4).map(|_| FakeTurn::Stop(StopReason::EndTurn)).collect(),
            false,
        );
    })
}

fn prompt_payload(turn_id: &str) -> Value {
    json!({"agentId": AGENT, "sessionId": SESSION, "text": "hello", "turnId": turn_id})
}

async fn subscribe<W: Wire>(wire: &mut W, id: &str) {
    let reply = request(wire, id, "subscribe", json!({"sessionId": SESSION})).await;
    assert_eq!(reply["ok"], true, "subscribe refused: {reply}");
}

/// The arrival log without the host's periodic liveness frames.
fn arrivals<W: Wire>(wire: &W) -> Vec<String> {
    wire.arrivals()
        .into_iter()
        .filter(|label| label != "event:heartbeat")
        .collect()
}

// ---- handshake -------------------------------------------------------------

/// `auth_required` is the first frame; without a token the versioned
/// handshake still succeeds and the connection may write; a stale protocol
/// version is refused with the stable code and stays pre-auth.
async fn handshake_without_a_token_grants_write<W: Wire>() {
    let host = completing_host();
    let mut wire = W::open(&host);
    wire.wait_event("auth_required").await;
    assert_eq!(wire.arrivals()[0], "event:auth_required");

    let early = command_request(&mut wire, "early", "promote_session", json!({"agentId": AGENT, "sessionId": SESSION}), "cmd-early").await;
    assert_eq!(early["ok"], false, "pre-auth request must be refused: {early}");

    let mut stale = super::wire::authenticate_payload();
    stale["protocolVersion"] = json!(0);
    let refused = request(&mut wire, "stale", "authenticate", stale).await;
    assert_eq!(refused["err"]["code"], "protocol_version_mismatch", "{refused}");
    let still_pre_auth =
        command_request(&mut wire, "still", "promote_session", json!({"agentId": AGENT, "sessionId": SESSION}), "cmd-still").await;
    assert_eq!(still_pre_auth["ok"], false, "{still_pre_auth}");

    let reply = request(&mut wire, "auth", "authenticate", super::wire::authenticate_payload()).await;
    assert_eq!(reply["ok"], true, "{reply}");
    assert_eq!(reply["payload"]["historyMode"], "live_only", "{reply}");

    let write = command_request(&mut wire, "w", "promote_session", json!({"agentId": AGENT, "sessionId": SESSION}), "cmd-write").await;
    assert_eq!(write["ok"], true, "no token, loopback peer: write capability: {write}");
    let presence = host.relay.presence().device("device-harness").expect("registered");
    assert_eq!(presence.carriers, std::collections::BTreeSet::from([W::CARRIER_LABEL]));
}
on_both_carriers!(handshake_without_a_token_grants_write);

// ---- ordering --------------------------------------------------------------

/// The `user_prompt` echo, the turn's terminator and the ok reply reach the
/// wire in one order, the same on both carriers.
async fn prompt_echo_and_reply_arrive_in_the_same_order<W: Wire>() {
    let host = completing_host();
    let mut wire = W::open(&host);
    authenticate(&mut wire).await;
    subscribe(&mut wire, "sub").await;

    let reply = request(&mut wire, "p1", "send_prompt", prompt_payload("turn-1")).await;
    assert_eq!(reply["ok"], true, "{reply}");
    wire.read_for(Duration::from_secs(1)).await;

    assert_eq!(
        arrivals(&wire),
        [
            "event:auth_required",
            "reply:auth",
            "reply:sub",
            "event:user_prompt",
            "event:prompt_complete",
            "reply:p1",
        ],
    );
}
on_both_carriers!(prompt_echo_and_reply_arrive_in_the_same_order);

/// `send_prompt` then `cancel_prompt` sent back to back on one session stay in
/// order: the cancel lands on the turn the prompt started and the held turn
/// ends `cancelled`.
async fn send_prompt_then_cancel_prompt_stay_ordered<W: Wire>() {
    let (release_tx, release_rx) = tokio::sync::oneshot::channel();
    let (entered_tx, _entered_rx) = tokio::sync::oneshot::channel();
    let host = Host::new(|acp, sessions| {
        acp.install_test_agent_with_turns(
            AgentId(AGENT.to_string()),
            sessions,
            vec![FakeTurn::Hold {
                release: release_rx,
                entered: entered_tx,
            }],
            false,
        );
    });
    let mut wire = W::open(&host);
    authenticate(&mut wire).await;
    subscribe(&mut wire, "sub").await;

    send_request(&wire, "p1", "send_prompt", prompt_payload("turn-1"));
    send_request(&wire, "c1", "cancel_prompt", json!({"agentId": AGENT, "sessionId": SESSION}));

    let cancel = tokio::time::timeout(Duration::from_secs(60), wire.wait_reply("c1"))
        .await
        .expect("cancel_prompt was never answered");
    assert_eq!(cancel["ok"], true, "{cancel}");
    let complete = tokio::time::timeout(Duration::from_secs(60), wire.wait_event("prompt_complete"))
        .await
        .expect("the cancel never reached the running turn: it overtook send_prompt");
    assert_eq!(complete["payload"]["stopReason"], "cancelled", "{complete}");
    drop(release_tx);
}
on_both_carriers!(send_prompt_then_cancel_prompt_stay_ordered);

// ---- a late Stop -----------------------------------------------------------

/// `turn-1` is over and `turn-2` runs until it is stopped or the sender fires.
async fn after_the_first_turn<W: Wire>() -> (Host, W, tokio::sync::oneshot::Sender<()>) {
    let (release_tx, release_rx) = tokio::sync::oneshot::channel();
    let (entered_tx, entered_rx) = tokio::sync::oneshot::channel();
    let host = Host::new(|acp, sessions| {
        acp.install_test_agent_with_turns(
            AgentId(AGENT.to_string()),
            sessions,
            vec![
                FakeTurn::Stop(StopReason::EndTurn),
                FakeTurn::Hold {
                    release: release_rx,
                    entered: entered_tx,
                },
            ],
            false,
        );
    });
    let mut wire = W::open(&host);
    authenticate(&mut wire).await;
    subscribe(&mut wire, "sub").await;
    let first = request(&mut wire, "p1", "send_prompt", prompt_payload("turn-1")).await;
    assert_eq!(first["ok"], true, "{first}");
    send_request(&wire, "p2", "send_prompt", prompt_payload("turn-2"));
    entered_rx.await.expect("the second turn runs");
    (host, wire, release_tx)
}

/// The turns that ended, with their stop reasons.
fn ended<W: Wire>(wire: &W) -> Vec<(String, String)> {
    let text = |value: &Value| value.as_str().unwrap_or_default().to_string();
    let end = |event: Value| {
        let payload = &event["payload"];
        (text(&payload["turnId"]), text(&payload["stopReason"]))
    };
    wire.events_of("prompt_complete")
        .into_iter()
        .map(end)
        .collect()
}

fn stop_payload(turn_id: &str) -> Value {
    json!({"agentId": AGENT, "sessionId": SESSION, "turnId": turn_id})
}

/// A Stop that comes after its turn is over is answered, and the turn that
/// runs by then goes on. One that names the running turn ends it.
async fn a_stop_ends_only_the_turn_it_names<W: Wire>() {
    let (_host, mut wire, _release) = after_the_first_turn::<W>().await;
    let first = ("turn-1".to_string(), "end_turn".to_string());

    let late = request(&mut wire, "late", "cancel_prompt", stop_payload("turn-1")).await;
    assert_eq!(late["ok"], true, "{late}");
    wire.read_for(Duration::from_secs(1)).await;
    assert_eq!(ended(&wire), std::slice::from_ref(&first), "the second turn goes on");

    let stop = request(&mut wire, "stop", "cancel_prompt", stop_payload("turn-2")).await;
    assert_eq!(stop["ok"], true, "{stop}");
    wire.read_for(Duration::from_secs(1)).await;
    let second = ("turn-2".to_string(), "cancelled".to_string());
    assert_eq!(ended(&wire), [first, second]);
}
on_both_carriers!(a_stop_ends_only_the_turn_it_names);

/// A client that names no turn stops what runs, as before. An empty name is none.
async fn a_stop_without_a_turn_ends_what_runs<W: Wire>() {
    for payload in [
        json!({"agentId": AGENT, "sessionId": SESSION}),
        stop_payload(""),
    ] {
        let (_host, mut wire, _release) = after_the_first_turn::<W>().await;
        let stop = request(&mut wire, "stop", "cancel_prompt", payload).await;
        assert_eq!(stop["ok"], true, "{stop}");
        wire.read_for(Duration::from_secs(1)).await;
        let second = ("turn-2".to_string(), "cancelled".to_string());
        assert_eq!(ended(&wire).last(), Some(&second));
    }
}
on_both_carriers!(a_stop_without_a_turn_ends_what_runs);

// ---- lost reply ------------------------------------------------------------

/// The turn's final reply is lost on delivery. The client reconnects and
/// resends with the same `turnId`: the stored outcome comes back as a
/// receipt and the prompt is never run twice.
async fn a_lost_reply_is_recovered_by_a_same_turn_id_resend<W: Wire>() {
    let host = completing_host();
    let mut first = W::open(&host);
    authenticate(&mut first).await;
    subscribe(&mut first, "sub").await;

    first.lose_frames_containing("\"id\":\"p1\"");
    first.send_json(&json!({"id": "p1", "type": "send_prompt", "payload": prompt_payload("turn-1")}));
    first.wait_event("prompt_complete").await;
    first.read_for(Duration::from_secs(1)).await;
    assert!(
        !arrivals(&first).contains(&"reply:p1".to_owned()),
        "the reply was lost: {:?}",
        arrivals(&first)
    );
    first.kill();

    let mut second = W::open(&host);
    authenticate(&mut second).await;
    let sub = request(&mut second, "sub2", "subscribe", json!({"sessionId": SESSION, "lastSeq": 0})).await;
    assert_eq!(sub["ok"], true, "{sub}");
    let resend = request(&mut second, "p1-resend", "send_prompt", prompt_payload("turn-1")).await;
    assert_eq!(resend["ok"], true, "{resend}");
    assert_eq!(resend["payload"]["receipt"], "accepted", "{resend}");

    second.read_for(Duration::from_secs(1)).await;
    assert_eq!(second.events_of("user_prompt").len(), 1, "replayed once, never re-run");
    assert_eq!(second.events_of("prompt_complete").len(), 1);
}
on_both_carriers!(a_lost_reply_is_recovered_by_a_same_turn_id_resend);

// ---- close handling --------------------------------------------------------

/// A stopping host closes with `1001 host stopping` and then the wire ends.
async fn host_stop_closes_with_going_away_then_ends<W: Wire>() {
    let host = completing_host();
    let mut wire = W::open(&host);
    authenticate(&mut wire).await;

    W::stop_host(&host).await;
    assert_eq!(
        wire.wait_close().await,
        Some((CLOSE_GOING_AWAY, CLOSE_REASON_HOST_STOPPING.to_owned()))
    );
    wire.wait_end().await;
}
on_both_carriers!(host_stop_closes_with_going_away_then_ends);

/// Hanging up releases the connection's subscriptions and presence exactly
/// once: a second hang-up is harmless and a sibling connection of the same
/// device keeps its own.
async fn hanging_up_releases_subscriptions_and_presence_once<W: Wire>() {
    let host = completing_host();
    let mut leaving = W::open(&host);
    authenticate(&mut leaving).await;
    subscribe(&mut leaving, "sub").await;
    let mut staying = W::open(&host);
    authenticate(&mut staying).await;
    subscribe(&mut staying, "sub").await;
    assert_eq!(host.relay.session_subscriber_count(SESSION), 2);
    assert_eq!(host.relay.presence().device("device-harness").expect("present").connections, 2);

    leaving.hang_up();
    leaving.hang_up();
    leaving.wait_end().await;
    Conn::settle().await;

    assert_eq!(host.relay.session_subscriber_count(SESSION), 1, "released once");
    assert_eq!(host.relay.presence().device("device-harness").expect("present").connections, 1);
    let ping = request(&mut staying, "ping", "ping", json!({})).await;
    assert_eq!(ping["ok"], true, "the sibling is unaffected: {ping}");

    staying.hang_up();
    staying.wait_end().await;
    Conn::settle().await;
    assert_eq!(host.relay.session_subscriber_count(SESSION), 0);
    assert!(host.relay.presence().device("device-harness").is_none());
}
on_both_carriers!(hanging_up_releases_subscriptions_and_presence_once);

// ---- unknown frames --------------------------------------------------------

/// An unknown request type, a malformed frame and id-less lifecycle frames
/// behave as they do on `/ws`.
async fn unknown_frames_behave_as_on_ws<W: Wire>() {
    let host = completing_host();
    let mut wire = W::open(&host);
    authenticate(&mut wire).await;

    let unknown = request(&mut wire, "u1", "no_such_request", json!({})).await;
    assert_eq!(unknown["err"]["code"], "not_implemented", "{unknown}");

    wire.send_text("this is not json");
    let malformed = wire.wait_reply("malformed").await;
    assert_eq!(malformed["err"]["code"], "unsupported", "{malformed}");

    wire.send_json(&json!({"type": "background"}));
    wire.send_json(&json!({"type": "foreground"}));
    let ping = request(&mut wire, "ping", "ping", json!({})).await;
    assert_eq!(ping["ok"], true, "{ping}");
    assert_eq!(
        arrivals(&wire),
        [
            "event:auth_required",
            "reply:auth",
            "reply:u1",
            "reply:malformed",
            "reply:ping",
        ],
        "lifecycle frames are consumed without a reply"
    );
}
on_both_carriers!(unknown_frames_behave_as_on_ws);

#[tokio::test(start_paused = true)]
async fn signed_challenge_has_no_pre_auth_data_and_legacy_token_still_works() {
    let mut host = completing_host();
    let dir = tempfile::tempdir().unwrap();
    let gate = crate::web::auth::WebAuth::new(crate::web::auth::WebAuthToken::new("legacy-token").unwrap());
    gate.challenge_dir.set(dir.path().to_path_buf()).unwrap();
    host.state.web_auth = Some(Arc::new(gate));
    let mut wire = Peer::open(&host);
    wire.wait_event("authChallenge").await;
    wire.read_for(Duration::from_millis(100)).await;
    assert_eq!(arrivals(&wire), ["event:auth_required", "event:authChallenge"]);
    assert!(host.relay.presence().device("device-harness").is_none());
    let denied = request(&mut wire, "sub", "subscribe", json!({"sessionId":SESSION})).await;
    assert_eq!(denied["ok"], false);
    wire.read_for(Duration::from_millis(100)).await;
    assert_eq!(arrivals(&wire), ["event:auth_required", "event:authChallenge", "reply:sub"]);
    let mut payload = super::wire::authenticate_payload();
    payload["token"] = json!("legacy-token");
    let reply = request(&mut wire, "auth", "authenticate", payload).await;
    assert_eq!(reply["id"], "auth");
    assert_eq!(reply["ok"], true, "{reply}");
    assert_eq!(reply["payload"]["historyMode"], "live_only");
    assert_eq!(reply["payload"]["protocolVersion"], 7);
    assert_eq!(reply["payload"]["runtimePolicy"], serde_json::to_value(crate::web::ws::resolved_runtime_policy()).unwrap());
    let credential = reply["payload"]["credential"].as_str().expect("compat enrollment credential");
    assert_eq!(credential.len(), 43);
    assert_eq!(reply["payload"].as_object().unwrap().len(), 4, "v1 reply changed beyond the additive credential: {reply}");

    let registry = crate::web::auth::registry::DeviceRegistry::load(dir.path()).unwrap();
    let compat = registry.devices.iter().find(|device| device.id == "device-harness").expect("compat device");
    assert_eq!(compat.origin, crate::web::auth::registry::DeviceOrigin::Compat);
    assert_eq!(compat.approval, crate::web::auth::registry::Approval::Approved);
    assert_eq!(compat.access, crate::web::auth::registry::Access::FullControl);
    assert!(compat.public_spki.is_empty());
    let public = serde_json::to_value(&registry.list_public()[0]).unwrap();
    assert_eq!(public["origin"], "compat");
    assert_eq!(public["compat"], true);
    assert_eq!(public["requiresTokenRotation"], true);
}

#[tokio::test(start_paused = true)]
async fn registry_signed_authentication_succeeds() {
    let mut host = completing_host();
    let dir = tempfile::tempdir().unwrap();
    let gate = crate::web::auth::WebAuth::new(crate::web::auth::WebAuthToken::new("legacy-token").unwrap());
    gate.challenge_dir.set(dir.path().to_path_buf()).unwrap();
    host.state.web_auth = Some(Arc::new(gate));
    let mut wire = Peer::open(&host);
    let challenge = wire.wait_event("authChallenge").await;
    let (payload, mut expected) = crate::web::auth::challenge::signed_test_payload(dir.path(), &challenge["payload"]);
    let mut stale = payload.clone();
    stale["protocolVersion"] = json!(0);
    assert_eq!(request(&mut wire, "stale", "authenticate", stale).await["err"]["code"], "protocol_version_mismatch");
    expected["capabilities"] = json!({"write":true,"hostLocal":false});
    expected["historyMode"] = json!("live_only");
    expected["runtimePolicy"] = serde_json::to_value(crate::web::ws::resolved_runtime_policy()).unwrap();
    expected["protocolVersion"] = json!(7);
    assert_eq!(request(&mut wire, "signed", "authenticate", payload).await, json!({"id":"signed","ok":true,"payload":expected}));
}

fn sign_host(mut host: Host, dir: &std::path::Path) -> Host {
    let gate = crate::web::auth::WebAuth::new(crate::web::auth::WebAuthToken::new("legacy-token").unwrap());
    gate.challenge_dir.set(dir.to_path_buf()).unwrap();
    host.state.web_auth = Some(Arc::new(gate));
    host
}

fn signed_host(dir: &std::path::Path) -> Host {
    sign_host(completing_host(), dir)
}

#[tokio::test(start_paused = true)]
async fn pending_ws_device_gets_only_receipt_and_approval_state() {
    let dir = tempfile::tempdir().unwrap();
    let host = signed_host(dir.path());
    let mut wire = Peer::open(&host);
    let challenge = wire.wait_event("authChallenge").await;
    let (payload, mut expected) = crate::web::auth::challenge::signed_test_payload_for(
        dir.path(),
        &challenge["payload"],
        "pending-device",
        "pending-credential",
        crate::web::auth::registry::Approval::Pending,
    );
    expected["capabilities"] = json!({"write":false,"hostLocal":false});
    expected["historyMode"] = json!("live_only");
    expected["runtimePolicy"] = serde_json::to_value(crate::web::ws::resolved_runtime_policy()).unwrap();
    expected["protocolVersion"] = json!(7);
    let receipt = request(&mut wire, "pending-auth", "authenticate", payload).await;
    assert_eq!(receipt, json!({"id":"pending-auth","ok":true,"payload":expected}));

    let status = request(
        &mut wire,
        "approval",
        crate::web::auth::principal::AUTH_STATUS_REQUEST,
        json!({}),
    )
    .await;
    assert_eq!(
        status,
        json!({"id":"approval","ok":true,"payload":{"deviceId":"pending-device","approval":"pending","access":"full-control"}})
    );
    let denied_snapshot = request(
        &mut wire,
        "snapshot",
        "recover_session_snapshot",
        json!({"sessionId":SESSION}),
    )
    .await;
    assert_eq!(
        denied_snapshot,
        json!({"id":"snapshot","ok":false,"err":{"code":"DEVICE_PENDING","message":"device is waiting for approval"}})
    );
    let denied_list = request(&mut wire, "list", "list_sessions", json!({})).await;
    assert_eq!(
        denied_list,
        json!({"id":"list","ok":false,"err":{"code":"DEVICE_PENDING","message":"device is waiting for approval"}})
    );
    let denied_store = request(
        &mut wire,
        "store",
        "store_write",
        json!({"key":"device/pending-device/private","value":{"secret":true}}),
    )
    .await;
    assert_eq!(
        denied_store,
        json!({"id":"store","ok":false,"err":{"code":"DEVICE_PENDING","message":"device is waiting for approval"}})
    );
    let denied = request(&mut wire, "sub", "subscribe", json!({"sessionId":SESSION})).await;
    assert_eq!(
        denied,
        json!({"id":"sub","ok":false,"err":{"code":"DEVICE_PENDING","message":"device is waiting for approval"}})
    );
    wire.read_for(Duration::from_millis(100)).await;
    assert_eq!(
        arrivals(&wire),
        [
            "event:auth_required",
            "event:authChallenge",
            "reply:pending-auth",
            "reply:approval",
            "reply:snapshot",
            "reply:list",
            "reply:store",
            "reply:sub",
        ]
    );
}

#[tokio::test(start_paused = true)]
async fn approved_ws_device_must_authenticate_again_then_receives_data() {
    let dir = tempfile::tempdir().unwrap();
    let host = signed_host(dir.path());
    let mut pending_wire = Peer::open(&host);
    let challenge = pending_wire.wait_event("authChallenge").await;
    let device = crate::web::auth::challenge::register_signed_test_device(
        dir.path(),
        "approval-device",
        "approval-credential",
        crate::web::auth::registry::Approval::Pending,
    );
    let payload = device.payload(&challenge["payload"]);
    assert_eq!(request(&mut pending_wire, "pending-auth", "authenticate", payload).await["ok"], true);

    let registry = crate::web::auth::principal::RemoteAuth::shared(dir.path().to_path_buf()).unwrap();
    registry
        .approve("approval-device", crate::web::auth::registry::Access::FullControl)
        .unwrap();
    let still_pending = request(&mut pending_wire, "sub", "subscribe", json!({"sessionId":SESSION})).await;
    assert_eq!(still_pending["err"]["code"], json!("DEVICE_PENDING"));

    let mut approved_wire = Peer::open(&host);
    let challenge = approved_wire.wait_event("authChallenge").await;
    let payload = device.payload(&challenge["payload"]);
    assert_eq!(request(&mut approved_wire, "approved-auth", "authenticate", payload).await["ok"], true);
    let subscribed = request(&mut approved_wire, "sub", "subscribe", json!({"sessionId":SESSION})).await;
    assert_eq!(subscribed["ok"], true, "{subscribed}");
}

#[tokio::test(start_paused = true)]
async fn revoked_ws_device_fails_next_request_while_second_device_continues() {
    let dir = tempfile::tempdir().unwrap();
    let host = signed_host(dir.path());
    let mut first = Peer::open(&host);
    let challenge = first.wait_event("authChallenge").await;
    let (payload, _) = crate::web::auth::challenge::signed_test_payload_for(
        dir.path(),
        &challenge["payload"],
        "revoked-device",
        "first-credential",
        crate::web::auth::registry::Approval::Approved,
    );
    assert_eq!(request(&mut first, "auth-one", "authenticate", payload).await["ok"], true);

    let mut second = Peer::open(&host);
    let challenge = second.wait_event("authChallenge").await;
    let (payload, _) = crate::web::auth::challenge::signed_test_payload_for(
        dir.path(),
        &challenge["payload"],
        "surviving-device",
        "second-credential",
        crate::web::auth::registry::Approval::Approved,
    );
    assert_eq!(request(&mut second, "auth-two", "authenticate", payload).await["ok"], true);

    let registry = crate::web::auth::principal::RemoteAuth::shared(dir.path().to_path_buf()).unwrap();
    registry.revoke("revoked-device").unwrap();
    let denied = request(
        &mut first,
        "sub-one",
        "subscribe",
        json!({"sessionId":SESSION}),
    )
    .await;
    assert_eq!(
        denied,
        json!({"id":"sub-one","ok":false,"err":{"code":"DEVICE_REVOKED","message":"device authorization was revoked"}})
    );
    let surviving = request(
        &mut second,
        "sub-two",
        "subscribe",
        json!({"sessionId":SESSION}),
    )
    .await;
    assert_eq!(surviving["ok"], true, "{surviving}");
}

#[tokio::test(start_paused = true)]
async fn pending_ws_device_receives_no_fanout_frames() {
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(
        WebStore::open(dir.path().join("store.json"), StorePolicy::default()).unwrap(),
    );
    let persistence = crate::acp::session_persistence::SessionPersistence::open(
        dir.path().join("sessions"),
    )
    .await
    .unwrap();
    persistence
        .register_session(crate::acp::SessionRegistration {
            session_id: SESSION.to_string(),
            stable_agent_namespace: Some("config:claude".to_string()),
            runtime_agent_id: Some(AGENT.to_string()),
            cwd: dir.path().to_path_buf(),
            ..Default::default()
        })
        .await
        .unwrap();
    let relay = Arc::new(WsRelaySink::with_persistence(8, persistence.clone()));
    let acp = Arc::new(AcpManager::new(vec![relay.clone()]));
    let host = sign_host(Host::from_parts(relay, acp, HistoryMode::Server), dir.path())
        .with_store(store);

    let mut pending = Peer::open(&host);
    let challenge = pending.wait_event("authChallenge").await;
    let (payload, _) = crate::web::auth::challenge::signed_test_payload_for(
        dir.path(),
        &challenge["payload"],
        "fanout-pending",
        "pending-credential",
        crate::web::auth::registry::Approval::Pending,
    );
    assert_eq!(
        request(&mut pending, "pending-auth", "authenticate", payload).await["ok"],
        true
    );
    let status = request(&mut pending, "pending-status", "get_auth_status", json!({})).await;
    assert_eq!(status["ok"], true, "{status}");
    let baseline = arrivals(&pending);
    assert_eq!(
        baseline,
        vec![
            "event:auth_required",
            "event:authChallenge",
            "reply:pending-auth",
            "reply:pending-status",
        ]
    );

    let mut approved = Peer::open(&host);
    let challenge = approved.wait_event("authChallenge").await;
    let (payload, _) = crate::web::auth::challenge::signed_test_payload_for(
        dir.path(),
        &challenge["payload"],
        "fanout-approved",
        "approved-credential",
        crate::web::auth::registry::Approval::Approved,
    );
    assert_eq!(
        request(&mut approved, "approved-auth", "authenticate", payload).await["ok"],
        true
    );
    let present = host.relay.presence().device_ids();
    assert!(present.contains("fanout-approved"));
    assert!(!present.contains("fanout-pending"));

    let store_key = "device/fanout-approved/shell-layout";
    assert_eq!(
        request(
            &mut approved,
            "watch-chat",
            "watch",
            json!({"watch":"chat_history"})
        )
        .await["ok"],
        true
    );
    assert_eq!(
        request(
            &mut approved,
            "watch-store",
            "watch",
            json!({"watch":"store","scope":store_key})
        )
        .await["ok"],
        true
    );

    let deleted = request(
        &mut approved,
        "delete-chat",
        "delete_session",
        json!({"sessionId":SESSION}),
    )
    .await;
    assert_eq!(deleted["ok"], true, "{deleted}");
    let written = request(
        &mut approved,
        "store-write",
        "store_write",
        json!({"key":store_key,"value":{"cols":3}}),
    )
    .await;
    assert_eq!(written["ok"], true, "{written}");

    pending.read_for(Duration::from_millis(100)).await;
    approved.read_for(Duration::from_millis(100)).await;

    let watches = approved.events_of("watch");
    assert!(
        watches.iter().any(|frame| frame["watch"] == "chat_history"
            && frame["delta"]["changed"] == json!([SESSION])),
        "the chat-history fan-out reached the approved watcher: {watches:?}"
    );
    assert!(
        watches.iter().any(|frame| frame["watch"] == "store"
            && frame["scope"] == store_key
            && frame["delta"].is_object()),
        "the store fan-out reached the approved watcher: {watches:?}"
    );
    assert_eq!(arrivals(&pending), baseline);
    persistence.shutdown().await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn ungated_loopback_ws_host_sends_auth_challenge() {
    let mut host = completing_host();
    let dir = tempfile::tempdir().unwrap();
    host.state.connections = crate::web::connection_runtime::ConnectionRuntime::default()
        .with_remote_auth_dir(dir.path().to_path_buf());
    let mut wire = Peer::open(&host);
    let challenge = wire.wait_event("authChallenge").await;
    assert_eq!(challenge["type"], json!("authChallenge"));
    assert_eq!(challenge["payload"]["carrier"], json!("ws"));
    assert_eq!(challenge["payload"]["hostId"].as_str().unwrap().len(), 36);
}

#[tokio::test(start_paused = true)]
async fn route_updates_reach_approved_signed_devices_only() {
    use crate::web::auth::{challenge::signed_test_payload_for, registry::Approval, routes};
    let dir = tempfile::tempdir().unwrap();
    let host = signed_host(dir.path());
    let mut pending = Peer::open(&host);
    let challenge = pending.wait_event("authChallenge").await;
    let (payload, _) = signed_test_payload_for(dir.path(), &challenge["payload"], "route-pending", "pending-secret", Approval::Pending);
    let receipt = request(&mut pending, "pending", "authenticate", payload).await;
    assert_eq!(receipt["ok"], true);
    assert!(receipt["payload"].get("routes").is_none());
    let baseline = arrivals(&pending);
    let listeners = crate::web::listeners_api::Listeners::with_auth_dir(crate::web::listeners_api::ListenerParts {
        acp: host.state.acp.clone(), pty: host.state.pty.clone(), relay: host.state.relay.clone(),
        registry: host.state.registry.clone(), acp_catalog: None, acp_install: None,
        store: Arc::new(WebStore::open(dir.path().join("route-store.json"), StorePolicy::default()).unwrap()),
        state_dir: dir.path().to_path_buf(), allow_remote_writes: false,
        remote_policy: crate::web::host_policy::RemotePolicy::ViewOnly,
        rune_client: crate::web::assets::rune::RuneClient::Off,
    }, dir.path().to_path_buf());
    let mut approved = Peer::open(&host);
    let challenge = approved.wait_event("authChallenge").await;
    let (payload, _) = signed_test_payload_for(dir.path(), &challenge["payload"], "route-approved", "approved-secret", Approval::Approved);
    let mut registry = crate::web::auth::registry::DeviceRegistry::load(dir.path()).unwrap();
    registry.devices.iter_mut().find(|d| d.id == "route-approved").unwrap().access = crate::web::auth::registry::Access::ViewOnly;
    registry.save(dir.path()).unwrap();
    assert_eq!(request(&mut approved, "approved", "authenticate", payload).await["ok"], true);
    let route = routes::normalized("https://troupe.example.com/path?token=secret#secret", troupe_protocol::ws::RouteKind::Tunnel).unwrap();
    routes::publish_source(dir.path(), 2382001, vec![route]);
    let frame = approved.wait_event("routes.changed").await;
    assert_eq!(frame["payload"]["routes"].as_array().unwrap().iter().find(|r| r["url"] == "https://troupe.example.com").unwrap(),
        &json!({"url":"https://troupe.example.com","kind":"tunnel","source":"advertised"}));
    listeners.start_tunnel(Some(crate::remote::TunnelMode::External { url: "https://external.example.com".into() })).await.unwrap();
    while approved.events_of("routes.changed").len() < 2 { approved.next_frame().await.unwrap(); }
    let external = approved.events_of("routes.changed").last().copied().unwrap().clone();
    assert!(external["payload"]["routes"].as_array().unwrap().contains(&json!({"url":"https://external.example.com","kind":"custom","source":"advertised"})));
    request(&mut pending, "status-route", "get_auth_status", json!({})).await;
    let mut expected = baseline;
    expected.push("reply:status-route".to_string());
    assert_eq!(arrivals(&pending), expected);
    routes::publish_source(dir.path(), 2382001, Vec::new());
}

#[tokio::test(start_paused = true)]
async fn production_listener_external_routes_stay_inside_each_socket_state_dir() {
    let first_dir = tempfile::tempdir().unwrap();
    let second_dir = tempfile::tempdir().unwrap();
    let first_host = signed_host(first_dir.path());
    let second_host = signed_host(second_dir.path());
    let parts = |host: &Host, dir: &std::path::Path, store_file: &str| {
        crate::web::listeners_api::ListenerParts {
            acp: host.state.acp.clone(),
            pty: host.state.pty.clone(),
            relay: host.state.relay.clone(),
            registry: host.state.registry.clone(),
            acp_catalog: None,
            acp_install: None,
            store: Arc::new(
                WebStore::open(dir.join(store_file), StorePolicy::default()).unwrap(),
            ),
            state_dir: dir.to_path_buf(),
            allow_remote_writes: false,
            remote_policy: crate::web::host_policy::RemotePolicy::ViewOnly,
            rune_client: crate::web::assets::rune::RuneClient::Off,
        }
    };
    let first = crate::web::listeners_api::Listeners::new(parts(
        &first_host,
        first_dir.path(),
        "first-route-store.json",
    ));
    let second = crate::web::listeners_api::Listeners::new(parts(
        &second_host,
        second_dir.path(),
        "second-route-store.json",
    ));
    first
        .start_tunnel(Some(crate::remote::TunnelMode::External {
            url: "https://first.example.com".into(),
        }))
        .await
        .unwrap();
    second
        .start_tunnel(Some(crate::remote::TunnelMode::External {
            url: "https://second.example.com".into(),
        }))
        .await
        .unwrap();

    for (host, dir, device_id, url) in [
        (&first_host, first_dir.path(), "first-device", "https://first.example.com"),
        (&second_host, second_dir.path(), "second-device", "https://second.example.com"),
    ] {
        let mut wire = Peer::open(host);
        let challenge = wire.wait_event("authChallenge").await;
        let device = crate::web::auth::challenge::register_signed_test_device(
            dir,
            device_id,
            &format!("{device_id}-credential"),
            crate::web::auth::registry::Approval::Approved,
        );
        let payload = device.payload(&challenge["payload"]);
        let reply = request(&mut wire, "authenticate-routes", "authenticate", payload).await;
        assert_eq!(reply["ok"], true, "{reply}");
        assert_eq!(
            reply["payload"]["routes"],
            json!([
                {"url":url,"kind":"custom","source":"advertised"}
            ])
        );
    }

    first.stop_all().await;
    second.stop_all().await;
}

#[tokio::test(start_paused = true)]
async fn legacy_authenticate_reply_has_no_route_fields() {
    let host = completing_host();
    let mut wire = Peer::open(&host);
    let reply = request(&mut wire, "legacy-routes", "authenticate", super::wire::authenticate_payload()).await;
    let mut reply = reply;
    assert_eq!(reply["payload"]["runtimePolicy"], serde_json::to_value(crate::web::ws::resolved_runtime_policy()).unwrap());
    reply["payload"]["runtimePolicy"] = json!({"turnTimeoutMs":0,"promptInactivityTimeoutMs":0,"pingIntervalMs":20000,"pongTimeoutMs":75000});
    assert_eq!(reply, json!({"id":"legacy-routes","ok":true,"payload":{
        "historyMode":"live_only","protocolVersion":7,
        "runtimePolicy":{"turnTimeoutMs":0,"promptInactivityTimeoutMs":0,"pingIntervalMs":20000,"pongTimeoutMs":75000}
    }}));
}

// ---- one-time pairing -------------------------------------------------------

fn attach_pairing_route(host: &Host, dir: &std::path::Path) {
    let store_path = dir.join("pairing-listeners-store.json");
    let store = Arc::new(WebStore::open(store_path, StorePolicy::default()).unwrap());
    let listeners = Arc::new(crate::web::listeners_api::Listeners::new(
        crate::web::listeners_api::ListenerParts {
            acp: Arc::clone(&host.state.acp),
            pty: Arc::clone(&host.state.pty),
            relay: Arc::clone(&host.relay),
            registry: Arc::clone(&host.state.registry),
            acp_catalog: None,
            acp_install: None,
            store,
            state_dir: dir.to_path_buf(),
            allow_remote_writes: true,
            remote_policy: crate::web::host_policy::RemotePolicy::Unrestricted,
            rune_client: crate::web::assets::rune::RuneClient::Off,
        },
    ));
    listeners.set_external_url(Some("https://pair.example/app#token=legacy-secret".to_string()));
    host.relay.set_listeners(Some(Arc::clone(&listeners)));
    host.relay.set_pairing_route_provider(Some(listeners));
}

fn pairing_host(dir: &std::path::Path) -> Host {
    let mut host = completing_host();
    host.state.connections = crate::web::connection_runtime::ConnectionRuntime::default()
        .with_remote_auth_dir(dir.to_path_buf());
    attach_pairing_route(&host, dir);
    host
}

struct SuspendedPairingRoute {
    entered: tokio::sync::Notify,
    release: tokio::sync::Notify,
}

#[async_trait::async_trait]
impl crate::web::sink::PairingRouteProvider for SuspendedPairingRoute {
    async fn pairing_route(&self) -> Option<String> {
        self.entered.notify_one();
        self.release.notified().await;
        Some("https://pair.example/app#token=legacy-secret".to_string())
    }
}

async fn authenticate_signed<W: Wire>(wire: &mut W, dir: &std::path::Path, device_id: &str, credential: &str, access: crate::web::auth::registry::Access) {
    let device = crate::web::auth::challenge::register_signed_test_device_with_access(
        dir,
        device_id,
        credential,
        crate::web::auth::registry::Approval::Approved,
        access,
    );
    let challenge = wire.wait_event("authChallenge").await;
    let payload = device.payload(&challenge["payload"]);
    let reply = request(wire, "signed-auth", "authenticate", payload).await;
    assert_eq!(reply["ok"], true, "signed authentication refused: {reply}");
}

struct PairingClientKey {
    key: ring::signature::EcdsaKeyPair,
    public: String,
}

impl PairingClientKey {
    fn new() -> Self {
        use ring::signature::{EcdsaKeyPair, KeyPair, ECDSA_P256_SHA256_FIXED_SIGNING};
        let rng = ring::rand::SystemRandom::new();
        let pkcs8 = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &rng).unwrap();
        let key = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, pkcs8.as_ref(), &rng).unwrap();
        let prefix = [48,89,48,19,6,7,42,134,72,206,61,2,1,6,8,42,134,72,206,61,3,1,7,3,66,0];
        let mut der = prefix.to_vec();
        der.extend_from_slice(key.public_key().as_ref());
        use base64::Engine;
        Self { key, public: base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(der) }
    }

    fn signed_payload(&self, challenge: &Value, secret_field: &str, secret: &str, device_id: Option<&str>) -> Value {
        use base64::Engine;
        let text = crate::web::auth::challenge::transcript(
            challenge["hostId"].as_str().unwrap(),
            challenge["carrier"].as_str().unwrap(),
            challenge["nonce"].as_str().unwrap(),
            secret,
            &self.public,
        );
        let signature = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(
            self.key.sign(&ring::rand::SystemRandom::new(), text.as_bytes()).unwrap().as_ref(),
        );
        let mut payload = json!({
            "version": 2,
            "protocolVersion": crate::web::ws::WS_PROTOCOL_VERSION,
            "clientInstanceId": "paired-tab",
            "publicSpki": self.public,
            "signature": signature,
            "name": "Alice phone",
            "platform": "ios",
        });
        payload[secret_field] = json!(secret);
        if let Some(device_id) = device_id {
            payload["deviceId"] = json!(device_id);
        }
        payload
    }

    fn payload(&self, challenge: &Value, code: &str) -> Value {
        self.signed_payload(challenge, "pairingCode", code, None)
    }

    fn token_payload(&self, challenge: &Value, token: &str, device_id: Option<&str>) -> Value {
        self.signed_payload(challenge, "token", token, device_id)
    }

    fn credential_payload(&self, challenge: &Value, credential: &str, device_id: &str) -> Value {
        self.signed_payload(challenge, "credential", credential, Some(device_id))
    }
}

fn pairing_code(url: &str) -> &str {
    url.split("#pair=").nth(1).unwrap().split('&').next().unwrap()
}

#[tokio::test(start_paused = true)]
async fn legacy_token_signature_enrolls_once_and_then_uses_the_device_credential() {
    let dir = tempfile::tempdir().unwrap();
    let mut host = signed_host(dir.path());
    host.state.allow_remote_writes = true;
    let mut admin = Peer::open(&host);
    authenticate_signed(
        &mut admin,
        dir.path(),
        "migration-admin",
        "migration-admin-credential",
        crate::web::auth::registry::Access::FullControl,
    ).await;

    let key = PairingClientKey::new();
    let mut upgraded = Peer::open(&host);
    let challenge = upgraded.wait_event("authChallenge").await;
    let enrolled = request(
        &mut upgraded,
        "legacy-enroll",
        "authenticate",
        key.token_payload(&challenge["payload"], "legacy-token", Some("claimed-install")),
    ).await;
    assert_eq!(enrolled["ok"], true, "legacy token enrollment refused: {enrolled}");
    assert_eq!(enrolled["payload"]["device"]["approval"], "approved");
    assert_eq!(enrolled["payload"]["device"]["access"], "full-control");
    let device_id = enrolled["payload"]["device"]["id"].as_str().unwrap().to_string();
    assert_ne!(device_id, "claimed-install", "a client-supplied deviceId became trust");
    let credential = enrolled["payload"]["credential"].as_str().expect("enrollment credential");
    assert_eq!(credential.len(), 43);

    let notice = admin.wait_event("device.paired").await;
    assert_eq!(notice["payload"]["legacy"], true);
    assert_eq!(notice["payload"]["device"]["id"], device_id);
    assert_eq!(notice["payload"]["device"]["origin"], "legacy-enrolled");

    let registry = crate::web::auth::registry::DeviceRegistry::load(dir.path()).unwrap();
    let enrolled_records: Vec<_> = registry
        .devices
        .iter()
        .filter(|device| device.origin == crate::web::auth::registry::DeviceOrigin::LegacyEnrolled)
        .collect();
    assert_eq!(enrolled_records.len(), 1);
    assert_eq!(enrolled_records[0].id, device_id);
    assert_eq!(enrolled_records[0].access, crate::web::auth::registry::Access::FullControl);

    host.state.allow_remote_writes = false;
    let mut same_key = Peer::open(&host);
    let challenge = same_key.wait_event("authChallenge").await;
    let reused = request(
        &mut same_key,
        "same-key-token",
        "authenticate",
        key.token_payload(&challenge["payload"], "legacy-token", Some("claimed-install")),
    ).await;
    assert_eq!(reused["ok"], true, "same-key token reuse refused: {reused}");
    assert_eq!(reused["payload"]["device"]["id"], device_id);
    assert_eq!(reused["payload"]["device"]["access"], "full-control");
    let saved = crate::web::auth::registry::DeviceRegistry::load(dir.path()).unwrap();
    assert_eq!(saved.devices.iter().find(|d| d.id == device_id).unwrap().access, crate::web::auth::registry::Access::FullControl);
    assert!(reused["payload"].get("credential").is_none(), "credential minted twice: {reused}");
    let registry = crate::web::auth::registry::DeviceRegistry::load(dir.path()).unwrap();
    assert_eq!(
        registry.devices.iter().filter(|device| device.origin == crate::web::auth::registry::DeviceOrigin::LegacyEnrolled).count(),
        1,
        "same key duplicated its device"
    );

    let other_key = PairingClientKey::new();
    let mut other = Peer::open(&host);
    let challenge = other.wait_event("authChallenge").await;
    let separate = request(
        &mut other,
        "other-key-token",
        "authenticate",
        other_key.token_payload(&challenge["payload"], "legacy-token", Some("claimed-install")),
    ).await;
    assert_eq!(separate["ok"], true, "different-key enrollment refused: {separate}");
    assert_ne!(separate["payload"]["device"]["id"], device_id);
    let registry = crate::web::auth::registry::DeviceRegistry::load(dir.path()).unwrap();
    assert_eq!(
        registry.devices.iter().filter(|device| device.origin == crate::web::auth::registry::DeviceOrigin::LegacyEnrolled).count(),
        2,
        "a different key with the same claimed deviceId did not get its own device"
    );

    let mut credentialed = Peer::open(&host);
    let challenge = credentialed.wait_event("authChallenge").await;
    let reply = request(
        &mut credentialed,
        "credential-auth",
        "authenticate",
        key.credential_payload(&challenge["payload"], credential, &device_id),
    ).await;
    assert_eq!(reply["ok"], true, "enrolled credential authentication refused: {reply}");
    assert_eq!(reply["payload"]["device"]["id"], device_id);
}

#[tokio::test(start_paused = true)]
async fn require_approval_does_not_demote_legacy_enrollment_and_loopback_ceiling_is_full_control() {
    let dir = tempfile::tempdir().unwrap();
    let mut registry = crate::web::auth::registry::DeviceRegistry::load(dir.path()).unwrap();
    registry.require_approval = true;
    registry.save(dir.path()).unwrap();
    let host = signed_host(dir.path());

    let key = PairingClientKey::new();
    let mut upgraded = Peer::open(&host);
    let challenge = upgraded.wait_event("authChallenge").await;
    let enrolled = request(
        &mut upgraded,
        "legacy-enroll",
        "authenticate",
        key.token_payload(&challenge["payload"], "legacy-token", None),
    ).await;
    assert_eq!(enrolled["ok"], true, "approval-mode legacy enrollment refused: {enrolled}");
    assert_eq!(enrolled["payload"]["device"]["approval"], "approved");
    assert_eq!(enrolled["payload"]["device"]["access"], "full-control");
    let registry = crate::web::auth::registry::DeviceRegistry::load(dir.path()).unwrap();
    let device = registry.devices.iter().find(|device| device.origin == crate::web::auth::registry::DeviceOrigin::LegacyEnrolled).unwrap();
    assert_eq!(device.approval, crate::web::auth::registry::Approval::Approved);
    assert_eq!(device.access, crate::web::auth::registry::Access::FullControl);
}

#[tokio::test(start_paused = true)]
async fn compat_identity_never_authenticates_v2_or_clobbers_a_signed_device() {
    let dir = tempfile::tempdir().unwrap();
    let host = signed_host(dir.path());

    let mut old = Peer::open(&host);
    old.wait_event("authChallenge").await;
    let mut payload = super::wire::authenticate_payload();
    payload["deviceId"] = json!("compat-victim");
    payload["token"] = json!("legacy-token");
    let reply = request(&mut old, "old-auth", "authenticate", payload).await;
    assert_eq!(reply["ok"], true, "old client refused: {reply}");
    let compat_credential = reply["payload"]["credential"].as_str().unwrap().to_string();

    let key = PairingClientKey::new();
    let mut signed_attempt = Peer::open(&host);
    let challenge = signed_attempt.wait_event("authChallenge").await;
    let refused = request(
        &mut signed_attempt,
        "compat-credential",
        "authenticate",
        key.credential_payload(&challenge["payload"], &compat_credential, "compat-victim"),
    ).await;
    assert_eq!(refused["err"]["code"], "AUTH_UNKNOWN_CREDENTIAL", "{refused}");

    crate::web::auth::challenge::register_signed_test_device(
        dir.path(),
        "claimed-signed",
        "claimed-signed-credential",
        crate::web::auth::registry::Approval::Approved,
    );
    let mut colliding = Peer::open(&host);
    colliding.wait_event("authChallenge").await;
    let mut payload = super::wire::authenticate_payload();
    payload["deviceId"] = json!("claimed-signed");
    payload["token"] = json!("legacy-token");
    let reply = request(&mut colliding, "collision-auth", "authenticate", payload).await;
    assert_eq!(reply["ok"], true, "legacy token itself must still authenticate: {reply}");
    assert!(reply["payload"].get("credential").is_none(), "a signed-device id was taken over: {reply}");
    let registry = crate::web::auth::registry::DeviceRegistry::load(dir.path()).unwrap();
    let claimed: Vec<_> = registry.devices.iter().filter(|device| device.id == "claimed-signed").collect();
    assert_eq!(claimed.len(), 1);
    assert_eq!(claimed[0].origin, crate::web::auth::registry::DeviceOrigin::Paired);
}

#[tokio::test(start_paused = true)]
async fn revoking_a_compat_record_blocks_only_that_claimed_legacy_id() {
    let dir = tempfile::tempdir().unwrap();
    let host = signed_host(dir.path());

    let mut first = Peer::open(&host);
    first.wait_event("authChallenge").await;
    let mut payload = super::wire::authenticate_payload();
    payload["deviceId"] = json!("compat-blocked");
    payload["token"] = json!("legacy-token");
    assert_eq!(request(&mut first, "first-auth", "authenticate", payload).await["ok"], true);

    let mut admin = Peer::open(&host);
    authenticate_signed(
        &mut admin,
        dir.path(),
        "compat-admin",
        "compat-admin-credential",
        crate::web::auth::registry::Access::FullControl,
    ).await;
    let revoked = request(&mut admin, "revoke-compat", "devices.revoke", json!({"deviceId":"compat-blocked"})).await;
    assert_eq!(revoked, json!({"id":"revoke-compat","ok":true,"payload":{"deviceId":"compat-blocked","revoked":true}}));
    let list = request(&mut admin, "list-compat", "devices.list", json!({})).await;
    let row = list["payload"].as_array().unwrap().iter().find(|row| row["id"] == "compat-blocked").unwrap();
    assert_eq!(row["origin"], "compat");
    assert_eq!(row["compat"], true);
    assert_eq!(row["requiresTokenRotation"], true);
    assert_eq!(row["revoked"], true);

    let mut blocked = Peer::open(&host);
    blocked.wait_event("authChallenge").await;
    let mut payload = super::wire::authenticate_payload();
    payload["deviceId"] = json!("compat-blocked");
    payload["token"] = json!("legacy-token");
    let blocked_reply = request(&mut blocked, "blocked-auth", "authenticate", payload).await;
    assert_eq!(blocked_reply["ok"], false);
    assert_eq!(blocked_reply["err"]["code"], "unauthorized", "{blocked_reply}");

    let mut unrelated = Peer::open(&host);
    unrelated.wait_event("authChallenge").await;
    let mut payload = super::wire::authenticate_payload();
    payload["deviceId"] = json!("compat-other");
    payload["token"] = json!("legacy-token");
    let unrelated_reply = request(&mut unrelated, "other-auth", "authenticate", payload).await;
    assert_eq!(unrelated_reply["ok"], true, "compat revocation affected another deviceId: {unrelated_reply}");
}

#[tokio::test(start_paused = true)]
async fn pairing_create_waits_for_a_live_share_route() {
    let dir = tempfile::tempdir().unwrap();
    let mut host = completing_host();
    host.state.connections = crate::web::connection_runtime::ConnectionRuntime::default()
        .with_remote_auth_dir(dir.path().to_path_buf());
    let mut host_local = ChannelPeer::open(&host);
    authenticate(&mut host_local).await;

    let inactive = request(&mut host_local, "inactive-create", "pairing.create", json!({"access":"view-only"})).await;
    assert_eq!(inactive["err"]["code"], "PAIRING_UNAVAILABLE", "{inactive}");

    attach_pairing_route(&host, dir.path());
    let active = request(&mut host_local, "active-create", "pairing.create", json!({"access":"view-only"})).await;
    assert_eq!(active["ok"], true, "active share route refused pairing create: {active}");
    assert!(active["payload"]["url"].as_str().unwrap().starts_with("https://pair.example/app/#pair="));
}

#[tokio::test(start_paused = true)]
async fn host_local_auth_alone_leaves_remote_state_uncreated_until_pairing_activation() {
    let dir = tempfile::tempdir().unwrap();
    let mut host = completing_host();
    host.state.connections = crate::web::connection_runtime::ConnectionRuntime::default()
        .with_remote_auth_dir(dir.path().to_path_buf());
    let mut host_local = ChannelPeer::open(&host);
    authenticate(&mut host_local).await;

    assert!(
        !dir.path().join("remote").exists(),
        "host-local IPC authentication created remote identity state"
    );

    attach_pairing_route(&host, dir.path());
    let created = request(&mut host_local, "host-create", "pairing.create", json!({"access":"full-control"})).await;
    assert_eq!(created["ok"], true, "host-local create refused: {created}");
    assert!(
        dir.path().join("remote").is_dir(),
        "pairing activation did not open the remote identity state"
    );
    let code = pairing_code(created["payload"]["url"].as_str().unwrap()).to_string();

    let key = PairingClientKey::new();
    let mut enrollee = Peer::open(&host);
    let challenge = enrollee.wait_event("authChallenge").await;
    let enrolled = request(&mut enrollee, "enroll", "authenticate", key.payload(&challenge["payload"], &code)).await;
    assert_eq!(enrolled["ok"], true, "pairing enrollment refused: {enrolled}");
    let notice = host_local.wait_event("device.paired").await;
    assert_eq!(notice["payload"]["device"]["name"], "Alice phone");
}

#[tokio::test(start_paused = true)]
async fn pairing_create_rechecks_authorization_after_route_resolution() {
    let dir = tempfile::tempdir().unwrap();
    let mut host = completing_host();
    host.state.connections = crate::web::connection_runtime::ConnectionRuntime::default()
        .with_remote_auth_dir(dir.path().to_path_buf());
    let route = Arc::new(SuspendedPairingRoute {
        entered: tokio::sync::Notify::new(),
        release: tokio::sync::Notify::new(),
    });
    host.relay.set_pairing_route_provider(Some(route.clone()));

    let mut admin = Peer::open(&host);
    authenticate_signed(
        &mut admin,
        dir.path(),
        "route-race-device",
        "route-race-credential",
        crate::web::auth::registry::Access::FullControl,
    ).await;

    let mut create = std::pin::pin!(request(
        &mut admin,
        "race-create",
        "pairing.create",
        json!({"access":"full-control"}),
    ));
    tokio::select! {
        () = route.entered.notified() => {}
        reply = &mut create => panic!("pairing.create completed before the suspended route test could revoke the device: {reply}"),
    }

    let auth = crate::web::auth::principal::RemoteAuth::shared(dir.path().to_path_buf()).unwrap();
    auth.revoke("route-race-device").unwrap();
    route.release.notify_one();
    let denied = create.await;
    assert_eq!(
        denied["err"]["code"], "PAIRING_NOT_AUTHORIZED",
        "a revocation landing while the share route resolved still minted a pairing code: {denied}"
    );
}

#[tokio::test(start_paused = true)]
async fn pairing_create_permission_matrix_and_url_shape() {
    let dir = tempfile::tempdir().unwrap();
    let host = pairing_host(dir.path());

    let mut full = Peer::open(&host);
    authenticate_signed(&mut full, dir.path(), "full-device", "full-credential", crate::web::auth::registry::Access::FullControl).await;
    let before_create = crate::web::auth::challenge::now();
    let created = request(&mut full, "pair-create", "pairing.create", json!({"access":"full-control"})).await;
    let after_create = crate::web::auth::challenge::now();
    assert_eq!(created["ok"], true, "full-control create refused: {created}");
    let url = created["payload"]["url"].as_str().unwrap();
    assert!(url.starts_with("https://pair.example/app/#pair="), "{url}");
    assert!(url.contains("&host="), "{url}");
    assert!(url.contains("&key="), "{url}");
    assert!(!url.contains("legacy-secret"), "{url}");
    assert_eq!(pairing_code(url).len(), 43);
    let expires_at = created["payload"]["expiresAt"].as_u64().unwrap();
    assert!(
        (before_create + 120_000..=after_create + 120_000).contains(&expires_at),
        "{expires_at} outside {before_create}..={after_create} + TTL"
    );

    let mut host_local = ChannelPeer::open(&host);
    authenticate(&mut host_local).await;
    let host_created = request(&mut host_local, "host-create", "pairing.create", json!({"access":"view-only"})).await;
    assert_eq!(host_created["ok"], true, "host-local create refused: {host_created}");

    let mut legacy = Peer::open(&host);
    legacy.wait_event("authChallenge").await;
    let mut auth = super::wire::authenticate_payload();
    auth["token"] = json!("legacy-token");
    assert_eq!(request(&mut legacy, "legacy-auth", "authenticate", auth).await["ok"], true);
    let denied_legacy = request(&mut legacy, "legacy-create", "pairing.create", json!({"access":"view-only"})).await;
    assert_eq!(denied_legacy["err"]["code"], "PAIRING_NOT_AUTHORIZED");

    let mut view = Peer::open(&host);
    authenticate_signed(&mut view, dir.path(), "view-device", "view-credential", crate::web::auth::registry::Access::ViewOnly).await;
    let denied_view = request(&mut view, "view-create", "pairing.create", json!({"access":"view-only"})).await;
    assert_eq!(denied_view["err"]["code"], "PAIRING_NOT_AUTHORIZED");

    let pending = crate::web::auth::challenge::register_signed_test_device(
        dir.path(),
        "pending-device",
        "pending-credential",
        crate::web::auth::registry::Approval::Pending,
    );
    let mut pending_wire = Peer::open(&host);
    let challenge = pending_wire.wait_event("authChallenge").await;
    assert_eq!(request(&mut pending_wire, "pending-auth", "authenticate", pending.payload(&challenge["payload"])).await["ok"], true);
    let denied_pending = request(&mut pending_wire, "pending-create", "pairing.create", json!({"access":"view-only"})).await;
    assert_eq!(denied_pending["err"]["code"], "DEVICE_PENDING");
}


#[tokio::test(start_paused = true)]
async fn host_local_pairing_code_survives_create_reply() {
    let dir = tempfile::tempdir().unwrap();
    let host = pairing_host(dir.path());

    let mut host_local = ChannelPeer::open(&host);
    authenticate(&mut host_local).await;
    let created = request(&mut host_local, "host-create", "pairing.create", json!({"access":"full-control"})).await;
    assert_eq!(created["ok"], true, "host-local create refused: {created}");
    let code = pairing_code(created["payload"]["url"].as_str().unwrap()).to_string();

    // Host-local IPC has no signed challenge of its own. The service must be
    // held by the host runtime, not by this request handler, or the in-memory
    // code dies before the remote device can redeem it.
    let key = PairingClientKey::new();
    let mut enrollee = Peer::open(&host);
    let challenge = enrollee.wait_event("authChallenge").await;
    let enrolled = request(&mut enrollee, "enroll", "authenticate", key.payload(&challenge["payload"], &code)).await;
    assert_eq!(enrolled["ok"], true, "host-local pairing code did not survive: {enrolled}");
    assert_eq!(enrolled["payload"]["device"]["access"], "full-control");
}

#[tokio::test(start_paused = true)]
async fn pairing_create_and_notices_recheck_live_device_access() {
    let dir = tempfile::tempdir().unwrap();
    let host = pairing_host(dir.path());

    let mut admin = Peer::open(&host);
    authenticate_signed(&mut admin, dir.path(), "live-admin", "live-admin-credential", crate::web::auth::registry::Access::FullControl).await;
    let created = request(&mut admin, "before-downgrade", "pairing.create", json!({"access":"full-control"})).await;
    assert_eq!(created["ok"], true, "approved full-control create refused: {created}");
    let code = pairing_code(created["payload"]["url"].as_str().unwrap()).to_string();

    let auth = crate::web::auth::principal::RemoteAuth::shared(dir.path().to_path_buf()).unwrap();
    auth.approve("live-admin", crate::web::auth::registry::Access::ViewOnly).unwrap();
    let denied = request(&mut admin, "after-downgrade", "pairing.create", json!({"access":"full-control"})).await;
    assert_eq!(denied["err"]["code"], "PAIRING_NOT_AUTHORIZED", "{denied}");

    // A downgrade also removes the already-open socket from future pairing
    // notices, even though the device remains connected.
    let key = PairingClientKey::new();
    let mut enrollee = Peer::open(&host);
    let challenge = enrollee.wait_event("authChallenge").await;
    let enrolled = request(&mut enrollee, "enroll", "authenticate", key.payload(&challenge["payload"], &code)).await;
    assert_eq!(enrolled["ok"], true, "pre-downgrade code refused: {enrolled}");
    admin.read_for(Duration::from_millis(100)).await;
    assert!(admin.events_of("device.paired").is_empty(), "downgraded admin received a trust notice");
}

#[tokio::test(start_paused = true)]
async fn pairing_redemption_replays_for_same_key_and_events_only_reach_trusted_sockets() {
    let dir = tempfile::tempdir().unwrap();
    let mut registry = crate::web::auth::registry::DeviceRegistry::load(dir.path()).unwrap();
    registry.require_approval = true;
    registry.save(dir.path()).unwrap();
    let host = pairing_host(dir.path());

    let mut admin = Peer::open(&host);
    authenticate_signed(&mut admin, dir.path(), "admin-device", "admin-credential", crate::web::auth::registry::Access::FullControl).await;
    let created = request(&mut admin, "pair-create", "pairing.create", json!({"access":"full-control"})).await;
    let code = pairing_code(created["payload"]["url"].as_str().unwrap()).to_string();

    let mut host_local = ChannelPeer::open(&host);
    authenticate(&mut host_local).await;
    let mut view = Peer::open(&host);
    authenticate_signed(&mut view, dir.path(), "view-device", "view-credential", crate::web::auth::registry::Access::ViewOnly).await;
    let mut legacy = Peer::open(&host);
    legacy.wait_event("authChallenge").await;
    let mut legacy_auth = super::wire::authenticate_payload();
    legacy_auth["token"] = json!("legacy-token");
    assert_eq!(request(&mut legacy, "legacy-auth", "authenticate", legacy_auth).await["ok"], true);

    let pending_recipient_device = crate::web::auth::challenge::register_signed_test_device(
        dir.path(),
        "pending-recipient",
        "pending-recipient-credential",
        crate::web::auth::registry::Approval::Pending,
    );
    let mut pending_recipient = Peer::open(&host);
    let challenge = pending_recipient.wait_event("authChallenge").await;
    assert_eq!(
        request(
            &mut pending_recipient,
            "pending-recipient-auth",
            "authenticate",
            pending_recipient_device.payload(&challenge["payload"]),
        ).await["ok"],
        true
    );

    let before_logs = crate::web::log_capture::logged_lines().len();
    let key = PairingClientKey::new();
    let mut enrollee = Peer::open(&host);
    let challenge = enrollee.wait_event("authChallenge").await;
    let enrolled = request(&mut enrollee, "enroll", "authenticate", key.payload(&challenge["payload"], &code)).await;
    assert_eq!(enrolled["ok"], true, "pairing enrollment refused: {enrolled}");
    let credential = enrolled["payload"]["credential"].as_str().unwrap().to_string();
    assert_eq!(credential.len(), 43);
    assert_eq!(enrolled["payload"]["device"]["approval"], "pending");
    let approval_code = enrolled["payload"]["approvalCode"].as_str().unwrap();
    assert_eq!(approval_code.len(), 6);

    let gated = request(&mut enrollee, "pending-list", "list_sessions", json!({})).await;
    assert_eq!(gated["err"]["code"], "DEVICE_PENDING");
    let status = request(&mut enrollee, "status", "get_auth_status", json!({})).await;
    assert_eq!(status["ok"], true, "{status}");
    assert_eq!(status["payload"]["approval"], "pending");

    for event in [
        admin.wait_event("device.paired").await,
        host_local.wait_event("device.paired").await,
    ] {
        assert_eq!(event["payload"]["device"]["name"], "Alice phone");
        assert_eq!(event["payload"]["device"]["approval"], "pending");
        assert_eq!(event["payload"]["approvalCode"], approval_code);
        assert!(event["payload"]["device"].get("publicSpki").is_none());
        assert!(event["payload"]["device"].get("credentialHash").is_none());
    }
    view.read_for(Duration::from_millis(100)).await;
    legacy.read_for(Duration::from_millis(100)).await;
    pending_recipient.read_for(Duration::from_millis(100)).await;
    assert!(view.events_of("device.paired").is_empty());
    assert!(legacy.events_of("device.paired").is_empty());
    assert!(pending_recipient.events_of("device.paired").is_empty());

    let mut recovery = Peer::open(&host);
    let challenge = recovery.wait_event("authChallenge").await;
    let recovered = request(&mut recovery, "recover", "authenticate", key.payload(&challenge["payload"], &code)).await;
    assert_eq!(recovered["ok"], true, "same-key recovery refused: {recovered}");
    assert_eq!(recovered["payload"]["credential"], credential);
    assert_eq!(recovered["payload"]["device"]["id"], enrolled["payload"]["device"]["id"]);

    let wrong = PairingClientKey::new();
    let mut wrong_wire = Peer::open(&host);
    let challenge = wrong_wire.wait_event("authChallenge").await;
    let wrong_reply = request(&mut wrong_wire, "wrong", "authenticate", wrong.payload(&challenge["payload"], &code)).await;
    assert_eq!(wrong_reply["err"]["code"], "PAIRING_WRONG_KEY");

    let new_logs = crate::web::log_capture::logged_lines()[before_logs..].join("\n");
    assert!(!new_logs.contains(&code), "pairing code logged: {new_logs}");
    assert!(!new_logs.contains(&credential), "credential logged: {new_logs}");
    assert!(!new_logs.contains(&key.public), "device public key logged: {new_logs}");
}

// ---- d6 device management ---------------------------------------------------

async fn assert_management_requests_refused<W: Wire>(wire: &mut W, prefix: &str, code: &str) {
    let cases = [
        ("list", "devices.list", json!({})),
        ("revoke", "devices.revoke", json!({"deviceId":"missing-device"})),
        ("approve", "devices.approve", json!({"deviceId":"missing-device","approvalCode":"123456","access":"full-control"})),
        ("reject", "devices.reject", json!({"deviceId":"missing-device"})),
        ("set-access", "devices.set_access", json!({"deviceId":"missing-device","access":"full-control"})),
        ("set-can-approve", "device_set_can_approve", json!({"deviceId":"missing-device","canApprove":false})),
    ];
    for (case, kind, payload) in cases {
        let id = format!("{prefix}-{case}");
        let reply = if kind == "device_set_can_approve" {
            command_request(wire, &id, kind, payload, &format!("cmd-{id}")).await
        } else {
            request(wire, &id, kind, payload).await
        };
        assert_eq!(reply["err"]["code"], code, "{kind} was not refused for {prefix}: {reply}");
    }
}

fn set_pending_approval_code(dir: &std::path::Path, device_id: &str, code: &str) {
    let mut registry = crate::web::auth::registry::DeviceRegistry::load(dir).unwrap();
    let device = registry.devices.iter_mut().find(|device| device.id == device_id).unwrap();
    device.approval_code_hash = Some(crate::web::auth::devices::approval_code_hash(code));
    registry.save(dir).unwrap();
}

#[tokio::test(start_paused = true)]
async fn devices_list_permission_matrix_and_public_projection_are_literal() {
    let dir = tempfile::tempdir().unwrap();
    crate::web::auth::challenge::register_signed_test_device_with_access(
        dir.path(), "admin-device", "admin-credential", crate::web::auth::registry::Approval::Approved,
        crate::web::auth::registry::Access::FullControl,
    );
    crate::web::auth::challenge::register_signed_test_device_with_access(
        dir.path(), "view-device", "view-credential", crate::web::auth::registry::Approval::Approved,
        crate::web::auth::registry::Access::ViewOnly,
    );
    let host = pairing_host(dir.path());
    let mut admin = Peer::open(&host);
    authenticate_signed(&mut admin, dir.path(), "admin-device", "admin-credential", crate::web::auth::registry::Access::FullControl).await;
    // `authenticate_signed` registers an already-present id a second time in
    // the pairing helper style only when the caller uses fresh ids; here the
    // device pre-exists, so authenticate directly instead is unnecessary:
    // the helper's upsert preserves the same public row.

    let list = request(&mut admin, "list", "devices.list", json!({})).await;
    assert_eq!(list["ok"], true, "{list}");
    let rows = list["payload"].as_array().unwrap();
    let admin_row = rows.iter().find(|row| row["id"] == "admin-device").unwrap();
    assert_eq!(admin_row["access"], "full-control");
    assert_eq!(admin_row["approval"], "approved");
    assert_eq!(admin_row["revoked"], false);
    assert_eq!(admin_row["canApprove"], true);
    let view_row = rows.iter().find(|row| row["id"] == "view-device").unwrap();
    assert!(view_row.get("canApprove").is_none(), "false stays omitted: {view_row}");
    let serialized = serde_json::to_string(&list["payload"]).unwrap();
    for forbidden in ["publicSpki", "credentialHash", "approvalCodeHash", "device-public-key"] {
        assert!(!serialized.contains(forbidden), "{serialized}");
    }

    let mut host_local = ChannelPeer::open(&host);
    authenticate(&mut host_local).await;
    assert_eq!(request(&mut host_local, "host-list", "devices.list", json!({})).await["ok"], true);

    let mut view = Peer::open(&host);
    authenticate_signed(&mut view, dir.path(), "view-device", "view-credential", crate::web::auth::registry::Access::ViewOnly).await;
    assert_eq!(
        request(&mut view, "view-list", "devices.list", json!({})).await,
        json!({"id":"view-list","ok":false,"err":{"code":"DEVICE_MANAGEMENT_FORBIDDEN","message":"only an approved full-control device or the host-local operator may manage devices"}})
    );
    assert_management_requests_refused(&mut view, "view-all", "DEVICE_MANAGEMENT_FORBIDDEN").await;

    let mut legacy = Peer::open(&host);
    legacy.wait_event("authChallenge").await;
    assert_eq!(request(&mut legacy, "legacy-auth", "authenticate", super::wire::authenticate_payload()).await["ok"], true);
    assert_eq!(
        request(&mut legacy, "legacy-list", "devices.list", json!({})).await,
        json!({"id":"legacy-list","ok":false,"err":{"code":"DEVICE_MANAGEMENT_FORBIDDEN","message":"only an approved full-control device or the host-local operator may manage devices"}})
    );
    assert_management_requests_refused(&mut legacy, "legacy-all", "DEVICE_MANAGEMENT_FORBIDDEN").await;

    let pending = crate::web::auth::challenge::register_signed_test_device(
        dir.path(), "pending-device", "pending-credential", crate::web::auth::registry::Approval::Pending,
    );
    let mut pending_wire = Peer::open(&host);
    let challenge = pending_wire.wait_event("authChallenge").await;
    assert_eq!(request(&mut pending_wire, "pending-auth", "authenticate", pending.payload(&challenge["payload"])).await["ok"], true);
    assert_eq!(
        request(&mut pending_wire, "pending-list", "devices.list", json!({})).await,
        json!({"id":"pending-list","ok":false,"err":{"code":"DEVICE_PENDING","message":"device is waiting for approval"}})
    );
    assert_management_requests_refused(&mut pending_wire, "pending-all", "DEVICE_PENDING").await;
}

#[tokio::test(start_paused = true)]
async fn devices_approve_uses_literal_code_and_scopes_approved_event() {
    let dir = tempfile::tempdir().unwrap();
    let pending = crate::web::auth::challenge::register_signed_test_device_with_access(
        dir.path(), "approval-target", "target-credential", crate::web::auth::registry::Approval::Pending,
        crate::web::auth::registry::Access::FullControl,
    );
    set_pending_approval_code(dir.path(), "approval-target", "123456");
    let rejected_pending = crate::web::auth::challenge::register_signed_test_device_with_access(
        dir.path(), "reject-target", "reject-credential", crate::web::auth::registry::Approval::Pending,
        crate::web::auth::registry::Access::FullControl,
    );
    let host = pairing_host(dir.path());

    let mut admin = Peer::open(&host);
    authenticate_signed(&mut admin, dir.path(), "admin-device", "admin-credential", crate::web::auth::registry::Access::FullControl).await;
    let mut host_local = ChannelPeer::open(&host);
    authenticate(&mut host_local).await;
    let mut view = Peer::open(&host);
    authenticate_signed(&mut view, dir.path(), "view-device", "view-credential", crate::web::auth::registry::Access::ViewOnly).await;
    let mut legacy = Peer::open(&host);
    legacy.wait_event("authChallenge").await;
    assert_eq!(request(&mut legacy, "legacy-auth", "authenticate", super::wire::authenticate_payload()).await["ok"], true);

    let mut pending_wire = Peer::open(&host);
    let challenge = pending_wire.wait_event("authChallenge").await;
    assert_eq!(request(&mut pending_wire, "pending-auth", "authenticate", pending.payload(&challenge["payload"])).await["ok"], true);

    assert_eq!(
        request(&mut admin, "bad-approve", "devices.approve", json!({"deviceId":"approval-target","approvalCode":"654321","access":"full-control"})).await,
        json!({"id":"bad-approve","ok":false,"err":{"code":"DEVICE_APPROVAL_CODE_INVALID","message":"approval code does not match"}})
    );
    let approved = request(&mut admin, "approve", "devices.approve", json!({"deviceId":"approval-target","approvalCode":"123456","access":"full-control"})).await;
    assert_eq!(approved["ok"], true, "{approved}");
    assert_eq!(approved["payload"]["id"], "approval-target");
    assert_eq!(approved["payload"]["approval"], "approved");
    assert_eq!(approved["payload"]["access"], "full-control");
    assert_eq!(approved["payload"]["revoked"], false);
    assert!(approved["payload"].get("publicSpki").is_none());
    assert!(approved["payload"].get("credentialHash").is_none());

    for event in [admin.wait_event("device.approved").await, host_local.wait_event("device.approved").await] {
        assert_eq!(event["payload"], json!({"deviceId":"approval-target","access":"full-control"}));
    }
    view.read_for(Duration::from_millis(100)).await;
    legacy.read_for(Duration::from_millis(100)).await;
    pending_wire.read_for(Duration::from_millis(100)).await;
    assert!(view.events_of("device.approved").is_empty());
    assert!(legacy.events_of("device.approved").is_empty());
    assert!(pending_wire.events_of("device.approved").is_empty());

    // Approval deliberately does not upgrade the already-authenticated pending
    // socket: it must prove possession again on a fresh authentication.
    assert_eq!(
        request(&mut pending_wire, "still-pending", "devices.list", json!({})).await["err"]["code"],
        "DEVICE_PENDING"
    );
    let mut reauthed = Peer::open(&host);
    let challenge = reauthed.wait_event("authChallenge").await;
    assert_eq!(request(&mut reauthed, "reauth", "authenticate", pending.payload(&challenge["payload"])).await["ok"], true);

    let approved_reject = request(&mut admin, "reject-approved", "devices.reject", json!({"deviceId":"approval-target"})).await;
    assert_eq!(approved_reject["err"]["code"], "DEVICE_NOT_PENDING");
    let rejected = request(&mut admin, "reject", "devices.reject", json!({"deviceId":"reject-target"})).await;
    assert_eq!(rejected, json!({"id":"reject","ok":true,"payload":{"deviceId":"reject-target","rejected":true}}));
    let mut rejected_wire = Peer::open(&host);
    let challenge = rejected_wire.wait_event("authChallenge").await;
    let refused = request(&mut rejected_wire, "rejected-auth", "authenticate", rejected_pending.payload(&challenge["payload"])).await;
    assert_eq!(refused["ok"], false, "{refused}");
}

#[tokio::test(start_paused = true)]
async fn devices_revoke_disconnects_only_that_device_and_scopes_revoked_event() {
    let dir = tempfile::tempdir().unwrap();
    let host = pairing_host(dir.path());
    let mut admin = Peer::open(&host);
    authenticate_signed(&mut admin, dir.path(), "admin-device", "admin-credential", crate::web::auth::registry::Access::FullControl).await;
    let mut target = Peer::open(&host);
    authenticate_signed(&mut target, dir.path(), "target-device", "target-credential", crate::web::auth::registry::Access::FullControl).await;
    let mut survivor = Peer::open(&host);
    authenticate_signed(&mut survivor, dir.path(), "survivor-device", "survivor-credential", crate::web::auth::registry::Access::FullControl).await;
    let mut view = Peer::open(&host);
    authenticate_signed(&mut view, dir.path(), "view-device", "view-credential", crate::web::auth::registry::Access::ViewOnly).await;
    let mut host_local = ChannelPeer::open(&host);
    authenticate(&mut host_local).await;
    let mut legacy = Peer::open(&host);
    legacy.wait_event("authChallenge").await;
    assert_eq!(request(&mut legacy, "legacy-auth", "authenticate", super::wire::authenticate_payload()).await["ok"], true);
    let pending = crate::web::auth::challenge::register_signed_test_device(
        dir.path(), "pending-revoke-recipient", "pending-credential", crate::web::auth::registry::Approval::Pending,
    );
    let mut pending_wire = Peer::open(&host);
    let challenge = pending_wire.wait_event("authChallenge").await;
    assert_eq!(
        request(&mut pending_wire, "pending-auth", "authenticate", pending.payload(&challenge["payload"])).await["ok"],
        true
    );

    let revoked = request(&mut admin, "revoke", "devices.revoke", json!({"deviceId":"target-device"})).await;
    assert_eq!(revoked, json!({"id":"revoke","ok":true,"payload":{"deviceId":"target-device","revoked":true}}));
    assert_eq!(target.wait_close().await, Some((4001, "DEVICE_REVOKED".to_string())));
    assert_eq!(admin.wait_event("device.revoked").await["payload"], json!({"deviceId":"target-device"}));
    assert_eq!(survivor.wait_event("device.revoked").await["payload"], json!({"deviceId":"target-device"}));
    assert_eq!(host_local.wait_event("device.revoked").await["payload"], json!({"deviceId":"target-device"}));
    view.read_for(Duration::from_millis(100)).await;
    legacy.read_for(Duration::from_millis(100)).await;
    pending_wire.read_for(Duration::from_millis(100)).await;
    assert!(view.events_of("device.revoked").is_empty());
    assert!(legacy.events_of("device.revoked").is_empty());
    assert!(pending_wire.events_of("device.revoked").is_empty());

    let ping = request(&mut survivor, "survivor-ping", "ping", json!({})).await;
    assert_eq!(ping, json!({"id":"survivor-ping","ok":true,"payload":{}}));
    let admin_ping = request(&mut admin, "admin-ping", "ping", json!({})).await;
    assert_eq!(admin_ping["ok"], true, "{admin_ping}");

    let auth = crate::web::auth::principal::RemoteAuth::shared(dir.path().to_path_buf()).unwrap();
    assert_eq!(auth.live_state("target-device"), crate::web::auth::principal::LiveDeviceState::Revoked);
    assert_eq!(auth.live_state("survivor-device"), crate::web::auth::principal::LiveDeviceState::Approved);
}

#[tokio::test(start_paused = true)]
async fn devices_self_revoke_is_permitted_and_closes_the_calling_socket() {
    let dir = tempfile::tempdir().unwrap();
    let host = pairing_host(dir.path());
    let mut device = Peer::open(&host);
    authenticate_signed(&mut device, dir.path(), "self-device", "self-credential", crate::web::auth::registry::Access::FullControl).await;
    send_request(&device, "self-revoke", "devices.revoke", json!({"deviceId":"self-device"}));
    let reply = device.wait_reply("self-revoke").await;
    assert_eq!(reply, json!({"id":"self-revoke","ok":true,"payload":{"deviceId":"self-device","revoked":true}}));
    device.read_for(Duration::from_millis(1_100)).await;
    assert_eq!(device.wait_close().await, Some((4001, "DEVICE_REVOKED".to_string())));
    let auth = crate::web::auth::principal::RemoteAuth::shared(dir.path().to_path_buf()).unwrap();
    assert_eq!(auth.live_state("self-device"), crate::web::auth::principal::LiveDeviceState::Revoked);
}

#[tokio::test(start_paused = true)]
async fn ws_live_state_watchdog_closes_a_revoked_device_without_touching_the_survivor() {
    let dir = tempfile::tempdir().unwrap();
    let host = pairing_host(dir.path());
    let mut target = Peer::open(&host);
    authenticate_signed(&mut target, dir.path(), "watchdog-target", "target-credential", crate::web::auth::registry::Access::FullControl).await;
    let mut survivor = Peer::open(&host);
    authenticate_signed(&mut survivor, dir.path(), "watchdog-survivor", "survivor-credential", crate::web::auth::registry::Access::FullControl).await;

    let registry = crate::web::auth::principal::RemoteAuth::shared(dir.path().to_path_buf()).unwrap();
    registry.revoke("watchdog-target").unwrap();
    target.read_for(Duration::from_millis(1_100)).await;
    assert_eq!(target.wait_close().await, Some((4001, "DEVICE_REVOKED".to_string())));
    let ping = request(&mut survivor, "survivor-after-watchdog", "ping", json!({})).await;
    assert_eq!(ping, json!({"id":"survivor-after-watchdog","ok":true,"payload":{}}));
}

#[tokio::test(start_paused = true)]
async fn devices_set_access_upgrades_a_view_only_device_and_reconnects_its_socket() {
    let dir = tempfile::tempdir().unwrap();
    let host = pairing_host(dir.path());
    let mut admin = Peer::open(&host);
    authenticate_signed(&mut admin, dir.path(), "access-admin", "admin-credential", crate::web::auth::registry::Access::FullControl).await;
    let mut viewer = Peer::open(&host);
    authenticate_signed(&mut viewer, dir.path(), "access-viewer", "viewer-credential", crate::web::auth::registry::Access::ViewOnly).await;

    // A view-only device cannot change anyone's access, including its own.
    let refused = request(&mut viewer, "self-upgrade", "devices.set_access", json!({"deviceId":"access-viewer","access":"full-control"})).await;
    assert_eq!(refused["err"]["code"], "DEVICE_MANAGEMENT_FORBIDDEN", "{refused}");

    let changed = request(&mut admin, "upgrade", "devices.set_access", json!({"deviceId":"access-viewer","access":"full-control"})).await;
    assert_eq!(changed["ok"], true, "{changed}");
    assert_eq!(changed["payload"]["id"], "access-viewer");
    assert_eq!(changed["payload"]["access"], "full-control");
    assert_eq!(changed["payload"]["approval"], "approved");
    assert!(changed["payload"].get("credentialHash").is_none());
    // Every open device-management screen hears the change so its list refreshes.
    let event = admin.wait_event("device.approved").await;
    assert_eq!(event["payload"], json!({"deviceId":"access-viewer","access":"full-control"}));

    // The viewer's socket closes with a reconnect code, not the revoked one.
    viewer.read_for(Duration::from_millis(1_100)).await;
    assert_eq!(viewer.wait_close().await, Some((1012, "DEVICE_ACCESS_CHANGED".to_string())));
    let ping = request(&mut admin, "admin-ping", "ping", json!({})).await;
    assert_eq!(ping["ok"], true, "{ping}");
    let auth = crate::web::auth::principal::RemoteAuth::shared(dir.path().to_path_buf()).unwrap();
    assert_eq!(auth.device("access-viewer").unwrap().access, crate::web::auth::registry::Access::FullControl);
    assert_eq!(auth.live_state("access-viewer"), crate::web::auth::principal::LiveDeviceState::Approved);
}

#[tokio::test(start_paused = true)]
async fn device_set_can_approve_requires_a_command_id_and_replays_the_first_outcome() {
    let dir = tempfile::tempdir().unwrap();
    let host = pairing_host(dir.path());
    let mut admin = Peer::open(&host);
    authenticate_signed(&mut admin, dir.path(), "approve-admin", "admin-credential", crate::web::auth::registry::Access::FullControl).await;
    let mut target = Peer::open(&host);
    authenticate_signed(&mut target, dir.path(), "approve-target", "target-credential", crate::web::auth::registry::Access::FullControl).await;

    let bare = request(&mut admin, "bare", "device_set_can_approve", json!({"deviceId":"approve-target","canApprove":false})).await;
    assert_eq!(bare["err"]["code"], "invalid_command_id", "{bare}");

    let payload = json!({"deviceId":"approve-target","canApprove":false});
    let changed = command_request(&mut admin, "set-off", "device_set_can_approve", payload.clone(), "cmd-approve-off").await;
    assert_eq!(changed["ok"], true, "{changed}");
    assert_eq!(changed["payload"]["id"], "approve-target");
    assert!(changed["payload"].get("canApprove").is_none(), "false stays omitted by the additive projection: {changed}");
    let event = admin.wait_event("device.approved").await;
    assert_eq!(event["payload"], json!({"deviceId":"approve-target","access":"full-control"}));
    let auth = crate::web::auth::principal::RemoteAuth::shared(dir.path().to_path_buf()).unwrap();
    assert_eq!(auth.device("approve-target").unwrap().can_approve, Some(false));
    assert!(!auth.device("approve-target").unwrap().may_approve());
    let self_grant = command_request(&mut target, "self-on", "device_set_can_approve", json!({"deviceId":"approve-target","canApprove":true}), "cmd-self-on").await;
    assert_eq!(self_grant["err"]["code"], "APPROVE_SELF_GRANT", "{self_grant}");
    let proxy_grant = command_request(&mut target, "proxy-on", "device_set_can_approve", json!({"deviceId":"approve-admin","canApprove":true}), "cmd-proxy-on").await;
    assert_eq!(proxy_grant["err"]["code"], "APPROVE_NOT_ALLOWED", "{proxy_grant}");

    // A same-fingerprint resend replays the stored first outcome instead of
    // running the mutation a second time.
    let replay = command_request(&mut admin, "set-off-retry", "device_set_can_approve", payload, "cmd-approve-off").await;
    assert_eq!(replay["ok"], true, "{replay}");
    assert_eq!(replay["payload"]["id"], "approve-target");
    let conflict = command_request(&mut admin, "set-off-conflict", "device_set_can_approve", json!({"deviceId":"approve-target","canApprove":true}), "cmd-approve-off").await;
    assert_eq!(conflict["err"]["code"], "command_conflict", "{conflict}");

    let host_local = command_request(&mut admin, "set-host", "device_set_can_approve", json!({"deviceId":"host-local","canApprove":false}), "cmd-approve-host").await;
    assert_eq!(host_local["err"]["code"], "DEVICE_HOST_LOCAL_IMMUTABLE", "{host_local}");

    let on = command_request(&mut admin, "set-on", "device_set_can_approve", json!({"deviceId":"approve-target","canApprove":true}), "cmd-approve-on").await;
    assert_eq!(on["ok"], true, "{on}");
    assert_eq!(on["payload"]["canApprove"], true, "{on}");
    assert!(auth.device("approve-target").unwrap().may_approve());
}

#[tokio::test(start_paused = true)]
async fn devices_set_access_downgrade_closes_the_device_socket_at_once_with_1012() {
    let dir = tempfile::tempdir().unwrap();
    let host = pairing_host(dir.path());
    let mut admin = Peer::open(&host);
    authenticate_signed(&mut admin, dir.path(), "wake-admin", "admin-credential", crate::web::auth::registry::Access::FullControl).await;
    let mut target = Peer::open(&host);
    authenticate_signed(&mut target, dir.path(), "wake-target", "target-credential", crate::web::auth::registry::Access::FullControl).await;
    // Step past one watchdog tick so the next one is ~0.9 s away: a close
    // inside the 500 ms window below can only come from the immediate wake.
    target.read_for(Duration::from_millis(1_100)).await;

    let changed = request(&mut admin, "downgrade", "devices.set_access", json!({"deviceId":"wake-target","access":"view-only"})).await;
    assert_eq!(changed["ok"], true, "{changed}");
    assert_eq!(changed["payload"]["access"], "view-only");

    let close = tokio::time::timeout(Duration::from_millis(500), target.wait_close()).await;
    assert_eq!(
        close.expect("access change must close the socket before the next watchdog tick"),
        Some((1012, "DEVICE_ACCESS_CHANGED".to_string())),
    );
    let ping = request(&mut admin, "admin-ping-after-wake", "ping", json!({})).await;
    assert_eq!(ping["ok"], true, "{ping}");
}

#[tokio::test(start_paused = true)]
async fn devices_set_access_to_the_same_access_leaves_the_device_socket_open() {
    let dir = tempfile::tempdir().unwrap();
    let host = pairing_host(dir.path());
    let mut admin = Peer::open(&host);
    authenticate_signed(&mut admin, dir.path(), "same-admin", "admin-credential", crate::web::auth::registry::Access::FullControl).await;
    let mut target = Peer::open(&host);
    authenticate_signed(&mut target, dir.path(), "same-target", "target-credential", crate::web::auth::registry::Access::ViewOnly).await;

    let unchanged = request(&mut admin, "same", "devices.set_access", json!({"deviceId":"same-target","access":"view-only"})).await;
    assert_eq!(unchanged["ok"], true, "{unchanged}");
    // No wake for an unchanged access: the socket is neither revoked nor
    // asked to reconnect, through the token or the watchdog.
    target.read_for(Duration::from_millis(2_500)).await;
    let ping = request(&mut target, "same-ping", "ping", json!({})).await;
    assert_eq!(ping, json!({"id":"same-ping","ok":true,"payload":{}}));
}

/// Link `dir` to Troupe Connect with a live relay, as the relay daemon would.
fn link_connect_relay(dir: &std::path::Path, e2ee_only: bool) {
    crate::web::auth::connect_grant::ConnectConfigFile {
        linked: true,
        connect_url: "https://connect.usetroupe.dev".to_string(),
        host_link_token: Some("tchl_pairing_test".to_string()),
        e2ee_only,
        ..crate::web::auth::connect_grant::ConnectConfigFile::default()
    }
    .save(dir)
    .unwrap();
    crate::remote::connect_service::runtime_for_dir(dir)
        .relay_connected
        .store(true, std::sync::atomic::Ordering::Relaxed);
}

#[tokio::test(start_paused = true)]
async fn relay_only_host_pairs_over_the_connect_relay() {
    let dir = tempfile::tempdir().unwrap();
    let mut host = completing_host();
    host.state.connections = crate::web::connection_runtime::ConnectionRuntime::default()
        .with_remote_auth_dir(dir.path().to_path_buf());
    let mut host_local = ChannelPeer::open(&host);
    authenticate(&mut host_local).await;

    // #2840 finding 2: relay-only with no LAN listener or tunnel used to refuse.
    link_connect_relay(dir.path(), true);
    let created = request(&mut host_local, "relay-create", "pairing.create", json!({"access":"view-only"})).await;
    assert_eq!(created["ok"], true, "relay-only host refused pairing.create: {created}");
    let url = created["payload"]["url"].as_str().unwrap().to_string();
    assert!(url.starts_with("https://app.usetroupe.dev/pair#pair="), "{url}");
    assert!(url.contains("&relay=https%3A%2F%2Fconnect.usetroupe.dev"), "{url}");
    assert!(!url.split('#').next().unwrap().contains(pairing_code(&url)), "the code left the fragment: {url}");

    // Relay-only keeps pairing on the relay even when a direct route exists.
    attach_pairing_route(&host, dir.path());
    let again = request(&mut host_local, "relay-create-2", "pairing.create", json!({"access":"view-only"})).await;
    assert!(again["payload"]["url"].as_str().unwrap().starts_with("https://app.usetroupe.dev/pair#pair="), "{again}");

    // The relay forwards the decrypted channel to the local `/ws`: the code redeems like any other.
    let code = pairing_code(&url).to_string();
    let key = PairingClientKey::new();
    let mut enrollee = Peer::open(&host);
    let challenge = enrollee.wait_event("authChallenge").await;
    let enrolled = request(&mut enrollee, "enroll", "authenticate", key.payload(&challenge["payload"], &code)).await;
    assert_eq!(enrolled["ok"], true, "relay pairing code refused: {enrolled}");
    crate::remote::connect_service::runtime_for_dir(dir.path())
        .relay_connected
        .store(false, std::sync::atomic::Ordering::Relaxed);
}

#[tokio::test(start_paused = true)]
async fn linked_host_prefers_a_direct_route_and_falls_back_to_the_relay() {
    let dir = tempfile::tempdir().unwrap();
    let mut host = completing_host();
    host.state.connections = crate::web::connection_runtime::ConnectionRuntime::default()
        .with_remote_auth_dir(dir.path().to_path_buf());
    let mut host_local = ChannelPeer::open(&host);
    authenticate(&mut host_local).await;

    link_connect_relay(dir.path(), false);
    let fallback = request(&mut host_local, "fallback", "pairing.create", json!({"access":"view-only"})).await;
    assert!(fallback["payload"]["url"].as_str().unwrap().starts_with("https://app.usetroupe.dev/pair#pair="), "{fallback}");

    attach_pairing_route(&host, dir.path());
    let direct = request(&mut host_local, "direct", "pairing.create", json!({"access":"view-only"})).await;
    assert!(direct["payload"]["url"].as_str().unwrap().starts_with("https://pair.example/app/#pair="), "{direct}");

    crate::remote::connect_service::runtime_for_dir(dir.path())
        .relay_connected
        .store(false, std::sync::atomic::Ordering::Relaxed);
    let offline = tempfile::tempdir().unwrap();
    let mut unlinked = completing_host();
    unlinked.state.connections = crate::web::connection_runtime::ConnectionRuntime::default()
        .with_remote_auth_dir(offline.path().to_path_buf());
    let mut local = ChannelPeer::open(&unlinked);
    authenticate(&mut local).await;
    link_connect_relay(offline.path(), true);
    crate::remote::connect_service::runtime_for_dir(offline.path())
        .relay_connected
        .store(false, std::sync::atomic::Ordering::Relaxed);
    let refused = request(&mut local, "offline", "pairing.create", json!({"access":"view-only"})).await;
    assert_eq!(refused["err"]["code"], "PAIRING_UNAVAILABLE", "relay down must not mint a relay link: {refused}");
}

#[tokio::test(start_paused = true)]
async fn a_view_only_connect_device_asks_to_make_changes_and_the_owner_approves_it() {
    use crate::web::auth::registry::{Access, DeviceOrigin, DeviceRegistry};
    let dir = tempfile::tempdir().unwrap();
    let host = pairing_host(dir.path());
    let mut admin = Peer::open(&host);
    authenticate_signed(&mut admin, dir.path(), "changes-admin", "admin-credential", Access::FullControl).await;
    let mut paired = Peer::open(&host);
    authenticate_signed(&mut paired, dir.path(), "changes-paired", "paired-credential", Access::ViewOnly).await;
    let mut phone = Peer::open(&host);
    authenticate_signed(&mut phone, dir.path(), "changes-phone", "phone-credential", Access::ViewOnly).await;
    // The phone signed in through Troupe Connect.
    let mut registry = DeviceRegistry::load(dir.path()).unwrap();
    registry.devices.iter_mut().find(|d| d.id == "changes-phone").unwrap().origin = DeviceOrigin::Connect;
    registry.save(dir.path()).unwrap();
    let auth = crate::web::auth::principal::RemoteAuth::shared(dir.path().to_path_buf()).unwrap();
    auth.refresh().unwrap();

    // A paired view-only device keeps its own flow and cannot ask.
    let refused = request(&mut paired, "paired-ask", "devices.request_changes", json!({})).await;
    assert_eq!(refused["err"]["code"], "DEVICE_CHANGES_NOT_ALLOWED", "{refused}");

    // A view-only Connect device may ask; it is not a device manager.
    let asked = request(&mut phone, "phone-ask", "devices.request_changes", json!({})).await;
    assert_eq!(asked["ok"], true, "{asked}");
    assert_eq!(asked["payload"]["deviceId"], "changes-phone");
    let code = asked["payload"]["approvalCode"].as_str().unwrap().to_string();
    assert_eq!(code.len(), 6);
    // This computer hears the request with the same code.
    let event = admin.wait_event("device.paired").await;
    assert_eq!(event["payload"]["device"]["id"], "changes-phone");
    assert_eq!(event["payload"]["device"]["changesRequested"], true);
    assert_eq!(event["payload"]["approvalCode"], code.as_str());
    // Asking again (a reconnect or a reload) hands back the same code and
    // tells this computer nothing new.
    let again = request(&mut phone, "phone-ask-again", "devices.request_changes", json!({})).await;
    assert_eq!(again["payload"]["approvalCode"], code.as_str(), "{again}");
    admin.read_for(Duration::from_millis(200)).await;
    let notices = admin.events_of("device.paired").into_iter().filter(|e| e["payload"]["device"]["id"] == "changes-phone").count();
    assert_eq!(notices, 1, "a renewal must not re-announce the request");
    let listed = request(&mut admin, "list", "devices.list", json!({})).await;
    let row = listed["payload"].as_array().unwrap().iter().find(|d| d["id"] == "changes-phone").unwrap().clone();
    assert_eq!(row["changesRequested"], true, "{row}");
    assert_eq!(row["access"], "view-only");

    let approved = request(
        &mut admin,
        "approve",
        "devices.approve",
        json!({"deviceId":"changes-phone","approvalCode":code,"access":"full-control"}),
    )
    .await;
    assert_eq!(approved["ok"], true, "{approved}");
    assert_eq!(approved["payload"]["access"], "full-control");
    assert!(approved["payload"].get("changesRequested").is_none(), "{approved}");
    phone.read_for(Duration::from_millis(1_100)).await;
    assert_eq!(phone.wait_close().await, Some((1012, "DEVICE_ACCESS_CHANGED".to_string())));
    assert_eq!(auth.device("changes-phone").unwrap().access, Access::FullControl);
}
