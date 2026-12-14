//! Signed and legacy `/ws` authenticate both honor `hostLocalToken`, and only
//! on a direct desktop channel. A remote or proxied peer that presents the
//! credential stays a normal client.

use std::sync::Arc;

use serde_json::json;
use tokio_util::sync::CancellationToken;

use super::relay::OutboundReceiver;
use super::tests::{test_env, test_outbound, test_policy};
use super::*;

const BEARER: &str = "legacy-token";
const CREDENTIAL: &str = "host-local-credential";

struct Auth {
    reply: WsReply,
    access: ConnectionAccess,
    watch_code: String,
    /// `get_auth_status` answer: `ok` for a signed device, otherwise the error code.
    status_code: String,
    signed_device: bool,
}

async fn authenticate(
    peer: [u8; 4],
    proxied: bool,
    shared_live: bool,
    policy: crate::web::host_policy::RemotePolicy,
    payload: Value,
    challenge: Option<crate::web::auth::challenge::Challenge>,
) -> Auth {
    let relay = Arc::new(WsRelaySink::new());
    let acp = Arc::new(AcpManager::new(vec![]));
    let registry = Arc::new(ProjectRegistry::new());
    let (tx, mut rx) = test_outbound();
    let subscriptions = Arc::new(Subscriptions::default());
    let mut caps = test_policy(peer, true, shared_live);
    caps.token_gated = true;
    caps.proxied = proxied;
    caps.remote_policy = policy;
    let mut conn = ConnState::new(ConnectionAccess::new(caps), Arc::clone(&subscriptions));
    if let Some(challenge) = challenge {
        conn.set_challenge(challenge);
    }
    let gate = Arc::new(crate::web::auth::WebAuth::new(
        crate::web::auth::WebAuthToken::new(BEARER).unwrap(),
    ));
    gate.set_host_local_credential(crate::web::auth::WebAuthToken::new(CREDENTIAL).unwrap());
    let env = HandlerEnv {
        web_auth: Some(gate),
        identity: Arc::clone(&conn.identity),
        ..test_env(&acp, &relay, &registry, &tx, &subscriptions)
    };
    let exec = KeyedExecutor::new(CancellationToken::new());
    let frame = json!({"id":"auth","type":"authenticate","payload":payload}).to_string();
    assert!(dispatch_connection_text(&frame, &mut conn, &env, &exec).await);
    let reply = next_reply(&mut rx, "auth").await;
    let status = json!({"id":"status","type":"get_auth_status","payload":{}}).to_string();
    assert!(dispatch_connection_text(&status, &mut conn, &env, &exec).await);
    let status = next_reply(&mut rx, "status").await;
    let status_code = if status.ok {
        "ok".to_string()
    } else {
        status.err.map(|err| err.code).unwrap_or_default()
    };
    let signed_device = conn.principal.as_ref().is_some_and(|principal| principal.signed_device().is_some());
    let watch =
        json!({"id":"watch","type":"watch","payload":{"watch":"ssh","scope":""}}).to_string();
    assert!(dispatch_connection_text(&watch, &mut conn, &env, &exec).await);
    let watch = next_reply(&mut rx, "watch").await;
    let watch_code = watch
        .err
        .as_ref()
        .map(|err| err.code.clone())
        .unwrap_or_else(|| "ok".into());
    Auth {
        reply,
        access: conn.access,
        watch_code,
        status_code,
        signed_device,
    }
}

async fn next_reply(rx: &mut OutboundReceiver, id: &str) -> WsReply {
    loop {
        match rx.recv().await {
            Some(Outbound::Reply(reply)) if reply.id == id => return reply,
            Some(_) => {}
            None => panic!("outbound closed before {id}"),
        }
    }
}

async fn signed(
    peer: [u8; 4],
    proxied: bool,
    shared_live: bool,
    policy: crate::web::host_policy::RemotePolicy,
    host_local: Option<&str>,
) -> Auth {
    let dir = tempfile::tempdir().unwrap();
    let challenge = crate::web::auth::challenge::Challenge::new(dir.path().to_path_buf(), "ws")
        .unwrap()
        .with_policy_for_test(policy);
    let key = crate::web::auth::challenge::TestClientKey::new();
    let mut payload = key.payload(&challenge.payload(), "token", BEARER, None);
    if let Some(token) = host_local {
        payload["hostLocalToken"] = json!(token);
    }
    authenticate(peer, proxied, shared_live, policy, payload, Some(challenge)).await
}

fn legacy_payload(host_local: Option<&str>) -> Value {
    let mut payload = json!({
        "protocolVersion": WS_PROTOCOL_VERSION,
        "deviceId": "desk",
        "clientInstanceId": "tab",
        "token": BEARER,
    });
    if let Some(token) = host_local {
        payload["hostLocalToken"] = json!(token);
    }
    payload
}

