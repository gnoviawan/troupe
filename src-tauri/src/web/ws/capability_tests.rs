#![allow(clippy::unwrap_used, clippy::expect_used)]
//! View-only matrix, answer-by-ticket from an unsubscribed socket, and device
//! presence on `/ws` — exercised through `handle_request` and through a real
//! socket against the production router seam (`ws_upgrade`).

use super::tests::{
    auth_frame, handle_sync_with_access, test_access, test_env, test_outbound, test_policy,
    ws_read_frame, ws_test_app_state, ws_write_frame,
};
use super::*;
use std::time::Duration;
use tokio_util::sync::CancellationToken;

const MUTATIONS: &[&str] = &[
    "spawn_agent",
    "kill_agent",
    "create_session",
    "load_session",
    "resume_session",
    "close_session",
    "dispose_ephemeral_session",
    "promote_session",
    "register_discovered_session",
    "import_agent_session",
    "fork_session",
    "delete_session",
    "send_prompt",
    "cancel_prompt",
    "set_mode",
    "set_model",
    "set_config_option",
    "respond_permission",
    "answer_question",
    "add_project",
    "update_project",
    "remove_project",
    "set_default_project",
    "subagent_settings_set",
    "set_catalog_opt_in",
    "install_acp_agent",
    "authenticate_agent",
    "cancel_agent_auth",
    "logout_agent",
    "delete_agent_session",
    "respond_elicitation",
    "acp_deliver_auth_redirect",
    "record_agent_switch",
    "crew_member_upsert",
    "crew_member_memory_add",
    "crew_member_memory_everywhere",
    "crew_member_memory_remove",
    "crew_member_memory_tidy",
    "crew_remembered_set",
    "crew_member_let_go",
    "crew_picture_add",
    "crew_folder_add",
    "crew_folder_remove",
    "crew_projects_set",
    "crew_skill_write",
    "crew_skill_set",
    "crew_skill_answer",
    "crew_skill_undo",
    "crew_skill_file",
    "crew_skill_give",
    "crew_skill_delete",
    "crew_address_forget",
    "crew_member_open_chat",
    "crew_group_file",
    "crew_group_send",
    "crew_message_take_back",
    "crew_turn_stop",
    "crew_turn_retry",
    "crew_turn_continue",
    "crew_work_answer",
    "crew_messenger_connect",
    "crew_messenger_set",
    "crew_messenger_disconnect",
];

/// A view-only peer on the `/ws` carrier: non-loopback, no opt-in.
fn view_only_access() -> ConnectionAccess {
    ConnectionAccess::granted(test_policy([192, 168, 1, 50], false, false))
}

fn frame(id: &str, type_: &str, payload: Value) -> String {
    json!({ "id": id, "type": type_, "payload": payload }).to_string()
}

fn code(reply: &WsReply) -> String {
    reply.err.as_ref().map(|e| e.code.clone()).unwrap_or_default()
}

#[test]
fn view_only_connection_is_refused_every_mutation_with_forbidden() {
    let mut access = view_only_access();
    for type_ in MUTATIONS {
        let mut authed = true;
        let reply = handle_sync_with_access(
            &frame("m", type_, json!({})),
            &mut authed,
            &mut Some(ClientIdentity {
                device_id: "phone".into(),
                client_instance_id: "tab".into(),
            }),
            &mut access,
            None,
        );
        assert!(!reply.ok, "{type_} must not run for a view-only connection");
        assert_eq!(code(&reply), "forbidden", "{type_}");
    }
}

#[test]
fn view_only_connection_keeps_reads_ping_and_subscribe() {
    let mut access = view_only_access();
    for (type_, payload) in [
        ("ping", json!({})),
        ("list_agents", json!({})),
        ("list_sessions", json!({ "agentId": "a1" })),
        ("list_persisted_sessions", json!({})),
        ("crew_turn_steps", json!({ "turnId": "missing" })),
        ("crew_group_messages", json!({ "groupId": "launch" })),
        ("crew_group_mark_read", json!({ "groupId": "launch", "rev": 1 })),
        ("crew_handoffs", json!({})),
        ("crew_addresses", json!({})),
        ("crew_picture_get", json!({ "picture": "missing" })),
        ("crew_skill_get", json!({ "memberId": "ana", "skillId": "missing" })),
        ("watch", json!({ "watch": "crew", "scope": "group:launch" })),
        ("store_read", json!({ "key": "settings/theme" })),
        ("subscribe", json!({ "sessionId": "missing" })),
        ("watch", json!({ "watch": "fs", "scope": "missing" })),
        ("unwatch", json!({ "watch": "fs", "scope": "missing" })),
    ] {
        let mut authed = true;
        let reply = handle_sync_with_access(
            &frame("r", type_, payload),
            &mut authed,
            &mut None,
            &mut access,
            None,
        );
        assert_ne!(code(&reply), "forbidden", "{type_} is a view-level request");
    }
}

