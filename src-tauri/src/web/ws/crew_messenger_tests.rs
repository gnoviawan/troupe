#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The page "Your phone" over the socket: what it is told, and that the key and
//! the code are told nowhere else.

use super::*;
use crate::crew::messenger::store::{MessengerStore, DB_FILE_NAME};
use crate::crew::messenger::test_host::{until, TestHost};
use crate::crew::messenger::test_install;
use crate::crew::messenger::test_server::{StandIn, KEY};
use crate::web::host_policy::RemotePolicy;
use crate::web::log_capture::{capture_tracing, logged_lines};
use crate::web::ws::tests::{route, test_env, test_outbound};
use crate::web::ws::OutboundReceiver;

/// A socket of the host that `relay` belongs to.
fn socket(relay: &Arc<WsRelaySink>) -> (HandlerEnv, OutboundReceiver) {
    crate::crew::installed_for_test();
    let acp = Arc::new(AcpManager::new(vec![relay.clone()]));
    let (tx, rx) = test_outbound();
    let subs = Arc::new(Subscriptions::default());
    let env = test_env(&acp, relay, &Arc::new(ProjectRegistry::new()), &tx, &subs);
    (env, rx)
}

async fn send(env: &HandlerEnv, kind: &str, payload: Value) -> WsReply {
    let frame = json!({ "id": "r", "type": kind, "payload": payload });
    route(&frame.to_string(), env).await
}

async fn code_of(env: &HandlerEnv, kind: &str, payload: Value) -> String {
    let reply = send(env, kind, payload).await;
    reply.err.expect("a refusal").code
}

fn watch() -> Value {
    json!({ "watch": "crew", "scope": "messenger" })
}

/// The one line that holds the feature back.
#[tokio::test]
async fn as_long_as_it_is_not_offered_every_request_says_so() {
    let (env, _out) = socket(&Arc::new(WsRelaySink::new()));
    let connect = json!({ "kind": "telegram", "key": KEY });
    for (kind, payload) in [
        ("crew_messenger_connect", connect),
        ("crew_messenger_set", json!({ "tells": true })),
        ("crew_messenger_disconnect", json!({})),
        ("watch", watch()),
    ] {
        assert_eq!(code_of(&env, kind, payload).await, "unsupported", "{kind}");
    }
}

#[tokio::test]
async fn the_page_connects_sets_and_ends_it() {
    let telegram = StandIn::start().await;
    let host = TestHost::new(&telegram);
    let _installed = test_install::install(Arc::clone(&host.messenger));
    let (env, _out) = socket(&host.relay);

    let connect = json!({ "kind": "telegram", "key": KEY });
    let reply = send(&env, "crew_messenger_connect", connect).await;
    let payload = reply.payload.unwrap();
    assert_eq!(payload["messenger"]["state"], "hello");
    assert_eq!(payload["messenger"]["kind"], "telegram");
    let contact = json!({ "name": "Kopi crew", "username": "kopi_crew_bot" });
    assert_eq!(payload["messenger"]["contact"], contact);
    let typed = payload["code"]["typed"].as_str().unwrap();
    telegram.writes(&format!("/start {typed}"));
    until(|| host.messenger.view().unwrap().person.is_some()).await;

    let again = send(
        &env,
        "crew_messenger_connect",
        json!({ "kind": "telegram" }),
    )
    .await;
    assert!(again.payload.unwrap()["code"].is_null());
    let quiet = send(&env, "crew_messenger_set", json!({ "tells": false })).await;
    assert_eq!(quiet.payload.unwrap()["messenger"]["tells"], false);
    let ended = send(&env, "crew_messenger_disconnect", json!({})).await;
    let ended = ended.payload.unwrap();
    assert_eq!(ended["messenger"]["state"], "none");
    assert_eq!((ended.get("keyLeft"), ended.get("goesOn")), (None, None));
}

