use super::*;
use axum::{body::Body, http::Request as HttpRequest, routing::get};
use tower::ServiceExt;
use crate::web::auth::{
    challenge::{now, register_signed_test_device, TestClientKey},
    principal::{DevicePrincipal, RemoteAuth},
    registry::{Access, Approval, DeviceRegistry},
    WebAuthToken,
};

fn token(auth: &WebAuth, dir: &std::path::Path, id: &str) -> String {
    let device = register_signed_test_device(dir, id, &format!("test-credential-{id}"), Approval::Approved);
    let mut challenge = auth.sessions.challenge(dir.into()).unwrap();
    challenge["carrier"] = serde_json::json!("http");
    let mut proof = device.payload(&challenge);
    proof["nonce"] = challenge["nonce"].clone();
    auth.sessions.issue(&proof).unwrap()["session"].as_str().unwrap().into()
}
fn request(method: &str, token: &str) -> HttpRequest<Body> {
    let mut request = HttpRequest::builder().method(method).uri("/fs/test")
        .header("authorization", format!("Bearer {token}"))
        .body(Body::empty()).unwrap();
    request.extensions_mut().insert(ConnectInfo("192.0.2.1:8080".parse::<SocketAddr>().unwrap()));
    request
}

#[tokio::test]
async fn sessions_read_write_revoke_and_preserve_legacy() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("file");
    std::fs::write(&path, "before").unwrap();
    let auth = Arc::new(WebAuth::new(WebAuthToken::new("legacy-bearer").unwrap()));
    let live = RemoteAuth::shared(dir.path().into()).unwrap();
    let full = token(&auth, dir.path(), "full");
    let viewer = token(&auth, dir.path(), "viewer");
    live.approve("viewer", Access::ViewOnly).unwrap();
    let read = path.clone();
    let write = path.clone();
    let router = maybe_gate_api(Some(auth.clone()), None, capabilities::WriteFlags { allow_remote_writes: true, shared_live_writes_denied: false }, Router::new().route("/fs/test", get(move || async move { std::fs::read_to_string(read).unwrap() }).post(move || async move { std::fs::write(write, "after").unwrap(); "written" })));
    assert_eq!(router.clone().oneshot(request("GET", &viewer)).await.unwrap().status(), StatusCode::OK);
    assert_eq!(router.clone().oneshot(request("POST", &viewer)).await.unwrap().status(), StatusCode::FORBIDDEN);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "before");
    assert_eq!(router.clone().oneshot(request("POST", &full)).await.unwrap().status(), StatusCode::OK);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "after");
    live.revoke("full").unwrap();
    let response = router.clone().oneshot(request("GET", &full)).await.unwrap();
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    let bytes = axum::body::to_bytes(response.into_body(), 4096).await.unwrap();
    assert_eq!(serde_json::from_slice::<serde_json::Value>(&bytes).unwrap()["code"], "DEVICE_REVOKED");
    assert_eq!(router.clone().oneshot(request("GET", &viewer)).await.unwrap().status(), StatusCode::OK);
    let mut legacy = request("POST", "legacy-bearer");
    legacy.headers_mut().insert(troupe_protocol::HOST_LOCAL_HEADER, "host-proof".parse().unwrap());
    auth.set_host_local_credential(WebAuthToken::new("host-proof").unwrap());
    assert_eq!(router.oneshot(legacy).await.unwrap().status(), StatusCode::OK);
    assert!(auth.accepts_host_local("host-proof"));
}

#[test]
fn policy_off_refuses_remote_session_admission() {
    assert_eq!(session_admission("192.0.2.1:8080".parse().unwrap(), false, host_policy::RemotePolicy::Off), Err("REMOTE_POLICY_OFF"));
    assert!(!host_policy::token_auth_allowed_for_origin(
        "192.0.2.1:8080".parse().unwrap(), false, host_policy::RemotePolicy::Off,
    ));
    assert!(!host_policy::token_auth_allowed_for_origin(
        "127.0.0.1:8080".parse().unwrap(), true, host_policy::RemotePolicy::Off,
    ));
    assert!(host_policy::token_auth_allowed_for_origin(
        "127.0.0.1:8080".parse().unwrap(), false, host_policy::RemotePolicy::Off,
    ));
}