#[test]
fn view_only_store_writes_only_under_the_device_prefix() {
    let mut access = view_only_access();
    let mut identity = Some(ClientIdentity {
        device_id: "phone".into(),
        client_instance_id: "tab".into(),
    });
    let run = |type_: &str, payload: Value, access: &mut ConnectionAccess, identity: &mut Option<ClientIdentity>| {
        let mut authed = true;
        handle_sync_with_access(&frame("s", type_, payload), &mut authed, identity, access, None)
    };
    // Own namespace: passes the capability gate (the harness has no store, so
    // the handler then answers STORE_UNAVAILABLE — anything but `forbidden`).
    for type_ in ["store_write", "store_delete"] {
        let own = run(type_, json!({ "key": "device/phone/layout", "value": 1 }), &mut access, &mut identity);
        assert_ne!(code(&own), "forbidden", "{type_} on the own device prefix");
        // `shared/lww/acp/mcp-servers` defines the stdio commands the host
        // spawns (F-004): a view-only peer may never write it.
        for key in [
            "settings/theme",
            "device/tablet/layout",
            "device/phone",
            crate::web::mcp_registry::STORE_KEY,
        ] {
            let other = run(type_, json!({ "key": key, "value": 1 }), &mut access, &mut identity);
            assert_eq!(code(&other), "forbidden", "{type_} on `{key}`");
        }
    }
}

#[test]
fn write_capable_connection_is_not_refused() {
    let mut access = test_access();
    for type_ in MUTATIONS {
        let mut authed = true;
        let reply = handle_sync_with_access(
            &frame("m", type_, json!({})),
            &mut authed,
            &mut None,
            &mut access,
            None,
        );
        assert_ne!(code(&reply), "forbidden", "{type_} on a loopback standalone peer");
    }
}

#[test]
fn authenticate_resolves_capabilities_once_from_peer_and_deployment_flags() {
    let cases = [
        // (peer, allow_remote_writes, shared_live_writes_denied, may_write)
        ([127, 0, 0, 1], false, false, true),
        ([192, 168, 1, 50], false, false, false),
        ([192, 168, 1, 50], true, false, true),
        ([127, 0, 0, 1], false, true, false),
        ([192, 168, 1, 50], true, true, false),
    ];
    for (peer, allow, denied, may_write) in cases {
        let mut access = ConnectionAccess::new(test_policy(peer, allow, denied));
        assert!(!access.capabilities().write, "nothing is granted before authenticate");
        let mut authed = false;
        let mut identity = None;
        let reply = handle_sync_with_access(
            &auth_frame("a", None),
            &mut authed,
            &mut identity,
            &mut access,
            None,
        );
        assert!(reply.ok);
        assert_eq!(access.capabilities().write, may_write, "peer={peer:?} allow={allow} denied={denied}");
        let create = handle_sync_with_access(
            &frame("c", "create_session", json!({})),
            &mut authed,
            &mut identity,
            &mut access,
            None,
        );
        assert_eq!(code(&create) == "forbidden", !may_write);
    }
}

async fn signed_authentication_with_policy(
    remote_policy: crate::web::host_policy::RemotePolicy,
) -> (WsReply, ConnectionAccess) {
    let dir = tempfile::tempdir().unwrap();
    let challenge = crate::web::auth::challenge::Challenge::new(dir.path().to_path_buf(), "ws")
        .unwrap();
    let challenge_payload = challenge.payload();
    let (payload, expected) =
        crate::web::auth::challenge::signed_test_payload(dir.path(), &challenge_payload);
    assert_eq!(expected["device"]["access"], json!("full-control"));

    let relay = Arc::new(WsRelaySink::new());
    let acp = Arc::new(AcpManager::new(vec![]));
    let registry = Arc::new(ProjectRegistry::new());
    let (tx, mut rx) = test_outbound();
    let subscriptions = Arc::new(Subscriptions::default());
    let mut policy = test_policy([192, 168, 1, 50], true, false);
    policy.token_gated = true;
    policy.remote_policy = remote_policy;
    let mut conn = ConnState::new(
        ConnectionAccess::new(policy),
        Arc::clone(&subscriptions),
    );
    conn.set_challenge(challenge);
    let gate = Arc::new(crate::web::auth::WebAuth::new(
        crate::web::auth::WebAuthToken::new("legacy-token").unwrap(),
    ));
    let env = HandlerEnv {
        web_auth: Some(gate),
        identity: Arc::clone(&conn.identity),
        ..test_env(&acp, &relay, &registry, &tx, &subscriptions)
    };
    let exec = KeyedExecutor::new(CancellationToken::new());
    let frame = json!({"id":"signed","type":"authenticate","payload":payload}).to_string();
    assert!(dispatch_connection_text(&frame, &mut conn, &env, &exec).await);
    let Some(Outbound::Reply(reply)) = rx.recv().await else {
        panic!("expected a reply frame");
    };
    (reply, conn.access)
}