#[tokio::test]
async fn each_refusal_has_its_code() {
    let mut telegram = StandIn::start().await;
    let host = TestHost::new(&telegram);
    let installed = test_install::install(Arc::clone(&host.messenger));
    let (env, _out) = socket(&host.relay);
    let connect = |key: &str| json!({ "kind": "telegram", "key": key });
    const CONNECT: &str = "crew_messenger_connect";

    for payload in [
        connect("123456789:AAF"),
        json!({ "kind": "pigeon", "key": KEY }),
        json!({ "key": KEY }),
        json!({ "kind": "telegram", "key": [KEY] }),
    ] {
        let refused = send(&env, CONNECT, payload).await.err.unwrap();
        assert_eq!(refused.code, "VALIDATION_ERROR");
        assert!(!refused.message.contains("not-a-real-key"));
    }
    let without = json!({ "kind": "telegram" });
    let code = code_of(&env, CONNECT, without).await;
    assert_eq!(code, "CREW_MESSENGER_NOT_CONNECTED");
    let code = code_of(&env, "crew_messenger_set", json!({ "tells": true })).await;
    assert_eq!(code, "CREW_MESSENGER_NOT_CONNECTED");
    let other = connect("987654321:not-a-real-key-not-a-real-key-yyy");
    let code = code_of(&env, CONNECT, other).await;
    assert_eq!(code, "CREW_MESSENGER_KEY_REFUSED");
    telegram.has_webhook("https://example.com/hook");
    let code = code_of(&env, CONNECT, connect(KEY)).await;
    assert_eq!(code, "CREW_MESSENGER_IN_USE");
    telegram.stop().await;
    let code = code_of(&env, CONNECT, connect(KEY)).await;
    assert_eq!(code, "CREW_MESSENGER_NO_LINE");
    drop(installed);

    for (policy, expected) in [
        (RemotePolicy::Off, "REMOTE_POLICY_OFF"),
        (RemotePolicy::ViewOnly, "REMOTE_POLICY_VIEW_ONLY"),
    ] {
        let host = TestHost::with(&telegram, policy);
        let _installed = test_install::install(Arc::clone(&host.messenger));
        let code = code_of(&env, CONNECT, connect(KEY)).await;
        assert_eq!(code, expected);
    }
}

#[tokio::test]
async fn records_that_cannot_be_read_are_told_and_not_shown_as_nothing() {
    let telegram = StandIn::start().await;
    let host = TestHost::new(&telegram);
    drop(MessengerStore::open(host.dir.path()).unwrap());
    let file = host.dir.path().join(DB_FILE_NAME);
    let db = rusqlite::Connection::open(file).unwrap();
    db.pragma_update(None, "user_version", 99).unwrap();
    let host = host
        .starts_again(&telegram, RemotePolicy::Unrestricted)
        .await;
    let _installed = test_install::install(Arc::clone(&host.messenger));
    let (env, _out) = socket(&host.relay);
    for (kind, payload) in [("watch", watch()), ("crew_messenger_disconnect", json!({}))] {
        let code = code_of(&env, kind, payload).await;
        assert_eq!(code, "CREW_MESSENGER_UNAVAILABLE", "{kind}");
    }
}

/// View-only devices watch too, so the code would let them connect a phone of
/// their own.
#[tokio::test]
async fn neither_the_key_nor_the_code_is_told_to_anybody_else() {
    let _ = logged_lines();
    let telegram = StandIn::start().await;
    let host = TestHost::new(&telegram);
    let _installed = test_install::install(Arc::clone(&host.messenger));
    let (env, mut out) = socket(&host.relay);
    let all = async {
        let watched = send(&env, "watch", watch()).await;
        assert!(watched.ok);
        let connect = json!({ "kind": "telegram", "key": KEY });
        let connected = send(&env, "crew_messenger_connect", connect).await;
        let payload = connected.payload.unwrap();
        assert!(!payload.to_string().contains("not-a-real-key"));
        let typed = payload["code"]["typed"].as_str().unwrap().to_string();
        telegram.writes(&format!("/start {typed}"));
        until(|| host.messenger.view().unwrap().person.is_some()).await;
        telegram.writes("Mia, the safe is behind the roaster");
        host.has_read(&telegram).await;
        let ended = send(&env, "crew_messenger_disconnect", json!({})).await;
        assert!(ended.ok);
        typed
    };
    let (typed, traced) = capture_tracing(all).await;

    let mut states = Vec::new();
    while let Ok(Outbound::Watch(frame)) = out.try_recv() {
        let value = frame.state_value().or(frame.delta_value()).unwrap();
        states.push(value["messenger"]["state"].as_str().unwrap().to_string());
        let shown = value.to_string();
        assert!(!shown.contains("not-a-real-key") && !shown.contains(&typed));
    }
    assert_eq!(states, ["none", "hello", "on", "none"]);

    let logged = logged_lines().join("\n") + &traced;
    for secret in ["not-a-real-key", &typed, "behind the roaster", "dina_kopi"] {
        assert!(!logged.contains(secret), "{secret} is in the log");
    }
}