#[test]
fn post_queries_remain_read_only_and_unknown_posts_require_write_access() {
    assert!(!is_write_request(&axum::http::Method::POST, "/git/status"));
    assert!(!is_write_request(&axum::http::Method::POST, "/github/item"));
    assert!(!is_write_request(&axum::http::Method::POST, "/html-preview/alone"));
    assert!(is_write_request(&axum::http::Method::POST, "/fs/write"));
    assert!(is_write_request(&axum::http::Method::POST, "/canvas/read-document"));
    assert!(is_write_request(&axum::http::Method::POST, "/new-route"));
    assert!(is_write_request(&axum::http::Method::POST, "/search/cancel"));
}

#[tokio::test]
async fn ungated_host_bootstraps_sessions_without_requiring_legacy_token() {
    let dir = tempfile::tempdir().unwrap();
    let router = maybe_gate_api(None, Some(dir.path().into()), capabilities::WriteFlags {
        allow_remote_writes: false, shared_live_writes_denied: false,
    }, Router::new().route("/fs/test", get(|| async { "readable" })));
    let read = router.clone().oneshot(HttpRequest::builder().uri("/fs/test").body(Body::empty()).unwrap()).await.unwrap();
    assert_eq!(read.status(), StatusCode::OK);
    let challenge = router.oneshot(HttpRequest::builder().method("POST").uri("/api/auth/session/challenge").body(Body::empty()).unwrap()).await.unwrap();
    assert_eq!(challenge.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(challenge.into_body(), 4096).await.unwrap();
    let value: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(value["nonce"].as_str().unwrap().len(), 75);
}

#[tokio::test]
async fn socket_authority_directory_wins_over_legacy_token_directory() {
    let legacy = tempfile::tempdir().unwrap();
    let remote = tempfile::tempdir().unwrap();
    let auth = Arc::new(WebAuth::new(WebAuthToken::new("legacy-token").unwrap()));
    auth.challenge_dir.set(legacy.path().into()).unwrap();
    let expected = RemoteAuth::shared(remote.path().into()).unwrap();
    let router = maybe_gate_api(Some(auth), Some(remote.path().into()), capabilities::WriteFlags {
        allow_remote_writes: false, shared_live_writes_denied: true,
    }, Router::new());
    let response = router.oneshot(HttpRequest::builder().method("POST").uri("/api/auth/session/challenge").body(Body::empty()).unwrap()).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(response.into_body(), 4096).await.unwrap();
    let value: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(value["hostId"], expected.host().id);
    assert!(!legacy.path().join("remote/identity.json").exists());
}

#[tokio::test]
async fn session_post_policy_off_returns_typed_refusal() {
    let auth = Arc::new(WebAuth::new(WebAuthToken::new("legacy").unwrap()));
    let state = (auth, capabilities::WriteFlags { allow_remote_writes: true, shared_live_writes_denied: false }, true, None);
    let app = Router::new().route("/api/auth/session", axum::routing::post(|| async { "unreachable" }))
        .layer(middleware::from_fn_with_state(state, |state, request, next| async move {
            web_auth_gate_with_policy(state, request, next, host_policy::RemotePolicy::Off).await
        }));
    let mut req = HttpRequest::builder().method("POST").uri("/api/auth/session").body(Body::from("{}")).unwrap();
    req.extensions_mut().insert(ConnectInfo("192.0.2.1:8080".parse::<SocketAddr>().unwrap()));
    let response = app.oneshot(req).await.unwrap();
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    let bytes = axum::body::to_bytes(response.into_body(), 4096).await.unwrap();
    assert_eq!(serde_json::from_slice::<serde_json::Value>(&bytes).unwrap()["code"], "REMOTE_POLICY_OFF");
}

#[tokio::test]
async fn refusal_log_attributes_method_credential_proxy_and_client() {
    let auth = Arc::new(WebAuth::new(WebAuthToken::new("legacy").unwrap()));
    let router = maybe_gate_api(
        Some(auth),
        None,
        capabilities::WriteFlags { allow_remote_writes: true, shared_live_writes_denied: false },
        Router::new().route("/log/frontend-error", axum::routing::post(|| async { "unreachable" })),
    );
    let make_request = |authorization: Option<&str>| {
        let mut builder = HttpRequest::builder()
            .method("POST")
            .uri("/log/frontend-error")
            .header("user-agent", "TroupeTest/1.0 (attribution test)")
            .header("cf-connecting-ip", "203.0.113.8");
        if let Some(value) = authorization {
            builder = builder.header("authorization", value);
        }
        let mut req = builder.body(Body::empty()).unwrap();
        req.extensions_mut()
            .insert(ConnectInfo("192.0.2.1:8080".parse::<SocketAddr>().unwrap()));
        req
    };

    let (statuses, logs) = crate::web::log_capture::capture_tracing(async move {
        let first = router.clone().oneshot(make_request(None)).await.unwrap().status();
        let second = router
            .oneshot(make_request(Some("Bearer secret-bearer")))
            .await
            .unwrap()
            .status();
        (first, second)
    })
    .await;

    assert_eq!(statuses, (StatusCode::UNAUTHORIZED, StatusCode::UNAUTHORIZED));
    assert!(logs.contains("web auth gate refused API request"), "{logs}");
    assert!(logs.contains("method=POST"), "{logs}");
    assert!(logs.contains("credential=none"), "{logs}");
    assert!(logs.contains("credential=unknown_bearer"), "{logs}");
    assert!(logs.contains("proxied=true"), "{logs}");
    assert!(logs.contains("client=TroupeTest/1.0"), "{logs}");
    assert!(!logs.contains("secret-bearer"), "{logs}");
}

#[tokio::test]
async fn canvas_document_read_requires_full_control() {
    let dir = tempfile::tempdir().unwrap();
    let auth = Arc::new(WebAuth::new(WebAuthToken::new("legacy").unwrap()));
    let live = RemoteAuth::shared(dir.path().into()).unwrap();
    let full = token(&auth, dir.path(), "full");
    let viewer = token(&auth, dir.path(), "viewer");
    live.approve("viewer", Access::ViewOnly).unwrap();
    let app = maybe_gate_api(Some(auth), None, capabilities::WriteFlags { allow_remote_writes: true, shared_live_writes_denied: false }, Router::new().route("/canvas/read-document", axum::routing::post(|| async { "allowed" })));
    for (bearer, expected) in [(viewer, StatusCode::FORBIDDEN), (full, StatusCode::OK)] {
        let mut req = request("POST", &bearer);
        *req.uri_mut() = "/canvas/read-document".parse().unwrap();
        assert_eq!(app.clone().oneshot(req).await.unwrap().status(), expected);
    }
}

#[tokio::test]
async fn proxied_loopback_http_pairing_redemption_respects_write_policy() {
    for (header, allow_remote_writes, shared_live_writes_denied, expected_access) in [
        (Some("cf-connecting-ip"), false, false, Access::ViewOnly),
        (Some("x-forwarded-for"), false, false, Access::ViewOnly),
        (Some("cf-connecting-ip"), true, false, Access::FullControl),
        (Some("cf-connecting-ip"), true, true, Access::ViewOnly),
        (None, false, false, Access::FullControl),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let auth = Arc::new(WebAuth::new(WebAuthToken::new("legacy-bearer").unwrap()));
        let live = RemoteAuth::shared(dir.path().into()).unwrap();
        let grant = live
            .create_pairing(
                &DevicePrincipal::HostLocal {
                    device_id: "host-local".into(),
                },
                Access::FullControl,
                now(),
                host_policy::RemotePolicy::Unrestricted,
            )
            .unwrap();
        let router = maybe_gate_api(
            Some(auth),
            Some(dir.path().into()),
            capabilities::WriteFlags {
                allow_remote_writes,
                shared_live_writes_denied,
            },
            Router::new(),
        );
        let mut challenge_req = HttpRequest::builder()
            .method("POST")
            .uri("/api/auth/session/challenge")
            .body(Body::empty())
            .unwrap();
        if let Some(name) = header {
            challenge_req
                .headers_mut()
                .insert(name, "203.0.113.7".parse().unwrap());
        }
        challenge_req
            .extensions_mut()
            .insert(ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 4321))));
        let challenge_res = router.clone().oneshot(challenge_req).await.unwrap();
        assert_eq!(challenge_res.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(challenge_res.into_body(), 4096)
            .await
            .unwrap();
        let mut challenge: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        challenge["carrier"] = serde_json::json!("http");

        let key = TestClientKey::new();
        let mut proof = key.payload(
            &challenge,
            "pairingCode",
            &grant.code,
            Some("http-pairing-client"),
        );
        proof["nonce"] = challenge["nonce"].clone();
        let mut session_req = HttpRequest::builder()
            .method("POST")
            .uri("/api/auth/session")
            .header("content-type", "application/json")
            .body(Body::from(proof.to_string()))
            .unwrap();
        if let Some(name) = header {
            session_req
                .headers_mut()
                .insert(name, "203.0.113.7".parse().unwrap());
        }
        session_req
            .extensions_mut()
            .insert(ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 4321))));
        let session_res = router.oneshot(session_req).await.unwrap();
        assert_eq!(session_res.status(), StatusCode::OK);

        let registry = DeviceRegistry::load(dir.path()).unwrap();
        assert_eq!(registry.devices.len(), 1);
        assert_eq!(
            registry.devices[0].access,
            expected_access,
            "header={header:?} allow={allow_remote_writes} denied={shared_live_writes_denied}"
        );
    }
}