async fn legacy_token_authentication(
    dir: &std::path::Path,
    key: &crate::web::auth::challenge::TestClientKey,
    peer: [u8; 4],
    allow_remote_writes: bool,
    shared_live_writes_denied: bool,
    remote_policy: crate::web::host_policy::RemotePolicy,
) -> (WsReply, ConnectionAccess) {
    let challenge = crate::web::auth::challenge::Challenge::new(dir.to_path_buf(), "ws")
        .unwrap()
        .with_policy_for_test(remote_policy);
    let challenge_payload = challenge.payload();
    let payload = key.payload(&challenge_payload, "token", "legacy-token", None);

    let relay = Arc::new(WsRelaySink::new());
    let acp = Arc::new(AcpManager::new(vec![]));
    let registry = Arc::new(ProjectRegistry::new());
    let (tx, mut rx) = test_outbound();
    let subscriptions = Arc::new(Subscriptions::default());
    let mut policy = test_policy(peer, allow_remote_writes, shared_live_writes_denied);
    policy.token_gated = true;
    policy.remote_policy = remote_policy;
    let mut conn = ConnState::new(ConnectionAccess::new(policy), Arc::clone(&subscriptions));
    conn.set_challenge(challenge);
    let gate = Arc::new(crate::web::auth::WebAuth::new(
        crate::web::auth::WebAuthToken::new("legacy-token").unwrap(),
    ));
    let env = HandlerEnv {
        web_auth: Some(gate),
        identity: Arc::clone(&conn.identity),
        ..test_env(&acp, &relay, &registry, &tx, &subscriptions)
    };
    let exec = KeyedExecutor::new(CancellationToken::new());
    let frame = json!({"id":"legacy-token","type":"authenticate","payload":payload}).to_string();
    assert!(dispatch_connection_text(&frame, &mut conn, &env, &exec).await);
    let Some(Outbound::Reply(reply)) = rx.recv().await else {
        panic!("expected a reply frame");
    };
    (reply, conn.access)
}

async fn compat_token_authentication(
    dir: &std::path::Path,
    device_id: &str,
    peer: [u8; 4],
    allow_remote_writes: bool,
    shared_live_writes_denied: bool,
    remote_policy: crate::web::host_policy::RemotePolicy,
) -> (WsReply, ConnectionAccess) {
    let challenge = crate::web::auth::challenge::Challenge::new(dir.to_path_buf(), "ws")
        .unwrap()
        .with_policy_for_test(remote_policy);
    let relay = Arc::new(WsRelaySink::new());
    let acp = Arc::new(AcpManager::new(vec![]));
    let registry = Arc::new(ProjectRegistry::new());
    let (tx, mut rx) = test_outbound();
    let subscriptions = Arc::new(Subscriptions::default());
    let mut policy = test_policy(peer, allow_remote_writes, shared_live_writes_denied);
    policy.token_gated = true;
    policy.remote_policy = remote_policy;
    let mut conn = ConnState::new(ConnectionAccess::new(policy), Arc::clone(&subscriptions));
    conn.set_challenge(challenge);
    let gate = Arc::new(crate::web::auth::WebAuth::new(
        crate::web::auth::WebAuthToken::new("legacy-token").unwrap(),
    ));
    let env = HandlerEnv {
        web_auth: Some(gate),
        identity: Arc::clone(&conn.identity),
        ..test_env(&acp, &relay, &registry, &tx, &subscriptions)
    };
    let exec = KeyedExecutor::new(CancellationToken::new());
    let payload = json!({
        "protocolVersion": WS_PROTOCOL_VERSION,
        "deviceId": device_id,
        "clientInstanceId": "compat-tab",
        "token": "legacy-token",
    });
    let frame = json!({"id":"compat-token","type":"authenticate","payload":payload}).to_string();
    assert!(dispatch_connection_text(&frame, &mut conn, &env, &exec).await);
    let Some(Outbound::Reply(reply)) = rx.recv().await else {
        panic!("expected a reply frame");
    };
    (reply, conn.access)
}

async fn ws_compat_enrolled_access(
    peer: [u8; 4],
    allow_remote_writes: bool,
    shared_live_writes_denied: bool,
) -> crate::web::auth::registry::Access {
    let dir = tempfile::tempdir().unwrap();
    let (reply, _) = compat_token_authentication(
        dir.path(),
        "compat-device",
        peer,
        allow_remote_writes,
        shared_live_writes_denied,
        crate::web::host_policy::RemotePolicy::Unrestricted,
    )
    .await;
    assert!(reply.ok, "{reply:?}");
    let registry = crate::web::auth::registry::DeviceRegistry::load(dir.path()).unwrap();
    assert_eq!(registry.devices.len(), 1);
    assert_eq!(registry.devices[0].origin, crate::web::auth::registry::DeviceOrigin::Compat);
    registry.devices[0].access.clone()
}

