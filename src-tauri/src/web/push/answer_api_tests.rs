use std::sync::Arc;

use axum::body::Body;
use axum::extract::{ConnectInfo, State};
use axum::http::StatusCode;
use serde_json::{json, Value};

use crate::acp::{AcpManager, AgentId};
use crate::web::auth::principal::RemoteAuth;
use crate::web::auth::registry::{Access, Approval, Device, DeviceOrigin};
use crate::web::connection_runtime::ConnectionRuntime;
use crate::web::permissions::PermissionRendezvous;
use crate::web::project_registry::ProjectRegistry;
use crate::web::sink::WsRelaySink;
use crate::web::ws::{AppState, HistoryMode};

use super::answer_api::answer;

struct Rig {
    _dir: tempfile::TempDir,
    auth: Arc<RemoteAuth>,
    state: AppState,
    rendezvous: Arc<PermissionRendezvous>,
}

fn add_device(auth: &RemoteAuth, id: &str, access: Access, can_approve: bool) {
    auth.registry
        .write()
        .upsert(
            auth.dir(),
            Device {
                id: id.to_string(),
                name: format!("Phone {id}"),
                platform: "ios".to_string(),
                first_seen: 1,
                last_seen: 1,
                access,
                approval: Approval::Approved,
                public_spki: format!("public-{id}"),
                credential_hash: format!("hash-{id}"),
                revoked: false,
                can_approve: if can_approve { None } else { Some(false) },
                approval_code_hash: None,
                origin: DeviceOrigin::Paired,
                legacy_device_id: None,
            },
        )
        .unwrap();
}

fn rig(device_id: &str) -> Rig {
    let dir = tempfile::tempdir().unwrap();
    let connections = ConnectionRuntime::default().with_remote_auth_dir(dir.path().to_path_buf());
    let auth = connections.remote_auth().unwrap();
    add_device(&auth, device_id, Access::FullControl, true);

    let relay = Arc::new(WsRelaySink::new());
    let acp = Arc::new(AcpManager::new(vec![]));
    let rendezvous = Arc::new(PermissionRendezvous::new(acp.clone()));
    relay.set_rendezvous(rendezvous.clone());
    let pty = crate::web::test_pty_manager();
    let state = AppState {
        acp,
        terminal_events: pty.terminal_events(),
        cwd_tracker: pty.cwd_tracker(),
        git_tracker: pty.git_tracker(),
        exit_code_tracker: pty.exit_code_tracker(),
        pty,
        relay,
        registry: Arc::new(ProjectRegistry::new()),
        history_mode: HistoryMode::LiveOnly,
        acp_catalog: None,
        acp_install: None,
        store: None,
        allow_remote_writes: false,
        shared_live_writes_denied: false,
        pending_oauth_flows: Arc::new(parking_lot::RwLock::new(std::collections::HashMap::new())),
        oauth_base_url: "http://127.0.0.1".to_string(),
        web_auth: None,
        server_admin: None,
        connections,
    };
    Rig {
        _dir: dir,
        auth,
        state,
        rendezvous,
    }
}

fn register(rig: &Rig, request_id: &str) {
    rig.rendezvous.register(
        request_id.to_string(),
        AgentId("agent-1".to_string()),
        "chat-1".to_string(),
        json!([
            {"optionId": "allow-1", "kind": "allow_once"},
            {"optionId": "reject-1", "kind": "reject_once"}
        ]),
    );
}

fn mint(rig: &Rig, request_id: &str, device_id: &str) -> String {
    rig.auth
        .push_answers
        .mint_at(
            &rig.auth.host().id,
            request_id,
            device_id,
            Some("allow-1"),
            Some("reject-1"),
            super::events::now(),
        )
        .unwrap()
}

fn loopback() -> ConnectInfo<std::net::SocketAddr> {
    ConnectInfo("127.0.0.1:4000".parse().unwrap())
}

async fn post(rig: &Rig, token: &str, action: &str) -> (StatusCode, Value) {
    post_from(rig, loopback(), token, action).await
}

