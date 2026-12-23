use std::sync::Arc;

use axum::{
    extract::State,
    http::StatusCode,
    routing::{delete, get, post},
    Json, Router,
};
use parking_lot::Mutex;
use serde_json::{json, Value};
use tempfile::TempDir;

use crate::web::auth::challenge::{valid_spki, verify_signature};

use super::*;
use crate::telemetry::state::Choice;
use crate::telemetry::tests::{open_without_off_switch, queued_names, sender_woken};
use crate::telemetry::ConsentChange;

const OWNER_HASH: &str = "8f3b2a1c0d9e8f7a6b5c4d3e2f1a0b9c8d7e6f5a4b3c2d1e0f9a8b7c6d5e4f3a";

fn owner_link_reported(dir: &TempDir) -> bool {
    ConnectConfigFile::load(dir.path()).unwrap().unwrap().owner_link_reported
}

fn links_recorded() -> usize {
    crate::telemetry::RECORDED
        .with_borrow(|events| events.iter().filter(|event| **event == TelemetryEvent::ConnectLinked).count())
}

fn mark_owner_link_reported(dir: &TempDir) {
    let mut cfg = ConnectConfigFile::load(dir.path()).unwrap().unwrap();
    cfg.owner_link_reported = true;
    cfg.save(dir.path()).unwrap();
}

#[derive(Default)]
struct MockConnectState {
    linked_count: usize,
    max_hosts: usize,
    last_host_spki: Option<String>,
    unlinked: bool,
}

async fn start_mock_connect(max_hosts: usize) -> (String, Arc<Mutex<MockConnectState>>) {
    let state = Arc::new(Mutex::new(MockConnectState {
        linked_count: 0,
        max_hosts,
        last_host_spki: None,
        unlinked: false,
    }));
    let app = Router::new()
        .route(
            "/v1/me",
            get(|| async {
                Json(json!({
                    "user": { "githubUserId": 4242, "githubLogin": "gnoviawan" },
                    "entitlement": { "plan": "free", "maxHosts": 3, "activeHosts": 0 },
                    "activeHosts": 0,
                    "issuerPublicSpki": "MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAE1111111111111111111111111111111111111111111111111111111111111111111111111111111111111Q"
                }))
            }),
        )
        .route(
            "/v1/hosts/link",
            post(
                |State(st): State<Arc<Mutex<MockConnectState>>>, Json(body): Json<Value>| async move {
                    let host_id = body["hostId"].as_str().unwrap();
                    let spki = body["publicSpki"].as_str().unwrap();
                    let ts = body["timestampMs"].as_u64().unwrap();
                    let sig_b64 = body["signature"].as_str().unwrap();
                    let raw_key = valid_spki(spki).expect("valid host spki");
                    let sig = B64.decode(sig_b64.as_bytes()).expect("valid sig b64");
                    let transcript = format!("troupe-connect-host-v1\n{host_id}\n4242\n{ts}");
                    verify_signature(&raw_key, &transcript, &sig)
                        .expect("host attestation signature must verify");

                    let mut guard = st.lock();
                    if guard.linked_count >= guard.max_hosts {
                        return (
                            StatusCode::FORBIDDEN,
                            Json(json!({
                                "code": "HOST_LIMIT_EXCEEDED",
                                "error": "Free plan includes up to 3 connected computers."
                            })),
                        );
                    }
                    guard.linked_count += 1;
                    guard.last_host_spki = Some(spki.to_string());
                    (
                        StatusCode::OK,
                        Json(json!({
                            "hostId": host_id,
                            "hostLinkToken": "thl_mock_secret_123",
                            "issuerPublicSpki": spki,
                            "githubUserId": 4242,
                            "githubLogin": "gnoviawan",
                            "managedHostname": "h1.connect.usetroupe.dev",
                            "managedTunnelToken": "cf_tun_tok_secret",
                            "entitlement": {
                                "plan": "free",
                                "maxHosts": guard.max_hosts,
                                "activeHosts": guard.linked_count
                            }
                        })),
                    )
                },
            ),
        )
        .route(
            "/v1/hosts/{hostId}",
            delete(|State(st): State<Arc<Mutex<MockConnectState>>>| async move {
                st.lock().unlinked = true;
                Json(json!({ "ok": true }))
            }),
        )
        .with_state(state.clone());

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    (format!("http://127.0.0.1:{}", addr.port()), state)
}

#[test]
fn validate_connect_url_enforces_https_except_loopback() {
    assert!(validate_connect_url("https://connect.usetroupe.dev/").is_ok());
    assert!(validate_connect_url("http://127.0.0.1:8787").is_ok());
    assert!(validate_connect_url("http://localhost:8787").is_ok());
    assert!(validate_connect_url("http://evil.example.com").is_err());
}