async fn legacy_token_authentication_with_policy(
    remote_policy: crate::web::host_policy::RemotePolicy,
) -> (WsReply, ConnectionAccess, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let key = crate::web::auth::challenge::TestClientKey::new();
    let (reply, access) = legacy_token_authentication(
        dir.path(),
        &key,
        [192, 168, 1, 50],
        true,
        false,
        remote_policy,
    )
    .await;
    (reply, access, dir)
}

async fn ws_legacy_enrolled_access(
    peer: [u8; 4],
    allow_remote_writes: bool,
    shared_live_writes_denied: bool,
) -> crate::web::auth::registry::Access {
    let dir = tempfile::tempdir().unwrap();
    let key = crate::web::auth::challenge::TestClientKey::new();
    let (reply, _) = legacy_token_authentication(
        dir.path(),
        &key,
        peer,
        allow_remote_writes,
        shared_live_writes_denied,
        crate::web::host_policy::RemotePolicy::Unrestricted,
    )
    .await;
    assert!(reply.ok, "{reply:?}");
    let registry = crate::web::auth::registry::DeviceRegistry::load(dir.path()).unwrap();
    assert_eq!(registry.devices.len(), 1);
    registry.devices[0].access.clone()
}

#[tokio::test]
async fn legacy_token_enrollment_off_policy_refuses_a_remote_ws_origin() {
    let (reply, access, dir) =
        legacy_token_authentication_with_policy(crate::web::host_policy::RemotePolicy::Off).await;
    assert!(!reply.ok);
    let err = reply.err.expect("off refusal");
    assert_eq!(err.code, "REMOTE_POLICY_OFF");
    assert_eq!(err.message, crate::web::host_policy::ADMIN_OFF_MESSAGE);
    assert!(!access.capabilities().write);
    let registry = crate::web::auth::registry::DeviceRegistry::load(dir.path()).unwrap();
    assert!(registry.devices.is_empty(), "off policy still enrolled a device");
}

#[tokio::test]
async fn legacy_token_enrollment_view_only_policy_caps_the_device_access() {
    let (reply, access, dir) =
        legacy_token_authentication_with_policy(crate::web::host_policy::RemotePolicy::ViewOnly).await;
    assert!(reply.ok, "{reply:?}");
    let payload = reply.payload.as_ref().expect("legacy enrollment payload");
    assert_eq!(payload["device"]["access"], json!("view-only"));
    assert_eq!(payload["capabilities"]["write"], json!(false));
    assert!(!access.capabilities().write);
    let registry = crate::web::auth::registry::DeviceRegistry::load(dir.path()).unwrap();
    assert_eq!(registry.devices.len(), 1);
    assert_eq!(registry.devices[0].access, crate::web::auth::registry::Access::ViewOnly);
    assert_eq!(registry.devices[0].origin, crate::web::auth::registry::DeviceOrigin::LegacyEnrolled);
}

#[tokio::test]
async fn legacy_token_enrollment_matches_the_write_predicate_on_ws() {
    use crate::web::auth::registry::Access;
    let cases = [
        ("loopback peer without opt-in", [127, 0, 0, 1], false, false, Access::FullControl),
        ("non-loopback peer without opt-in", [192, 168, 1, 50], false, false, Access::ViewOnly),
        ("non-loopback peer with opt-in", [192, 168, 1, 50], true, false, Access::FullControl),
        ("loopback peer on shared-live", [127, 0, 0, 1], false, true, Access::ViewOnly),
        ("non-loopback peer on shared-live with opt-in", [192, 168, 1, 50], true, true, Access::ViewOnly),
    ];
    for (label, peer, allow_remote_writes, shared_live_writes_denied, expected) in cases {
        assert_eq!(
            ws_legacy_enrolled_access(peer, allow_remote_writes, shared_live_writes_denied).await,
            expected,
            "signed legacy enrollment: {label}"
        );
        assert_eq!(
            ws_compat_enrolled_access(peer, allow_remote_writes, shared_live_writes_denied).await,
            expected,
            "compat enrollment: {label}"
        );
    }
}

#[tokio::test]
async fn legacy_token_enrollment_view_only_policy_caps_loopback_ws() {
    let dir = tempfile::tempdir().unwrap();
    let key = crate::web::auth::challenge::TestClientKey::new();
    let (reply, access) = legacy_token_authentication(
        dir.path(),
        &key,
        [127, 0, 0, 1],
        false,
        false,
        crate::web::host_policy::RemotePolicy::ViewOnly,
    )
    .await;
    assert!(reply.ok, "{reply:?}");
    let payload = reply.payload.as_ref().expect("legacy enrollment payload");
    assert_eq!(payload["device"]["access"], json!("view-only"));
    assert!(!access.capabilities().write);
    let registry = crate::web::auth::registry::DeviceRegistry::load(dir.path()).unwrap();
    assert_eq!(registry.devices.len(), 1);
    assert_eq!(registry.devices[0].access, crate::web::auth::registry::Access::ViewOnly);
}