async fn post_from(
    rig: &Rig,
    peer: ConnectInfo<std::net::SocketAddr>,
    token: &str,
    action: &str,
) -> (StatusCode, Value) {
    let body = json!({"answerToken": token, "action": action}).to_string();
    let response = answer(State(rig.state.clone()), peer, Body::from(body)).await;
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    (status, serde_json::from_slice(&bytes).unwrap())
}

#[tokio::test]
async fn approve_answers_the_permission_and_records_the_device() {
    let rig = rig("phone-approve");
    register(&rig, "perm-approve");
    let token = mint(&rig, "perm-approve", "phone-approve");

    let (status, body) = post(&rig, &token, "approve").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["success"], true);
    assert_eq!(body["answered"], true);
    assert!(rig.rendezvous.session_for_request("perm-approve").is_none());
    assert_eq!(
        rig.rendezvous.resolved_by("perm-approve").as_deref(),
        Some("Phone phone-approve (push)")
    );
}

#[tokio::test]
async fn a_push_answer_records_the_device_on_the_crew_approval_ledger() {
    use crate::crew::requests::{ApprovalRequest, RequestState};
    let store = crate::crew::installed_for_test();
    let rig = rig("phone-ledger");
    // The answer must reach an agent: a failed handoff expires the entry.
    let _agent = rig
        .state
        .acp
        .install_approval_test_agent(AgentId("agent-1".to_string()), "chat-1");
    register(&rig, "perm-ledger");
    store.requests.insert(ApprovalRequest {
        request_id: "perm-ledger".into(),
        agent_id: "agent-1".into(),
        session_id: "chat-1".into(),
        turn_id: None,
        member_id: None,
        created_at: 1,
        tool_call_id: "tool-1".into(),
        kind: Some("execute".into()),
        title: "Run tests".into(),
        tool_name: Some("shell".into()),
        mcp_server: None,
        options: vec![json!({"optionId":"allow-1", "kind":"allow_once"})],
        preview: String::new(),
        draft: None,
        always_asks: None,
        rule_id: None,
        beyond_offer: false,
        found: Default::default(),
        unseen: None,
        state: RequestState::Pending,
        answer: None,
        resolved_at: None,
    }).unwrap();
    let token = mint(&rig, "perm-ledger", "phone-ledger");
    let (status, body) = post(&rig, &token, "approve").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let view = store.requests.view();
    let request = view["requests"].as_array().unwrap().iter().find(|row| row["requestId"] == "perm-ledger").unwrap();
    assert_eq!(request["answer"]["deviceId"], "phone-ledger");
    assert_eq!(request["answer"]["deviceName"], "Phone phone-ledger");
}

#[tokio::test]
async fn a_second_valid_token_for_an_answered_request_gets_a_non_error_409() {
    let rig = rig("phone-conflict");
    register(&rig, "perm-conflict");
    let first = mint(&rig, "perm-conflict", "phone-conflict");
    let second = mint(&rig, "perm-conflict", "phone-conflict");
    assert_eq!(post(&rig, &first, "approve").await.0, StatusCode::OK);

    let (status, body) = post(&rig, &second, "reject").await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["success"], true);
    assert_eq!(body["alreadyAnswered"], true);
}

#[tokio::test]
async fn a_replayed_token_is_refused_before_the_request_is_touched() {
    let rig = rig("phone-replay");
    register(&rig, "perm-replay");
    let token = mint(&rig, "perm-replay", "phone-replay");
    assert_eq!(post(&rig, &token, "approve").await.0, StatusCode::OK);

    let (status, body) = post(&rig, &token, "approve").await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{body}");
    assert_eq!(body["code"], "PUSH_ANSWER_REPLAYED");
}