#[tokio::test]
async fn only_a_session_whose_device_may_not_approve_is_marked() {
    let dir = tempfile::tempdir().unwrap();
    let auth = Arc::new(WebAuth::new(WebAuthToken::new("legacy").unwrap()));
    auth.set_host_local_credential(WebAuthToken::new("host-proof").unwrap());
    let live = RemoteAuth::shared(dir.path().into()).unwrap();
    let on = token(&auth, dir.path(), "on");
    let off = token(&auth, dir.path(), "off");
    live.registry.write().set_can_approve(dir.path(), "off", false).unwrap();
    let router = maybe_gate_api(
        Some(auth),
        None,
        capabilities::WriteFlags { allow_remote_writes: true, shared_live_writes_denied: false },
        Router::new().route("/fs/test", get(|request: Request| async move {
            if request.extensions().get::<ApprovingOff>().is_some() { "off" } else { "on" }
        })),
    );
    for (bearer, peer, proof, expected) in [
        (on.as_str(), "192.0.2.1:8080", false, "on"),
        ("legacy", "192.0.2.1:8080", false, "on"),
        (off.as_str(), "192.0.2.1:8080", false, "off"),
        (off.as_str(), "192.0.2.1:8080", true, "off"),
        (off.as_str(), "127.0.0.1:8080", false, "off"),
        // The host's own app.
        (off.as_str(), "127.0.0.1:8080", true, "on"),
    ] {
        let mut req = request("GET", bearer);
        req.extensions_mut().insert(ConnectInfo(peer.parse::<SocketAddr>().unwrap()));
        if proof {
            req.headers_mut().insert(troupe_protocol::HOST_LOCAL_HEADER, "host-proof".parse().unwrap());
        }
        let response = router.clone().oneshot(req).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(response.into_body(), 64).await.unwrap();
        assert_eq!(&bytes[..], expected.as_bytes(), "{peer} proof={proof}");
    }
}