#[tokio::test]
async fn legacy_view_only_device_reenrolling_from_loopback_stays_view_only_on_ws() {
    let dir = tempfile::tempdir().unwrap();
    let key = crate::web::auth::challenge::TestClientKey::new();
    let unrestricted = crate::web::host_policy::RemotePolicy::Unrestricted;
    let (first, _) = legacy_token_authentication(
        dir.path(),
        &key,
        [192, 168, 1, 50],
        false,
        false,
        unrestricted,
    )
    .await;
    assert!(first.ok, "{first:?}");
    assert_eq!(first.payload.as_ref().unwrap()["device"]["access"], json!("view-only"));

    let (second, _) = legacy_token_authentication(
        dir.path(),
        &key,
        [127, 0, 0, 1],
        false,
        false,
        unrestricted,
    )
    .await;
    assert!(second.ok, "{second:?}");
    let payload = second.payload.as_ref().expect("legacy reuse payload");
    assert_eq!(payload["device"]["access"], json!("view-only"));
    assert!(payload.get("credential").is_none(), "credential minted twice: {payload}");
    let registry = crate::web::auth::registry::DeviceRegistry::load(dir.path()).unwrap();
    assert_eq!(registry.devices.len(), 1);
    assert_eq!(registry.devices[0].access, crate::web::auth::registry::Access::ViewOnly);
}

#[tokio::test]
async fn legacy_full_control_device_reenrolling_as_view_only_downgrades_on_ws() {
    let dir = tempfile::tempdir().unwrap();
    let key = crate::web::auth::challenge::TestClientKey::new();
    let unrestricted = crate::web::host_policy::RemotePolicy::Unrestricted;
    let (first, _) = legacy_token_authentication(
        dir.path(),
        &key,
        [127, 0, 0, 1],
        false,
        false,
        unrestricted,
    )
    .await;
    assert!(first.ok, "{first:?}");
    assert_eq!(first.payload.as_ref().unwrap()["device"]["access"], json!("full-control"));

    let (second, _) = legacy_token_authentication(
        dir.path(),
        &key,
        [192, 168, 1, 50],
        false,
        false,
        unrestricted,
    )
    .await;
    assert!(second.ok, "{second:?}");
    assert_eq!(second.payload.as_ref().unwrap()["device"]["access"], json!("view-only"));
    let registry = crate::web::auth::registry::DeviceRegistry::load(dir.path()).unwrap();
    assert_eq!(registry.devices.len(), 1);
    assert_eq!(registry.devices[0].access, crate::web::auth::registry::Access::ViewOnly);
}

#[tokio::test]
async fn compat_full_control_device_reenrolling_as_view_only_downgrades_on_ws() {
    let dir = tempfile::tempdir().unwrap();
    let unrestricted = crate::web::host_policy::RemotePolicy::Unrestricted;
    let (first, _) = compat_token_authentication(
        dir.path(),
        "compat-downgrade",
        [127, 0, 0, 1],
        false,
        false,
        unrestricted,
    )
    .await;
    assert!(first.ok, "{first:?}");

    let (second, _) = compat_token_authentication(
        dir.path(),
        "compat-downgrade",
        [192, 168, 1, 50],
        false,
        false,
        unrestricted,
    )
    .await;
    assert!(second.ok, "{second:?}");
    let registry = crate::web::auth::registry::DeviceRegistry::load(dir.path()).unwrap();
    assert_eq!(registry.devices.len(), 1);
    assert_eq!(registry.devices[0].access, crate::web::auth::registry::Access::ViewOnly);
}

#[tokio::test]
async fn compat_enrollment_view_only_policy_caps_loopback_ws() {
    let dir = tempfile::tempdir().unwrap();
    let (reply, access) = compat_token_authentication(
        dir.path(),
        "compat-admin-view",
        [127, 0, 0, 1],
        false,
        false,
        crate::web::host_policy::RemotePolicy::ViewOnly,
    )
    .await;
    assert!(reply.ok, "{reply:?}");
    assert!(!access.capabilities().write);
    let registry = crate::web::auth::registry::DeviceRegistry::load(dir.path()).unwrap();
    assert_eq!(registry.devices.len(), 1);
    assert_eq!(registry.devices[0].access, crate::web::auth::registry::Access::ViewOnly);
}

#[tokio::test]
async fn compat_view_only_device_reenrolling_from_loopback_stays_view_only_on_ws() {
    let dir = tempfile::tempdir().unwrap();
    let unrestricted = crate::web::host_policy::RemotePolicy::Unrestricted;
    let (first, _) = compat_token_authentication(
        dir.path(),
        "compat-reuse",
        [192, 168, 1, 50],
        false,
        false,
        unrestricted,
    )
    .await;
    assert!(first.ok, "{first:?}");

    let (second, _) = compat_token_authentication(
        dir.path(),
        "compat-reuse",
        [127, 0, 0, 1],
        false,
        false,
        unrestricted,
    )
    .await;
    assert!(second.ok, "{second:?}");
    let registry = crate::web::auth::registry::DeviceRegistry::load(dir.path()).unwrap();
    assert_eq!(registry.devices.len(), 1);
    assert_eq!(registry.devices[0].access, crate::web::auth::registry::Access::ViewOnly);
}