#[tokio::test]
async fn revoked_unknown_or_capability_disabled_devices_cannot_answer_after_token_issue() {
    for (device_id, mutate, expected) in [
        (
            "phone-revoked",
            0,
            crate::web::auth::principal::DEVICE_REVOKED_CODE,
        ),
        ("phone-off", 1, crate::web::auth::devices::APPROVE_NOT_ALLOWED_CODE),
    ] {
        let rig = rig(device_id);
        register(&rig, "perm-state");
        let token = mint(&rig, "perm-state", device_id);
        match mutate {
            0 => rig.auth.revoke(device_id).unwrap(),
            1 => rig
                .auth
                .registry
                .write()
                .set_can_approve(rig.auth.dir(), device_id, false)
                .unwrap(),
            _ => unreachable!(),
        }
        let (status, body) = post(&rig, &token, "approve").await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{device_id}: {body}");
        assert_eq!(body["code"], expected);
        assert!(
            rig.rendezvous.session_for_request("perm-state").is_some(),
            "the refused answer must leave the ticket outstanding"
        );
    }

    let rig = rig("phone-real");
    register(&rig, "perm-unknown");
    let token = mint(&rig, "perm-unknown", "phone-missing");
    let (status, body) = post(&rig, &token, "approve").await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["code"], crate::web::auth::principal::DEVICE_REVOKED_CODE);
}

#[tokio::test]
async fn reject_uses_reject_once_and_cancels_when_no_reject_option_was_bound() {
    let reject = rig("phone-reject");
    register(&reject, "perm-reject");
    let token = mint(&reject, "perm-reject", "phone-reject");
    let (status, body) = post(&reject, &token, "reject").await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let cancel = rig("phone-cancel");
    register(&cancel, "perm-cancel");
    let token = cancel
        .auth
        .push_answers
        .mint_at(
            &cancel.auth.host().id,
            "perm-cancel",
            "phone-cancel",
            Some("allow-1"),
            None,
            super::events::now(),
        )
        .unwrap();
    let (status, body) = post(&cancel, &token, "reject").await;
    assert_eq!(status, StatusCode::OK, "{body}");
}

#[tokio::test]
async fn expired_or_wrong_host_tokens_are_unauthorized_before_a_device_or_ticket_check() {
    let rig = rig("phone-time");
    register(&rig, "perm-time");
    let expired = rig
        .auth
        .push_answers
        .mint_at(
            &rig.auth.host().id,
            "perm-time",
            "phone-time",
            Some("allow-1"),
            Some("reject-1"),
            super::events::now().saturating_sub(super::answer_token::ANSWER_TOKEN_TTL_MS + 2),
        )
        .unwrap();
    let (status, body) = post(&rig, &expired, "approve").await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{body}");
    assert_eq!(body["code"], "PUSH_ANSWER_EXPIRED");

    let wrong_host = rig
        .auth
        .push_answers
        .mint_at(
            "another-host",
            "perm-time",
            "phone-time",
            Some("allow-1"),
            Some("reject-1"),
            super::events::now(),
        )
        .unwrap();
    let (status, body) = post(&rig, &wrong_host, "approve").await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{body}");
    assert_eq!(body["code"], "PUSH_ANSWER_INVALID");
    assert!(rig.rendezvous.session_for_request("perm-time").is_some());
}

#[tokio::test]
async fn malformed_bodies_and_unknown_actions_are_bad_requests() {
    let rig = rig("phone-bad-request");
    for raw in ["not-json", r#"{"answerToken":"","action":"approve"}"#] {
        let response = answer(State(rig.state.clone()), loopback(), Body::from(raw)).await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    }
    let token = mint(&rig, "perm-bad-action", "phone-bad-request");
    let (status, body) = post(&rig, &token, "allow-always").await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["code"], "PUSH_ANSWER_INVALID_ACTION");
}