#[tokio::test]
async fn signed_and_legacy_paths_grant_host_local_only_to_a_direct_desktop_peer() {
    let view_only = crate::web::host_policy::RemotePolicy::ViewOnly;
    let open = crate::web::host_policy::RemotePolicy::Unrestricted;

    let signed_desktop = signed([127, 0, 0, 1], false, false, view_only, Some(CREDENTIAL)).await;
    assert!(signed_desktop.reply.ok, "{:?}", signed_desktop.reply);
    assert!(signed_desktop.access.capabilities().host_local);
    assert!(signed_desktop.access.capabilities().write);
    assert_eq!(
        signed_desktop.reply.payload.as_ref().unwrap()["capabilities"]["hostLocal"],
        true
    );
    assert_ne!(
        signed_desktop.watch_code, "forbidden",
        "the SSH watch is admitted"
    );
    assert!(signed_desktop.signed_device, "host-local does not replace the device principal");
    assert_eq!(signed_desktop.status_code, "ok", "a signed host-local socket can still read its approval");

    let signed_wrong = signed([127, 0, 0, 1], false, false, view_only, Some("guess")).await;
    assert!(signed_wrong.reply.ok, "{:?}", signed_wrong.reply);
    assert!(!signed_wrong.access.capabilities().host_local);
    assert!(!signed_wrong.access.capabilities().write);
    assert_eq!(signed_wrong.watch_code, "forbidden");

    let signed_remote = signed([192, 168, 1, 50], false, false, open, Some(CREDENTIAL)).await;
    assert!(signed_remote.reply.ok, "{:?}", signed_remote.reply);
    assert!(
        !signed_remote.access.capabilities().host_local,
        "a remote origin that presents the token is not host-local"
    );
    assert_eq!(signed_remote.watch_code, "forbidden");

    let signed_proxy = signed([0, 0, 0, 0], true, false, open, Some(CREDENTIAL)).await;
    assert!(signed_proxy.reply.ok, "{:?}", signed_proxy.reply);
    assert!(!signed_proxy.access.capabilities().host_local);
    assert_eq!(signed_proxy.watch_code, "forbidden");

    let signed_shared = signed([127, 0, 0, 1], false, true, open, Some(CREDENTIAL)).await;
    assert!(signed_shared.reply.ok, "{:?}", signed_shared.reply);
    assert!(!signed_shared.access.capabilities().host_local);

    let legacy_desktop = authenticate(
        [127, 0, 0, 1],
        false,
        false,
        view_only,
        legacy_payload(Some(CREDENTIAL)),
        None,
    )
    .await;
    assert!(legacy_desktop.reply.ok, "{:?}", legacy_desktop.reply);
    assert!(legacy_desktop.access.capabilities().host_local);
    assert!(legacy_desktop.access.capabilities().write);
    assert!(!legacy_desktop.signed_device);
    assert_eq!(legacy_desktop.status_code, "AUTH_NOT_A_DEVICE");
    assert_ne!(legacy_desktop.watch_code, "forbidden");

    let legacy_remote = authenticate(
        [192, 168, 1, 50],
        false,
        false,
        open,
        legacy_payload(Some(CREDENTIAL)),
        None,
    )
    .await;
    assert!(legacy_remote.reply.ok, "{:?}", legacy_remote.reply);
    assert!(!legacy_remote.access.capabilities().host_local);
    assert_eq!(legacy_remote.watch_code, "forbidden");
}

/// A challenge whose registry already holds a revoked compat row for `desk`,
/// the legacy payload's device id: what the Rune desktop app meets after its
/// own "Legacy device" row is revoked in Remote access.
fn revoked_desk(dir: &std::path::Path) -> crate::web::auth::challenge::Challenge {
    let open = crate::web::host_policy::RemotePolicy::Unrestricted;
    let challenge = crate::web::auth::challenge::Challenge::new(dir.to_path_buf(), "ws")
        .unwrap()
        .with_policy_for_test(open);
    let auth = challenge.remote_auth();
    auth.enroll_compat_device("desk", crate::web::auth::registry::Access::FullControl, 1, open)
        .unwrap();
    auth.revoke("desk").unwrap();
    challenge
}

#[tokio::test]
async fn a_revoked_compat_row_does_not_lock_out_the_direct_desktop() {
    let open = crate::web::host_policy::RemotePolicy::Unrestricted;
    let dir = tempfile::tempdir().unwrap();

    let desktop = authenticate(
        [127, 0, 0, 1],
        false,
        false,
        open,
        legacy_payload(Some(CREDENTIAL)),
        Some(revoked_desk(dir.path())),
    )
    .await;
    assert!(desktop.reply.ok, "the desktop app was locked out: {:?}", desktop.reply);
    assert!(desktop.access.capabilities().host_local);
    let registry = crate::web::auth::registry::DeviceRegistry::load(dir.path()).unwrap();
    assert!(
        registry.devices.iter().all(|device| device.id != "desk" || device.revoked),
        "the desktop's revoked row came back"
    );

    for (label, peer, host_local) in [
        ("loopback without the credential", [127, 0, 0, 1], None),
        ("remote with the credential", [192, 168, 1, 50], Some(CREDENTIAL)),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let refused = authenticate(
            peer,
            false,
            false,
            open,
            legacy_payload(host_local),
            Some(revoked_desk(dir.path())),
        )
        .await;
        assert!(!refused.reply.ok, "{label}: revocation no longer applies");
        assert_eq!(refused.reply.err.unwrap().code, "unauthorized", "{label}");
    }
}