#[tokio::test]
async fn link_and_unlink_host_persists_redacted_config_and_surfaces_quota_errors() {
    let (mock_url, mock_state) = start_mock_connect(1).await;
    let dir1 = TempDir::new().unwrap();
    let dir2 = TempDir::new().unwrap();
    let workspaces = TempDir::new().unwrap();
    let workspace = |name: &str| Some(workspaces.path().join(name).to_string_lossy().into_owned());

    let status = link_host(
        dir1.path(),
        None,
        LinkHostInput {
            session_token: "tcs_valid".into(),
            connect_url: Some(mock_url.clone()),
            display_name: Some("Home Mac Studio".into()),
            e2ee_only: Some(false),
            workspace_root: workspace("first"),
        },
    )
    .await
    .expect("first host should link");

    assert!(status.linked);
    assert_eq!(status.display_name, "Home Mac Studio");
    assert_eq!(status.github_login.as_deref(), Some("gnoviawan"));
    assert_eq!(status.max_hosts, Some(1));

    let cfg = ConnectConfigFile::load_or_default(dir1.path());
    let debug_str = format!("{cfg:?}");
    assert!(!debug_str.contains("thl_mock_secret_123"));
    assert!(!debug_str.contains("cf_tun_tok_secret"));

    // Second distinct host exceeds mock max_hosts=1 -> HOST_LIMIT_EXCEEDED
    let (code, msg) = link_host(
        dir2.path(),
        None,
        LinkHostInput {
            session_token: "tcs_valid".into(),
            connect_url: Some(mock_url),
            display_name: Some("Fourth Laptop".into()),
            e2ee_only: None,
            workspace_root: workspace("second"),
        },
    )
    .await
    .expect_err("second host should hit quota");
    assert_eq!(code, "HOST_LIMIT_EXCEEDED");
    assert!(msg.contains("3 connected computers"));

    let unlinked = unlink_host(dir1.path()).await.expect("unlink succeeds");
    assert!(!unlinked.linked);
    assert!(mock_state.lock().unlinked);
}

#[test]
fn managed_tunnel_mode_omits_token_on_wire_but_persists_losslessly_on_disk() {
    use crate::remote::tunnel_config::TunnelMode;

    let dir = TempDir::new().unwrap();
    let mode = TunnelMode::Managed {
        tunnel_token: "cf_managed_secret_token_xyz".into(),
        hostname: "h1.connect.usetroupe.dev".into(),
    };
    let wire = serde_json::to_value(&mode).unwrap();
    assert_eq!(
        wire,
        json!({
            "mode": "managed",
            "hostname": "h1.connect.usetroupe.dev"
        })
    );
    assert!(wire.get("tunnelToken").is_none());

    mode.save(dir.path()).unwrap();
    let cfg = ConnectConfigFile {
        linked: true,
        managed_hostname: Some("h1.connect.usetroupe.dev".into()),
        managed_tunnel_token: Some("cf_managed_secret_token_xyz".into()),
        ..Default::default()
    };
    cfg.save(dir.path()).unwrap();
    let loaded = TunnelMode::load(dir.path()).unwrap();
    assert_eq!(loaded, mode);
}

#[tokio::test]
async fn connect_daemon_lease_deduplicates_per_state_dir_and_preserves_primary_port() {
    use crate::remote::connect_relay::{active_daemon_refs_for_test, ConnectDaemonLease};
    use std::net::SocketAddr;

    let dir = TempDir::new().unwrap();
    let registry = Arc::new(ProjectRegistry::new());
    let primary_addr: SocketAddr = "127.0.0.1:18401".parse().unwrap();
    let secondary_addr: SocketAddr = "127.0.0.1:18402".parse().unwrap();

    let lease1 = ConnectDaemonLease::start(dir.path(), primary_addr, Arc::clone(&registry));
    assert_eq!(active_daemon_refs_for_test(dir.path()), 1);
    assert_eq!(
        runtime_for_dir(dir.path()).local_port.load(Ordering::Relaxed),
        18401
    );

    let lease2 = ConnectDaemonLease::start(dir.path(), secondary_addr, Arc::clone(&registry));
    assert_eq!(active_daemon_refs_for_test(dir.path()), 2);
    assert_eq!(
        runtime_for_dir(dir.path()).local_port.load(Ordering::Relaxed),
        18401,
        "secondary listener lease must not clobber primary local_port"
    );

    lease2.stop().await;
    assert_eq!(active_daemon_refs_for_test(dir.path()), 1);
    assert_eq!(
        runtime_for_dir(dir.path()).local_port.load(Ordering::Relaxed),
        18401
    );

    lease1.stop().await;
    assert_eq!(active_daemon_refs_for_test(dir.path()), 0);
    assert_eq!(
        runtime_for_dir(dir.path()).local_port.load(Ordering::Relaxed),
        0
    );
}