#[test]
fn administrator_policy_refusal_is_typed_and_unrestricted_allows_the_token_path() {
    assert_eq!(super::answer_api::policy_refusal(crate::web::host_policy::RemotePolicy::Unrestricted), None);
    assert_eq!(
        super::answer_api::policy_refusal(crate::web::host_policy::RemotePolicy::ViewOnly),
        Some((
            crate::web::auth::devices::REMOTE_POLICY_VIEW_ONLY_CODE,
            crate::web::host_policy::ADMIN_VIEW_ONLY_MESSAGE,
        ))
    );
    assert_eq!(
        super::answer_api::policy_refusal(crate::web::host_policy::RemotePolicy::Off),
        Some((
            crate::web::host_policy::REMOTE_POLICY_OFF_CODE,
            crate::web::host_policy::ADMIN_OFF_MESSAGE,
        ))
    );
}

#[tokio::test]
async fn the_host_wide_write_switch_refuses_a_remote_answer_without_spending_the_token() {
    let mut rig = rig("phone-writes");
    register(&rig, "perm-writes");
    let token = mint(&rig, "perm-writes", "phone-writes");
    let remote = || ConnectInfo("203.0.113.5:4000".parse().unwrap());

    let (status, body) = post_from(&rig, remote(), &token, "approve").await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["code"], "FORBIDDEN");
    assert!(rig.rendezvous.session_for_request("perm-writes").is_some());

    rig.state.allow_remote_writes = true;
    let (status, body) = post_from(&rig, remote(), &token, "approve").await;
    assert_eq!(status, StatusCode::OK, "{body}");
}

#[tokio::test]
async fn a_reject_only_token_cannot_approve() {
    let rig = rig("phone-reject-only");
    register(&rig, "perm-reject-only");
    let token = rig
        .auth
        .push_answers
        .mint_at(
            &rig.auth.host().id,
            "perm-reject-only",
            "phone-reject-only",
            None,
            Some("reject-1"),
            super::events::now(),
        )
        .unwrap();
    let (status, body) = post(&rig, &token, "approve").await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["code"], "PUSH_ANSWER_INVALID_ACTION");
    assert!(rig.rendezvous.session_for_request("perm-reject-only").is_some());
    let (status, body) = post(&rig, &token, "reject").await;
    assert_eq!(status, StatusCode::OK, "{body}");
}

#[tokio::test]
async fn a_queued_permission_keeps_its_token_until_it_can_be_answered() {
    let rig = rig("phone-queued");
    register(&rig, "perm-first");
    register(&rig, "perm-second");
    let first = mint(&rig, "perm-first", "phone-queued");
    let second = mint(&rig, "perm-second", "phone-queued");

    let (status, body) = post(&rig, &second, "approve").await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    assert_eq!(post(&rig, &first, "approve").await.0, StatusCode::OK);
    let (status, body) = post(&rig, &second, "approve").await;
    assert_eq!(status, StatusCode::OK, "{body}");
}

#[tokio::test]
async fn a_yes_from_a_notification_is_refused_when_something_looks_wrong() {
    use crate::crew::requests::ApprovalRequest;
    let store = crate::crew::installed_for_test();
    let rig = rig("phone-look");
    let _agent = rig
        .state
        .acp
        .install_approval_test_agent(AgentId("agent-1".to_string()), "chat-1");
    register(&rig, "perm-look");
    let request: ApprovalRequest = serde_json::from_value(json!({
        "requestId": "perm-look", "agentId": "agent-1", "sessionId": "chat-1", "createdAt": 1,
        "toolCallId": "tool-1", "title": "Send email", "options": [], "preview": "",
        "state": "pending",
    }))
    .unwrap();
    let found = crate::crew::check::one_finding();
    store
        .requests
        .insert(ApprovalRequest { found, ..request })
        .unwrap();
    // The token may approve, as one that an older host made.
    let token = mint(&rig, "perm-look", "phone-look");
    let (status, body) = post(&rig, &token, "approve").await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["code"], "PUSH_ANSWER_INVALID_ACTION");
    assert!(!body.to_string().contains("roaster"));
    assert!(rig.rendezvous.session_for_request("perm-look").is_some());

    let (status, body) = post(&rig, &token, "reject").await;
    assert_eq!(status, StatusCode::OK, "{body}");
}
