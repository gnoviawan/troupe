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

    let status = link_host(
        dir1.path(),
        None,
        LinkHostInput {
            session_token: "tcs_valid".into(),
            connect_url: Some(mock_url.clone()),
            display_name: Some("Home Mac Studio".into()),
            e2ee_only: Some(false),
            workspace_root: None,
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
            workspace_root: None,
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