#[tokio::test]
async fn signed_v2_off_policy_refuses_remote_ws_authentication() {
    let (off, off_access) =
        signed_authentication_with_policy(crate::web::host_policy::RemotePolicy::Off).await;
    assert!(!off.ok);
    let err = off.err.expect("off refusal");
    assert_eq!(
        err.code,
        "REMOTE_POLICY_OFF"
    );
    assert_eq!(
        err.message,
        crate::web::host_policy::ADMIN_OFF_MESSAGE
    );
    assert!(
        !off_access.capabilities().write,
        "a refused authenticate grants no write capability"
    );

}

#[tokio::test]
async fn signed_v2_view_only_ws_authenticates_but_denies_writes() {
    let (view, view_access) =
        signed_authentication_with_policy(crate::web::host_policy::RemotePolicy::ViewOnly).await;
    assert!(view.ok, "{view:?}");
    let payload = view.payload.as_ref().expect("signed payload");
    assert_eq!(payload["device"]["access"], json!("full-control"));
    assert_eq!(payload["capabilities"]["write"], json!(false));
    assert!(
        !view_access.capabilities().write,
        "administrator view-only caps a full-control signed device"
    );
    let denied = forbidden_reply("write", "send_prompt", &json!({}), &view_access, None)
        .expect("signed view-only device cannot write");
    assert_eq!(code(&denied), "forbidden");
}