#[tokio::test]
async fn headless_request_persists_pending_file_retries_transient_errors_and_caches_app_origin() {
    let dir = TempDir::new().unwrap();
    let poll_calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let calls_for_route = Arc::clone(&poll_calls);

    let issuer_dir = TempDir::new().unwrap();
    let issuer_spki = crate::web::auth::identity::HostIdentity::load_or_create(issuer_dir.path(), "issuer")
        .expect("issuer identity")
        .public_spki;

    let app = Router::new()
        .route(
            "/v1/meta",
            get(|| async {
                Json(json!({
                    "appPublicUrl": "https://app-custom.usetroupe.dev"
                }))
            }),
        )
        .route(
            "/v1/host-requests",
            post(|| async {
                Json(json!({
                    "requestId": "req-headless-1",
                    "code": "654321",
                    "expiresAtMs": now_ms() + 120_000
                }))
            }),
        )
        .route(
            "/v1/host-requests/{id}",
            get(move || {
                let n = calls_for_route.fetch_add(1, Ordering::SeqCst);
                let spki = issuer_spki.clone();
                async move {
                    match n {
                        0 => (
                            StatusCode::TOO_MANY_REQUESTS,
                            Json(json!({ "error": "rate limited" })),
                        ),
                        1 => (
                            StatusCode::SERVICE_UNAVAILABLE,
                            Json(json!({ "error": "deploying" })),
                        ),
                        2 => (
                            StatusCode::OK,
                            Json(json!({
                                "status": "approved",
                                "hostLinkToken": "",
                                "issuerPublicSpki": "spki_test",
                                "githubUserId": 77,
                                "githubLogin": "gnoviawan"
                            })),
                        ),
                        _ => (
                            StatusCode::OK,
                            Json(json!({
                                "status": "approved",
                                "hostLinkToken": "thl_headless_ok",
                                "issuerPublicSpki": spki,
                                "githubUserId": 77,
                                "githubLogin": "gnoviawan"
                            })),
                        ),
                    }
                }
            }),
        );

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base_url = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });

    let (resolved_url, ticket) = start_headless_link_request(
        dir.path(),
        Some(&base_url),
        Some("@gnoviawan"),
        Some("Headless Box"),
    )
    .await
    .expect("headless request created");
    assert_eq!(ticket.code, "654321");
    assert!(
        PendingHeadlessRequest::load(dir.path()).is_some(),
        "pending request must be saved on disk for --no-wait / wait"
    );

    // 429 and 503 must return CONNECT_TRANSIENT and keep PendingHeadlessRequest intact
    let (err1, _) = poll_headless_link_once(dir.path(), &resolved_url, &ticket.request_id, None)
        .await
        .expect_err("429 is transient");
    assert_eq!(err1, "CONNECT_TRANSIENT");
    assert!(PendingHeadlessRequest::load(dir.path()).is_some());

    let (err2, _) = poll_headless_link_once(dir.path(), &resolved_url, &ticket.request_id, None)
        .await
        .expect_err("503 is transient");
    assert_eq!(err2, "CONNECT_TRANSIENT");
    assert!(PendingHeadlessRequest::load(dir.path()).is_some());

    // An "approved" reply missing the link token or with an invalid issuer SPKI must not link
    // the host and must keep the pending ticket for the next poll.
    let (err3, _) = poll_headless_link_once(dir.path(), &resolved_url, &ticket.request_id, None)
        .await
        .expect_err("incomplete approval rejected");
    assert_eq!(err3, "CONNECT_PROTOCOL_ERROR");
    assert!(PendingHeadlessRequest::load(dir.path()).is_some());
    assert!(!ConnectConfigFile::load_or_default(dir.path()).linked);
    assert_eq!(links_recorded(), 0);

    // Subsequent approval completes linking, clears pending file, and caches /v1/meta appPublicUrl
    let approved = poll_headless_link_once(
        dir.path(),
        &resolved_url,
        &ticket.request_id,
        Some("Headless Box"),
    )
    .await
    .expect("approved")
    .expect("status present");
    assert!(approved.linked);
    assert!(PendingHeadlessRequest::load(dir.path()).is_none());
    assert_eq!(links_recorded(), 1);
    assert!(is_linked_connect_app_origin("https://app-custom.usetroupe.dev"));

    unlink_host(dir.path()).await.unwrap();
    assert!(!is_linked_connect_app_origin("https://app-custom.usetroupe.dev"));
}