#[tokio::test]
async fn send_prompt_fast_path_enforces_the_capability_check() {
    let relay = Arc::new(WsRelaySink::new());
    let acp = Arc::new(AcpManager::new(vec![]));
    let registry = Arc::new(ProjectRegistry::new());
    let (tx, mut rx) = test_outbound();
    let subscribed = Arc::new(Subscriptions::default());
    let mut conn = ConnState::authenticated(view_only_access());
    conn.subscriptions = Arc::clone(&subscribed);
    let exec = KeyedExecutor::new(CancellationToken::new());
    let alive = dispatch_connection_text(r#"{"id":"p1","type":"send_prompt","payload":{"agentId":"a","sessionId":"s","text":"hi","turnId":"t"}}"#, &mut conn, &test_env(&acp, &relay, &registry, &tx, &subscribed), &exec)
    .await;
    assert!(alive);
    let Some(Outbound::Reply(reply)) = rx.recv().await else {
        panic!("expected a reply frame");
    };
    assert_eq!(code(&reply), "forbidden");
    assert!(rx.try_recv().is_err(), "no turn was started");
}

#[test]
fn view_only_policy_denies_a_remote_token_prompt_but_not_the_host_local_channel() {
    let mut policy = test_policy([127, 0, 0, 1], true, false);
    policy.token_gated = true;
    let prompt = frame(
        "p",
        "send_prompt",
        json!({"agentId":"a","sessionId":"s","prompt":"hi"}),
    );
    let mut identity = Some(ClientIdentity {
        device_id: "phone".into(),
        client_instance_id: "tab".into(),
    });

    let mut remote = ConnectionAccess::granted_with_policy(
        policy,
        false,
        crate::web::host_policy::RemotePolicy::ViewOnly,
    );
    let mut authed = true;
    let reply = handle_sync_with_access(&prompt, &mut authed, &mut identity, &mut remote, None);
    assert_eq!(
        code(&reply),
        "forbidden",
        "a loopback peer bearing only the remote token is reverse-proxy indistinguishable"
    );

    let mut desktop = ConnectionAccess::granted_with_policy(
        policy,
        true,
        crate::web::host_policy::RemotePolicy::ViewOnly,
    );
    let mut authed = true;
    let reply = handle_sync_with_access(&prompt, &mut authed, &mut identity, &mut desktop, None);
    assert_ne!(
        code(&reply),
        "forbidden",
        "the verified host-local desktop channel may still prompt"
    );
}

/// A refusal happens ahead of admission: a view-only connection's mutation
/// with a `commandId` leaves no ledger entry, so the same id stays free for a
/// connection that may write.
#[tokio::test]
async fn a_capability_refusal_leaves_no_ledger_entry() {
    let relay = Arc::new(WsRelaySink::new());
    let acp = Arc::new(AcpManager::new(vec![]));
    let registry = Arc::new(ProjectRegistry::new());
    let (tx, mut rx) = test_outbound();
    let subscribed = Arc::new(Subscriptions::default());
    let mut conn = ConnState::authenticated(view_only_access());
    conn.subscriptions = Arc::clone(&subscribed);
    let exec = KeyedExecutor::new(CancellationToken::new());
    let env = test_env(&acp, &relay, &registry, &tx, &subscribed);

    let alive = dispatch_connection_text(
        r#"{"id":"c1","type":"promote_session","command_id":"cmd-1","payload":{"agentId":"a","sessionId":"s"}}"#,
        &mut conn,
        &env,
        &exec,
    )
    .await;

    assert!(alive);
    let Some(Outbound::Reply(reply)) = rx.recv().await else {
        panic!("expected a reply frame");
    };
    assert_eq!(code(&reply), "forbidden");
    assert_eq!(relay.ledger().counts(), (0, 0, 0), "the refusal was not recorded");
}

// ---------------------------------------------------------------------------
// Real-socket tests against the production `ws_upgrade` handler
// ---------------------------------------------------------------------------

async fn serve(state: AppState) -> (u16, tokio::task::JoinHandle<()>) {
    let app = axum::Router::new()
        .route("/ws", axum::routing::get(ws_upgrade))
        .with_state(state);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = tokio::spawn(async move {
        let _ = axum::serve(
            listener,
            app.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await;
    });
    (port, server)
}

/// Upgrade, consume `auth_required`, and authenticate as `device`.
async fn connect_authenticated(port: u16, device: &str) -> tokio::net::TcpStream {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let mut stream = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let request = format!(
        "GET /ws HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n"
    );
    stream.write_all(request.as_bytes()).await.unwrap();
    let mut headers = Vec::new();
    let mut byte = [0u8; 1];
    while !headers.ends_with(b"\r\n\r\n") {
        stream.read_exact(&mut byte).await.unwrap();
        headers.push(byte[0]);
    }
    assert!(String::from_utf8_lossy(&headers).contains("101"));
    let (_, first) = ws_read_frame(&mut stream).await;
    assert!(String::from_utf8_lossy(&first).contains("auth_required"));
    let reply = request_reply(
        &mut stream,
        &json!({
            "id": "auth",
            "type": "authenticate",
            "payload": {
                "protocolVersion": WS_PROTOCOL_VERSION,
                "deviceId": device,
                "clientInstanceId": "t1",
            }
        })
        .to_string(),
    )
    .await;
    assert_eq!(reply["ok"], true, "{reply}");
    stream
}

async fn request_reply(stream: &mut tokio::net::TcpStream, text: &str) -> Value {
    ws_write_frame(stream, 0x1, text.as_bytes()).await;
    loop {
        let (opcode, payload) = ws_read_frame(stream).await;
        if opcode != 0x1 {
            continue;
        }
        let value: Value = serde_json::from_slice(&payload).unwrap();
        // Skip pushed events; replies carry `ok`.
        if value.get("ok").is_some() {
            return value;
        }
    }
}

async fn wait_for(mut condition: impl FnMut() -> bool) {
    tokio::time::timeout(Duration::from_secs(5), async {
        while !condition() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("condition met within timeout");
}

#[tokio::test]
async fn real_socket_view_only_connection_is_refused_and_tracked_in_presence() {
    let mut state = ws_test_app_state();
    state.shared_live_writes_denied = true;
    let relay = Arc::clone(&state.relay);
    let (port, server) = serve(state).await;

    let mut stream = connect_authenticated(port, "phone").await;
    let presence = relay.presence().device("phone").expect("registered at authenticate");
    assert_eq!(presence.connections, 1);

    let refused = request_reply(
        &mut stream,
        r#"{"id":"c1","type":"create_session","payload":{}}"#,
    )
    .await;
    assert_eq!(refused["ok"], false);
    assert_eq!(refused["err"]["code"], "forbidden");
    let allowed = request_reply(&mut stream, r#"{"id":"p1","type":"ping","payload":{}}"#).await;
    assert_eq!(allowed["ok"], true);

    // A second connection of the same device aggregates; closing both clears it.
    let second = connect_authenticated(port, "phone").await;
    assert_eq!(relay.presence().device("phone").unwrap().connections, 2);
    drop(second);
    wait_for(|| relay.presence().device("phone").is_some_and(|p| p.connections == 1)).await;
    drop(stream);
    wait_for(|| relay.presence().device("phone").is_none()).await;
    server.abort();
}

#[tokio::test]
async fn real_socket_unsubscribed_connection_answers_by_ticket_then_already_resolved() {
    use crate::web::sink::{AcpEvent, EventSink};
    let state = ws_test_app_state();
    let relay = Arc::clone(&state.relay);
    relay.set_rendezvous(Arc::new(crate::web::permissions::PermissionRendezvous::default()));
    relay.set_question_rendezvous(Arc::new(crate::web::permissions::QuestionRendezvous::default()));
    relay.seed_session_for_test("sess-1");
    // A pending approval + question exist; NO socket subscribes to sess-1.
    relay.emit(&AcpEvent {
        sid: Some("sess-1".to_string()),
        type_: "acp:permission_request",
        payload: json!({
            "agentId": "a1", "sessionId": "sess-1", "requestId": "perm-1",
            "toolCall": { "toolCallId": "tc-1" }, "options": [{ "optionId": "allow" }]
        }),
    });
    relay.emit(&AcpEvent {
        sid: Some("sess-1".to_string()),
        type_: "acp:question_request",
        payload: json!({
            "agentId": "a1", "sessionId": "sess-1", "questionId": "q-1",
            "question": "Q", "options": [{ "value": "plan-a", "label": "Plan A" }]
        }),
    });
    let (port, server) = serve(state).await;

    // Fresh socket 1: no `subscribe`, no `agentId` — answers by ticket.
    let mut first = connect_authenticated(port, "laptop").await;
    let approved = request_reply(
        &mut first,
        r#"{"id":"r1","type":"respond_permission","payload":{"requestId":"perm-1","optionId":"allow"}}"#,
    )
    .await;
    assert_eq!(approved["ok"], true, "{approved}");
    let answered = request_reply(
        &mut first,
        r#"{"id":"r2","type":"answer_question","payload":{"questionId":"q-1","values":["plan-a"]}}"#,
    )
    .await;
    assert_eq!(answered["ok"], true, "{answered}");

    // A different fresh socket answering the same tickets is too late.
    let mut second = connect_authenticated(port, "tablet").await;
    let late = request_reply(
        &mut second,
        r#"{"id":"r3","type":"respond_permission","payload":{"requestId":"perm-1","optionId":"allow"}}"#,
    )
    .await;
    assert_eq!(late["err"]["code"], "already_resolved");
    let late_question = request_reply(
        &mut second,
        r#"{"id":"r4","type":"answer_question","payload":{"questionId":"q-1","values":["plan-a"]}}"#,
    )
    .await;
    assert_eq!(late_question["err"]["code"], "already_resolved");
    // A ticket that never existed stays `stale`.
    let unknown = request_reply(
        &mut second,
        r#"{"id":"r5","type":"respond_permission","payload":{"requestId":"perm-never"}}"#,
    )
    .await;
    assert_eq!(unknown["err"]["code"], "stale");
    server.abort();
}

#[tokio::test]
async fn real_socket_view_only_connection_cannot_answer_a_ticket() {
    use crate::web::sink::{AcpEvent, EventSink};
    let mut state = ws_test_app_state();
    state.shared_live_writes_denied = true;
    let relay = Arc::clone(&state.relay);
    relay.set_rendezvous(Arc::new(crate::web::permissions::PermissionRendezvous::default()));
    relay.seed_session_for_test("sess-1");
    relay.emit(&AcpEvent {
        sid: Some("sess-1".to_string()),
        type_: "acp:permission_request",
        payload: json!({
            "agentId": "a1", "sessionId": "sess-1", "requestId": "perm-1",
            "toolCall": { "toolCallId": "tc-1" }, "options": [{ "optionId": "allow" }]
        }),
    });
    let (port, server) = serve(state).await;
    let mut viewer = connect_authenticated(port, "phone").await;
    let refused = request_reply(
        &mut viewer,
        r#"{"id":"r1","type":"respond_permission","payload":{"requestId":"perm-1","optionId":"allow"}}"#,
    )
    .await;
    assert_eq!(refused["err"]["code"], "forbidden");
    // The ticket is untouched: still outstanding.
    assert!(relay.rendezvous().unwrap().session_for_request("perm-1").is_some());
    server.abort();
}

#[tokio::test]
async fn proxied_loopback_enrollment_matches_write_policy() {
    use crate::web::auth::registry::Access;
    use crate::web::capabilities::{effective_peer, write_decision_with_policy, WriteFlags};
    use crate::web::host_policy::RemotePolicy;
    for (header, opt_in, denied, expected_write, expected_access) in [
        ("cf-connecting-ip", false, false, false, Access::ViewOnly),
        ("x-forwarded-for", false, false, false, Access::ViewOnly),
        ("cf-connecting-ip", true, false, true, Access::FullControl),
        ("cf-connecting-ip", true, true, false, Access::ViewOnly),
    ] {
        let mut headers = axum::http::HeaderMap::new();
        headers.insert(header, "127.0.0.1".parse().unwrap());
        let peer = effective_peer("127.0.0.1:1234".parse().unwrap(), &headers);
        assert_eq!(write_decision_with_policy(peer, WriteFlags {
            allow_remote_writes: opt_in,
            shared_live_writes_denied: denied,
        }, RemotePolicy::Unrestricted, false).is_allowed(), expected_write);
        let std::net::IpAddr::V4(ip) = peer.ip() else { panic!("expected IPv4") };
        assert_eq!(ws_legacy_enrolled_access(ip.octets(), opt_in, denied).await, expected_access);
        assert_eq!(ws_compat_enrolled_access(ip.octets(), opt_in, denied).await, expected_access);
    }
}