#[tokio::test]
async fn connect_api_blocks_legacy_bearer_management_and_excludes_archived_scaffolding_paths() {
    use axum::extract::{ConnectInfo, State};
    use axum::http::HeaderMap;
    use std::net::SocketAddr;
    use crate::acp::AcpManager;
    use crate::web::auth::{WebAuth, WebAuthToken};
    use crate::web::connect_api::{
        is_within_linked_connect_scaffolding_workspace, post_settings,
    };
    use crate::web::connection_runtime::ConnectionRuntime;
    use crate::web::project_registry::ProjectSummary;
    use crate::web::sink::WsRelaySink;
    use crate::web::ws::{AppState, HistoryMode};

    let tmp = TempDir::new().unwrap();
    let state_dir = tmp.path().join("state");
    let ws_root = tmp.path().join("workspace-projects");
    std::fs::create_dir_all(&state_dir).unwrap();
    std::fs::create_dir_all(&ws_root).unwrap();

    let pty = crate::web::test_pty_manager();
    let registry = Arc::new(ProjectRegistry::new());
    let web_auth = Arc::new(WebAuth::new(
        WebAuthToken::new("legacy_shared_bearer_secret_token_00112233").unwrap(),
    ));
    web_auth.set_host_local_credential(
        WebAuthToken::new("host_local_owner_secret_998877_00112233").unwrap(),
    );

    let app_state = AppState {
        terminal_events: pty.terminal_events(),
        cwd_tracker: pty.cwd_tracker(),
        git_tracker: pty.git_tracker(),
        exit_code_tracker: pty.exit_code_tracker(),
        acp: Arc::new(AcpManager::new(vec![])),
        pty,
        relay: Arc::new(WsRelaySink::new()),
        registry: Arc::clone(&registry),
        history_mode: HistoryMode::LiveOnly,
        acp_catalog: None,
        acp_install: None,
        store: None,
        allow_remote_writes: true,
        shared_live_writes_denied: false,
        pending_oauth_flows: Arc::new(parking_lot::RwLock::new(std::collections::HashMap::new())),
        oauth_base_url: "http://127.0.0.1".into(),
        web_auth: Some(web_auth),
        server_admin: None,
        connections: ConnectionRuntime::default().with_remote_auth_dir(state_dir.clone()),
    };

    // Remote legacy bearer caller (no DevicePrincipal extension) under --allow-remote-writes -> FORBIDDEN
    let remote_peer: SocketAddr = "203.0.113.9:51234".parse().unwrap();
    let Json(refused) = post_settings(
        State(app_state.clone()),
        ConnectInfo(remote_peer),
        HeaderMap::new(),
        None,
        Json(UpdateConnectSettingsInput {
            display_name: Some("Pwned".into()),
            ..Default::default()
        }),
    )
    .await;
    assert!(!refused.success);
    assert_eq!(refused.code.as_deref(), Some("DEVICE_MANAGEMENT_FORBIDDEN"));

    // Host-local loopback caller with x-troupe-host-local proof -> ALLOWED
    let loopback_peer: SocketAddr = "127.0.0.1:51235".parse().unwrap();
    let mut local_headers = HeaderMap::new();
    local_headers.insert(
        troupe_protocol::HOST_LOCAL_HEADER,
        "host_local_owner_secret_998877_00112233".parse().unwrap(),
    );
    let Json(allowed) = post_settings(
        State(app_state.clone()),
        ConnectInfo(loopback_peer),
        local_headers,
        None,
        Json(UpdateConnectSettingsInput {
            display_name: Some("Trusted Owner".into()),
            workspace_root: Some(ws_root.to_string_lossy().into_owned()),
            ..Default::default()
        }),
    )
    .await;
    assert!(allowed.success);

    // Mark linked and verify scaffolding boundary rules
    let mut cfg = ConnectConfigFile::load_or_default(&state_dir);
    cfg.linked = true;
    cfg.workspace_root = ws_root.to_string_lossy().into_owned();
    cfg.save(&state_dir).unwrap();

    let canon_ws = std::fs::canonicalize(&ws_root).unwrap();
    let scaffold_child = canon_ws.join("new-app");
    let archived_dir = canon_ws.join("archived-app");
    std::fs::create_dir_all(&archived_dir).unwrap();
    registry.upsert(ProjectSummary {
        id: "proj-archived".into(),
        name: "archived-app".into(),
        color: "blue".into(),
        path: Some(archived_dir.to_string_lossy().into_owned()),
        is_archived: true,
        is_default: false,
    });

    use axum::Extension;
    use crate::web::auth::challenge::register_signed_test_device;
    use crate::web::auth::principal::{DevicePrincipal, RemoteAuth};
    use crate::web::auth::registry::{Access, Approval};
    use crate::web::capabilities::{ws_requirement, Requirement};
    use crate::web::connect_api::post_github_repos;

    assert_eq!(
        ws_requirement("connect.github_repos"),
        Requirement::Write,
        "connect.github_repos enumerates host gh credentials and must not be View-level"
    );

    let Json(repos_legacy_refused) = post_github_repos(
        State(app_state.clone()),
        ConnectInfo(remote_peer),
        HeaderMap::new(),
        None,
    )
    .await;
    assert!(!repos_legacy_refused.success);
    assert_eq!(
        repos_legacy_refused.code.as_deref(),
        Some("DEVICE_MANAGEMENT_FORBIDDEN")
    );

    register_signed_test_device(&state_dir, "viewer-phone", "viewer-cred-1", Approval::Approved);
    RemoteAuth::shared(state_dir.clone())
        .unwrap()
        .approve("viewer-phone", Access::ViewOnly)
        .unwrap();
    let Json(repos_viewer_refused) = post_github_repos(
        State(app_state.clone()),
        ConnectInfo(remote_peer),
        HeaderMap::new(),
        Some(Extension(DevicePrincipal::Device {
            device_id: "viewer-phone".into(),
            access: Access::ViewOnly,
            approval: Approval::Approved,
        })),
    )
    .await;
    assert!(!repos_viewer_refused.success);
    assert_eq!(
        repos_viewer_refused.code.as_deref(),
        Some("DEVICE_MANAGEMENT_FORBIDDEN")
    );

    assert!(
        !is_within_linked_connect_scaffolding_workspace(&app_state, &canon_ws),
        "workspace_root itself must not be exempted"
    );
    assert!(
        is_within_linked_connect_scaffolding_workspace(&app_state, &scaffold_child),
        "strict non-archived child under workspace_root is allowed for scaffolding"
    );
    assert!(
        !is_within_linked_connect_scaffolding_workspace(
            &app_state,
            &std::fs::canonicalize(&archived_dir).unwrap().join("README.md")
        ),
        "archived project inside workspace_root must not be exempted"
    );
}

#[test]
fn superseded_headless_request_is_not_cleared_by_a_stale_poll() {
    let dir = TempDir::new().unwrap();
    PendingHeadlessRequest {
        version: 1,
        connect_url: "https://connect.usetroupe.dev".into(),
        request_id: "req-b".into(),
        code: "123456".into(),
        target_github_login: Some("gnoviawan".into()),
        link_url: None,
        display_name: None,
        expires_at_ms: now_ms() + 60_000,
    }
    .save(dir.path())
    .unwrap();
    assert!(!clear_pending_headless_if_matching(dir.path(), "req-a"));
    assert_eq!(
        PendingHeadlessRequest::load(dir.path()).map(|p| p.request_id),
        Some("req-b".to_string())
    );
    assert!(clear_pending_headless_if_matching(dir.path(), "req-b"));
    assert!(PendingHeadlessRequest::load(dir.path()).is_none());
}

fn link_input(url: &str, workspaces: &TempDir, name: &str) -> LinkHostInput {
    LinkHostInput {
        session_token: "tcs_valid".into(),
        connect_url: Some(url.to_string()),
        display_name: None,
        e2ee_only: Some(true),
        workspace_root: Some(workspaces.path().join(name).to_string_lossy().into_owned()),
    }
}

fn issuer_spki() -> String {
    let dir = TempDir::new().unwrap();
    HostIdentity::load_or_create(dir.path(), "issuer").unwrap().public_spki
}

async fn start_scripted_link(me_spki: String, token: &'static str, link_spki: String) -> String {
    let app = Router::new()
        .route(
            "/v1/me",
            get(move || {
                let spki = me_spki.clone();
                async move {
                    Json(json!({
                        "user": { "githubUserId": 7 },
                        "activeHosts": 0,
                        "issuerPublicSpki": spki
                    }))
                }
            }),
        )
        .route(
            "/v1/hosts/link",
            post(move || {
                let spki = link_spki.clone();
                async move {
                    Json(json!({
                        "hostLinkToken": token,
                        "issuerPublicSpki": spki,
                        "githubUserId": 7,
                        "githubLogin": "gnoviawan",
                        "managedHostname": null,
                        "managedTunnelToken": null,
                        "entitlement": { "plan": "free", "maxHosts": 3 }
                    }))
                }
            }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    url
}

#[tokio::test]
async fn link_host_rejects_blank_tokens_and_invalid_issuer_keys_but_keeps_the_me_fallback() {
    let workspaces = TempDir::new().unwrap();
    let valid = issuer_spki();

    let blank_token = start_scripted_link(valid.clone(), "   ", valid.clone()).await;
    let dir = TempDir::new().unwrap();
    let (code, _) = link_host(dir.path(), None, link_input(&blank_token, &workspaces, "a"))
        .await
        .expect_err("blank host link token must not link");
    assert_eq!(code, "CONNECT_PROTOCOL_ERROR");
    assert!(!ConnectConfigFile::load_or_default(dir.path()).linked);

    let bad_keys = start_scripted_link("not-a-key".into(), "thl_ok", "also-not-a-key".into()).await;
    let dir = TempDir::new().unwrap();
    let (code, _) = link_host(dir.path(), None, link_input(&bad_keys, &workspaces, "b"))
        .await
        .expect_err("invalid issuer keys must not link");
    assert_eq!(code, "CONNECT_PROTOCOL_ERROR");
    assert!(!ConnectConfigFile::load_or_default(dir.path()).linked);

    let me_fallback = start_scripted_link(valid.clone(), "thl_ok", String::new()).await;
    let dir = TempDir::new().unwrap();
    let status = link_host(dir.path(), None, link_input(&me_fallback, &workspaces, "c"))
        .await
        .expect("a valid /v1/me issuer key still links");
    assert!(status.linked);
    assert_eq!(ConnectConfigFile::load_or_default(dir.path()).issuer_public_spki, valid);
}

#[tokio::test]
async fn deferred_revocations_survive_linking_elsewhere_and_retry_against_their_origin() {
    let (mock_a, state_a) = start_mock_connect(5).await;
    let (mock_b, _state_b) = start_mock_connect(5).await;
    let dir = TempDir::new().unwrap();
    let workspaces = TempDir::new().unwrap();
    let host_id = HostIdentity::load_or_create(dir.path(), &default_host_display_name())
        .unwrap()
        .id;
    let deferred_a = PendingRemoteUnlink {
        connect_url: mock_a.clone(),
        host_id: host_id.clone(),
        host_link_token: "thl_old_a".into(),
    };
    let superseded_b = PendingRemoteUnlink {
        connect_url: mock_b.clone(),
        host_id,
        host_link_token: "thl_old_b".into(),
    };
    ConnectConfigFile {
        pending_unlinks: vec![deferred_a.clone(), superseded_b],
        ..Default::default()
    }
    .save(dir.path())
    .unwrap();

    link_host(dir.path(), None, link_input(&mock_b, &workspaces, "ws"))
        .await
        .expect("links to B");
    let cfg = ConnectConfigFile::load(dir.path()).unwrap().unwrap();
    assert!(cfg.linked);
    assert_eq!(cfg.pending_unlinks, vec![deferred_a], "A's revocation must outlive the link to B");
    assert!(!state_a.lock().unlinked);

    assert!(retry_pending_unlink(dir.path()).await);
    assert!(state_a.lock().unlinked, "retry targets A's own origin");
    let cfg = ConnectConfigFile::load(dir.path()).unwrap().unwrap();
    assert!(cfg.linked);
    assert!(cfg.pending_unlinks.is_empty());
}

#[tokio::test]
async fn unlink_reports_failure_when_the_pending_ticket_cannot_be_removed() {
    let dir = TempDir::new().unwrap();
    ConnectConfigFile::default().save(dir.path()).unwrap();
    std::fs::create_dir(dir.path().join("remote/connect_pending_request.json")).unwrap();
    let (code, _) = unlink_host(dir.path())
        .await
        .expect_err("an undeleted ticket is not a cancellation");
    assert_eq!(code, "CONNECT_PENDING_CANCEL_INCOMPLETE");
}

#[tokio::test]
async fn unlinking_clears_end_to_end_encrypted_only_so_a_web_address_can_start_again() {
    let dir = TempDir::new().unwrap();
    ConnectConfigFile {
        linked: true,
        e2ee_only: true,
        ..Default::default()
    }
    .save(dir.path())
    .unwrap();
    assert!(crate::remote::tunnel_config::public_address_blocked(dir.path()));

    let status = unlink_host(dir.path()).await.expect("unlink succeeds");

    assert!(!status.linked);
    assert!(!status.e2ee_only);
    assert!(!ConnectConfigFile::load(dir.path()).unwrap().unwrap().e2ee_only);
    assert!(!crate::remote::tunnel_config::public_address_blocked(dir.path()));
}

#[tokio::test]
async fn update_settings_refuses_to_overwrite_an_unreadable_configuration() {
    let dir = TempDir::new().unwrap();
    ConnectConfigFile::default().save(dir.path()).unwrap();
    let path = dir.path().join("remote/connect.json");
    std::fs::write(&path, b"{corrupt").unwrap();
    let (code, _) = update_settings(
        dir.path(),
        None,
        UpdateConnectSettingsInput {
            display_name: Some("Renamed".into()),
            ..Default::default()
        },
    )
    .await
    .expect_err("corrupt configuration must not be replaced");
    assert_eq!(code, "CONNECT_CONFIG_UNREADABLE");
    assert_eq!(std::fs::read(&path).unwrap(), b"{corrupt");
}

#[tokio::test]
async fn heartbeat_propagates_state_lock_failures_and_keeps_runtime_origins() {
    let app = Router::new().route(
        "/v1/hosts/heartbeat",
        post(|| async {
            Json(json!({
                "managedHostname": "h2.connect.usetroupe.dev",
                "managedTunnelToken": "cf_tun_new",
                "appPublicUrl": "https://app-heartbeat.usetroupe.dev"
            }))
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });

    let dir = TempDir::new().unwrap();
    ConnectConfigFile {
        linked: true,
        connect_url: url,
        host_link_token: Some("thl_hb".into()),
        ..Default::default()
    }
    .save(dir.path())
    .unwrap();
    std::fs::create_dir(dir.path().join("remote/connect.lock")).unwrap();

    send_heartbeat(dir.path(), None)
        .await
        .expect_err("a state lock failure must surface");
    assert!(!is_linked_connect_app_origin("https://app-heartbeat.usetroupe.dev"));
    assert!(ConnectConfigFile::load(dir.path()).unwrap().unwrap().managed_hostname.is_none());
}

#[tokio::test]
async fn update_settings_renames_the_device_trust_identity_too() {
    let dir = TempDir::new().unwrap();
    ConnectConfigFile::default().save(dir.path()).unwrap();
    let before = HostIdentity::load_or_create(dir.path(), "Troupe").unwrap();
    let status = update_settings(
        dir.path(),
        None,
        UpdateConnectSettingsInput {
            display_name: Some("  HOME ".into()),
            ..Default::default()
        },
    )
    .await
    .expect("rename saves");
    assert_eq!(status.display_name, "HOME");
    let after = HostIdentity::load_existing(dir.path()).unwrap();
    assert_eq!(after.display_name, "HOME");
    assert_eq!(after.id, before.id);
    assert_eq!(after.public_spki, before.public_spki);
}

async fn serve_host_requests(reply: (StatusCode, Value)) -> (String, Arc<Mutex<Option<Value>>>) {
    let seen = Arc::new(Mutex::new(None));
    let seen_for_route = Arc::clone(&seen);
    let app = Router::new().route(
        "/v1/host-requests",
        post(move |Json(body): Json<Value>| {
            *seen_for_route.lock() = Some(body);
            let reply = reply.clone();
            async move { (reply.0, Json(reply.1)) }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base_url = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    (base_url, seen)
}

#[tokio::test]
async fn untargeted_request_omits_the_login_and_saves_the_one_click_link() {
    let dir = TempDir::new().unwrap();
    let link = "https://app.usetroupe.dev/link?code=abcDEF123_-";
    let (base_url, seen) = serve_host_requests((
        StatusCode::OK,
        json!({
            "requestId": "req-link-1",
            "code": "111222",
            "expiresAtMs": now_ms() + 900_000,
            "linkCode": "abcDEF123_-",
            "linkUrl": link
        }),
    ))
    .await;

    let (_, ticket) = start_headless_link_request(dir.path(), Some(&base_url), None, Some("vps"))
        .await
        .expect("untargeted request created");

    assert_eq!(ticket.link_url.as_deref(), Some(link));
    let body = seen.lock().clone().expect("request body seen");
    assert!(
        body.get("targetGithubLogin").is_none(),
        "no login is sent: {body}"
    );
    let pending = PendingHeadlessRequest::load(dir.path()).expect("pending saved");
    assert_eq!(pending.target_github_login, None);
    assert_eq!(pending.link_url.as_deref(), Some(link));
}

#[tokio::test]
async fn untargeted_request_against_an_old_connect_server_asks_for_for() {
    let dir = TempDir::new().unwrap();
    let (base_url, _) = serve_host_requests((
        StatusCode::BAD_REQUEST,
        json!({ "error": "Invalid host request", "code": "INVALID_REQUEST" }),
    ))
    .await;

    let (code, msg) = start_headless_link_request(dir.path(), Some(&base_url), None, None)
        .await
        .expect_err("old server refuses a request without a login");
    assert_eq!(code, "CONNECT_NEEDS_TARGET");
    assert!(msg.contains("--for"));
    assert!(PendingHeadlessRequest::load(dir.path()).is_none());
}

#[tokio::test]
async fn targeted_request_against_an_old_connect_server_still_works_without_a_link() {
    let dir = TempDir::new().unwrap();
    let (base_url, seen) = serve_host_requests((
        StatusCode::OK,
        json!({ "requestId": "req-old", "code": "654321", "expiresAtMs": now_ms() + 120_000 }),
    ))
    .await;

    let (_, ticket) = start_headless_link_request(dir.path(), Some(&base_url), Some("octo"), None)
        .await
        .expect("targeted request created");
    assert_eq!(ticket.link_url, None);
    assert_eq!(ticket.code, "654321");
    assert_eq!(
        seen.lock()
            .clone()
            .and_then(|b| b.get("targetGithubLogin").cloned()),
        Some(json!("octo"))
    );
}

#[tokio::test]
async fn a_link_url_that_is_not_http_is_never_printed() {
    let dir = TempDir::new().unwrap();
    let (base_url, _) = serve_host_requests((
        StatusCode::OK,
        json!({
            "requestId": "req-bad",
            "code": "111222",
            "expiresAtMs": now_ms() + 900_000,
            "linkUrl": "javascript:alert(1)\u{1b}[2J"
        }),
    ))
    .await;

    let (code, _) = start_headless_link_request(dir.path(), Some(&base_url), None, None)
        .await
        .expect_err("an unusable link is refused");
    assert_eq!(code, "CONNECT_PROTOCOL_ERROR");
}

async fn serve_heartbeat(reply: (StatusCode, Value)) -> String {
    let app = Router::new().route(
        "/v1/hosts/heartbeat",
        post(move || {
            let reply = reply.clone();
            async move { (reply.0, Json(reply.1)) }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    url
}

fn linked_to(dir: &TempDir, url: &str) {
    ConnectConfigFile {
        linked: true,
        connect_url: url.to_string(),
        host_link_token: Some("thl_forgotten".into()),
        ..Default::default()
    }
    .save(dir.path())
    .unwrap();
}

#[tokio::test]
async fn heartbeat_404_host_not_linked_marks_the_link_lost() {
    let url = serve_heartbeat((
        StatusCode::NOT_FOUND,
        json!({ "error": "Host not linked", "code": "HOST_NOT_LINKED" }),
    ))
    .await;
    let dir = TempDir::new().unwrap();
    linked_to(&dir, &url);

    let err = send_heartbeat(dir.path(), None).await.expect_err("Connect forgot the host");
    assert_eq!(err, HeartbeatError::HostNotLinked);
    assert_eq!(*runtime_for_dir(dir.path()).link_health.lock(), LinkHealth::Lost { failed_beats: 1 });
    send_heartbeat(dir.path(), None).await.expect_err("still forgotten");
    assert_eq!(*runtime_for_dir(dir.path()).link_health.lock(), LinkHealth::Lost { failed_beats: 2 });

    let status = current_status(dir.path());
    assert!(status.linked);
    assert!(status.link_lost);
    assert_eq!(
        status.last_error.as_deref(),
        Some("Troupe Connect no longer has this computer linked. Link it again.")
    );
    let wire = serde_json::to_value(&status).unwrap();
    assert_eq!(wire["linkLost"], json!(true));

    unlink_host(dir.path()).await.ok();
    let status = current_status(dir.path());
    assert!(!status.link_lost);
    assert_eq!(status.last_error, None);
}

#[tokio::test]
async fn other_heartbeat_failures_keep_the_link_and_name_the_code() {
    let url = serve_heartbeat((
        StatusCode::UNAUTHORIZED,
        json!({ "error": "Invalid host token", "code": "HOST_TOKEN_INVALID" }),
    ))
    .await;
    let dir = TempDir::new().unwrap();
    linked_to(&dir, &url);

    let err = send_heartbeat(dir.path(), None).await.expect_err("refused");
    assert_eq!(
        err,
        HeartbeatError::Other("heartbeat returned HTTP 401 Unauthorized HOST_TOKEN_INVALID".into())
    );
    assert!(!current_status(dir.path()).link_lost);
}

#[tokio::test]
async fn a_successful_heartbeat_clears_a_lost_link() {
    let url = serve_heartbeat((StatusCode::OK, json!({}))).await;
    let dir = TempDir::new().unwrap();
    linked_to(&dir, &url);
    let rt = runtime_for_dir(dir.path());
    *rt.link_health.lock() = LinkHealth::Lost { failed_beats: 3 };
    *rt.last_error.lock() = Some(LINK_LOST_MESSAGE.into());

    send_heartbeat(dir.path(), None).await.expect("Connect knows the host again");
    let status = current_status(dir.path());
    assert!(!status.link_lost);
    assert_eq!(status.last_error, None);
}

#[tokio::test]
async fn a_lost_link_is_visible_to_another_process_until_relinked() {
    let url = serve_heartbeat((
        StatusCode::NOT_FOUND,
        json!({ "error": "Host not linked", "code": "HOST_NOT_LINKED" }),
    ))
    .await;
    let dir = TempDir::new().unwrap();
    linked_to(&dir, &url);
    send_heartbeat(dir.path(), None).await.expect_err("Connect forgot the host");

    // `troupe-server connect status` runs in its own process with a fresh runtime.
    *runtime_for_dir(dir.path()).link_health.lock() = LinkHealth::Healthy;
    assert!(current_status(dir.path()).link_lost);

    unlink_host(dir.path()).await.ok();
    linked_to(&dir, &url);
    assert!(!current_status(dir.path()).link_lost);
}

#[tokio::test]
async fn a_host_not_linked_reply_for_a_replaced_token_does_not_mark_the_new_link_lost() {
    let dir = TempDir::new().unwrap();
    // A relink stored a new token while the old token's heartbeat was in flight.
    ConnectConfigFile {
        linked: true,
        connect_url: "https://connect.example".into(),
        host_link_token: Some("thl_fresh".into()),
        ..Default::default()
    }
    .save(dir.path())
    .unwrap();

    assert!(!record_host_not_linked(dir.path(), "thl_forgotten", "https://connect.example"));
    assert_eq!(*runtime_for_dir(dir.path()).link_health.lock(), LinkHealth::Healthy);
    let status = current_status(dir.path());
    assert!(!status.link_lost);
    assert_eq!(status.last_error, None);

    assert!(record_host_not_linked(dir.path(), "thl_fresh", "https://connect.example"));
    assert!(current_status(dir.path()).link_lost);
}

#[tokio::test]
async fn a_headless_relink_clears_a_lost_link() {
    let issuer_dir = TempDir::new().unwrap();
    let issuer_spki = crate::web::auth::identity::HostIdentity::load_or_create(issuer_dir.path(), "issuer")
        .expect("issuer identity")
        .public_spki;
    let app = Router::new().route(
        "/v1/host-requests/{id}",
        get(move || {
            let spki = issuer_spki.clone();
            async move {
                Json(json!({
                    "status": "approved",
                    "hostLinkToken": "thl_relinked",
                    "issuerPublicSpki": spki,
                    "githubUserId": 77,
                    "githubLogin": "octo"
                }))
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });

    let dir = TempDir::new().unwrap();
    linked_to(&dir, &url);
    mark_owner_link_reported(&dir);
    assert!(record_host_not_linked(dir.path(), "thl_forgotten", &url));
    // `troupe-server connect` relinks in its own process: only the on-disk marker says lost.
    *runtime_for_dir(dir.path()).link_health.lock() = LinkHealth::Healthy;
    assert!(current_status(dir.path()).link_lost);

    PendingHeadlessRequest {
        version: 1,
        connect_url: url.clone(),
        request_id: "req-relink".into(),
        code: "123456".into(),
        target_github_login: None,
        link_url: None,
        display_name: None,
        expires_at_ms: now_ms() + 120_000,
    }
    .save(dir.path())
    .unwrap();
    let status = poll_headless_link_once(dir.path(), &url, "req-relink", None)
        .await
        .expect("approved")
        .expect("status present");

    assert!(status.linked);
    assert!(!status.link_lost);
    assert_eq!(status.last_error, None);
    assert!(!current_status(dir.path()).link_lost);
    assert!(!owner_link_reported(&dir), "a new link is reported again");
}

#[tokio::test]
async fn linking_again_or_unlinking_lets_the_next_link_be_reported() {
    let spki = issuer_spki();
    let url = start_scripted_link(spki.clone(), "thl_ok", spki).await;
    let dir = TempDir::new().unwrap();
    let workspaces = TempDir::new().unwrap();
    linked_to(&dir, &url);
    mark_owner_link_reported(&dir);

    link_host(dir.path(), None, link_input(&url, &workspaces, "d"))
        .await
        .expect("linked");
    assert!(!owner_link_reported(&dir));

    mark_owner_link_reported(&dir);
    unlink_host(dir.path()).await.ok();
    assert!(!owner_link_reported(&dir));
}

#[tokio::test]
async fn a_computer_linked_before_the_event_existed_reports_its_owner_once() {
    let url = serve_heartbeat((StatusCode::OK, json!({ "ok": true, "ownerHash": OWNER_HASH }))).await;
    let dir = TempDir::new().unwrap();
    linked_to(&dir, &url);
    let config = dir.path().join("remote/connect.json");
    let last_write = || std::fs::metadata(&config).unwrap().modified().unwrap();
    let linked_at = last_write();

    let telemetry_dir = TempDir::new().unwrap();
    let telemetry = open_without_off_switch(telemetry_dir.path());
    let set = |usage| {
        telemetry
            .update(&ConsentChange { usage: Some(usage), noticed: Some(true), ..Default::default() })
            .unwrap();
    };
    let beat = || async { send_heartbeat_inner(dir.path(), None, Some(&telemetry)).await.expect("heartbeat") };

    send_heartbeat_inner(dir.path(), None, None).await.expect("no sender yet");
    beat().await;
    assert!(queued_names(&telemetry).is_empty(), "before the notice");
    set(Choice::Denied);
    beat().await;
    assert!(queued_names(&telemetry).is_empty(), "usage denied");
    assert!(!sender_woken(&telemetry).await);
    assert!(!owner_link_reported(&dir));
    assert_eq!(last_write(), linked_at, "a beat with nothing to report must not write");

    set(Choice::Granted);
    beat().await;
    assert_eq!(queued_names(&telemetry), vec!["install_owner_observed"]);
    assert!(sender_woken(&telemetry).await, "quitting before the next batch would lose the event for good");
    assert!(owner_link_reported(&dir));

    let reported_at = last_write();
    beat().await;
    assert_eq!(queued_names(&telemetry), vec!["install_owner_observed"], "once per link");
    assert_eq!(last_write(), reported_at, "a beat after the report must not write");
}

#[tokio::test]
async fn a_link_made_by_the_command_line_is_counted_once_by_the_running_server() {
    let spki = issuer_spki();
    let connect = start_scripted_link(spki.clone(), "thl_ok", spki).await;
    let beats = serve_heartbeat((StatusCode::OK, json!({ "ok": true }))).await;
    let workspaces = TempDir::new().unwrap();
    for (usage, counted) in [(Choice::Granted, vec!["connect_linked"]), (Choice::Denied, vec![])] {
        let dir = TempDir::new().unwrap();
        // Tests install no process-wide telemetry, like the command line.
        link_host(dir.path(), None, link_input(&connect, &workspaces, "d")).await.expect("linked");
        let mut cfg = ConnectConfigFile::load_or_default(dir.path());
        assert!(cfg.link_uncounted);
        cfg.connect_url = beats.clone();
        cfg.save(dir.path()).unwrap();

        let telemetry_dir = TempDir::new().unwrap();
        let telemetry = open_without_off_switch(telemetry_dir.path());
        telemetry
            .update(&ConsentChange { usage: Some(usage), noticed: Some(true), ..Default::default() })
            .unwrap();
        for _ in 0..2 {
            send_heartbeat_inner(dir.path(), None, Some(&telemetry)).await.expect("heartbeat");
        }

        assert_eq!(queued_names(&telemetry), counted);
        assert!(!ConnectConfigFile::load_or_default(dir.path()).link_uncounted);
    }
}

#[test]
fn a_late_reply_to_an_earlier_link_does_not_report_the_current_one() {
    let dir = TempDir::new().unwrap();
    linked_to(&dir, "https://connect.example");
    let telemetry_dir = TempDir::new().unwrap();
    let telemetry = open_without_off_switch(telemetry_dir.path());
    telemetry
        .update(&ConsentChange { usage: Some(Choice::Granted), noticed: Some(true), ..Default::default() })
        .unwrap();

    report_owner_link(dir.path(), "thl_replaced", "https://connect.example", Some(OWNER_HASH), Some(&telemetry));

    assert!(queued_names(&telemetry).is_empty());
    assert!(!owner_link_reported(&dir));
}
