use super::*;

fn policy(list: &str) -> OriginPolicy {
    OriginPolicy::parse_list(list).expect("origin list")
}

#[test]
fn missing_origin_is_allowed_on_state_changing_and_websocket_routes() {
    let policy = OriginPolicy::default();
    for (method, path) in [
        ("POST", "/fs/write"),
        ("PUT", "/projects/id"),
        ("PATCH", "/mcp-servers"),
        ("DELETE", "/projects/id"),
        ("GET", "/ws"),
        ("GET", "/terminal/ws"),
    ] {
        assert!(
            origin_allowed(method, path, None, Some("127.0.0.1:8080"), &policy),
            "{method} {path} without Origin must be allowed"
        );
        assert!(
            origin_allowed(method, path, Some("   "), Some("127.0.0.1:8080"), &policy),
            "{method} {path} with a blank Origin must be allowed"
        );
    }
}

#[test]
fn same_host_and_port_is_allowed() {
    let policy = OriginPolicy::default();
    assert!(origin_allowed(
        "POST",
        "/fs/write",
        Some("http://127.0.0.1:8080"),
        Some("127.0.0.1:8080"),
        &policy
    ));
    assert!(origin_allowed(
        "GET",
        "/terminal/ws",
        Some("HTTP://LocalHost:8080"),
        Some("localhost:8080"),
        &policy
    ));
    assert!(origin_allowed(
        "GET",
        "/ws",
        Some("https://127.0.0.1:8080"),
        Some("127.0.0.1:8080"),
        &policy
    ));
    assert!(origin_allowed(
        "POST",
        "/git/commit",
        Some("https://termul.example"),
        Some("termul.example"),
        &policy
    ));
    assert!(origin_allowed(
        "POST",
        "/git/commit",
        Some("https://termul.example:443"),
        Some("termul.example"),
        &policy
    ));
    assert!(origin_allowed(
        "GET",
        "/ws",
        Some("http://[::1]:8080"),
        Some("[::1]:8080"),
        &policy
    ));
}

#[test]
fn foreign_origin_is_rejected_on_websocket_and_state_changing_routes() {
    let policy = OriginPolicy::default();
    for (method, path) in [
        ("GET", "/ws"),
        ("GET", "/terminal/ws"),
        ("POST", "/fs/write"),
        ("DELETE", "/projects/abc"),
    ] {
        assert!(
            !origin_allowed(
                method,
                path,
                Some("http://evil.example"),
                Some("127.0.0.1:8080"),
                &policy
            ),
            "{method} {path} must reject a foreign origin"
        );
    }
    assert!(!origin_allowed(
        "POST",
        "/fs/write",
        Some("http://127.0.0.1:9999"),
        Some("127.0.0.1:8080"),
        &policy
    ));
    assert!(!origin_allowed(
        "GET",
        "/ws",
        Some("http://localhost:8080"),
        Some("127.0.0.1:8080"),
        &policy
    ));
    assert!(!origin_allowed(
        "POST",
        "/fs/write",
        Some("null"),
        Some("127.0.0.1:8080"),
        &policy
    ));
    assert!(!origin_allowed(
        "GET",
        "/terminal/ws",
        Some("http://127.0.0.1:8080/path"),
        Some("127.0.0.1:8080"),
        &policy
    ));
    assert!(!origin_allowed(
        "POST",
        "/fs/write",
        Some("http://127.0.0.1:8080"),
        None,
        &policy
    ));
}

#[test]
fn read_only_routes_ignore_a_foreign_origin() {
    let policy = OriginPolicy::default();
    assert!(origin_allowed(
        "GET",
        "/health",
        Some("http://evil.example"),
        Some("127.0.0.1:8080"),
        &policy
    ));
    assert!(origin_allowed(
        "GET",
        "/projects",
        Some("http://evil.example"),
        Some("127.0.0.1:8080"),
        &policy
    ));
    assert!(origin_allowed(
        "HEAD",
        "/fs/read",
        Some("null"),
        Some("127.0.0.1:8080"),
        &policy
    ));
}

#[test]
fn allowlisted_origin_is_accepted_when_host_does_not_match() {
    let policy = policy("https://public.example, https://other.example:8443");
    assert!(origin_allowed(
        "GET",
        "/ws",
        Some("https://public.example"),
        Some("127.0.0.1:8080"),
        &policy
    ));
    assert!(origin_allowed(
        "GET",
        "/terminal/ws",
        Some("https://other.example:8443"),
        Some("127.0.0.1:8080"),
        &policy
    ));
    assert!(origin_allowed(
        "POST",
        "/fs/mkdir",
        Some("HTTPS://Public.Example:443"),
        Some("127.0.0.1:8080"),
        &policy
    ));
    assert!(!origin_allowed(
        "POST",
        "/fs/mkdir",
        Some("http://public.example"),
        Some("127.0.0.1:8080"),
        &policy
    ));
    assert!(!origin_allowed(
        "GET",
        "/ws",
        Some("https://not-listed.example"),
        Some("127.0.0.1:8080"),
        &policy
    ));
}

#[test]
fn parse_list_canonicalizes_and_rejects_bad_entries() {
    let parsed = policy(" https://Example.COM:443 , http://127.0.0.1:8080 ");
    assert!(parsed.contains("https://example.com"));
    assert!(parsed.contains("http://127.0.0.1:8080"));
    assert_eq!(
        parsed.to_string(),
        "http://127.0.0.1:8080, https://example.com"
    );

    assert!(OriginPolicy::parse_list("*").is_err());
    assert!(OriginPolicy::parse_list("").is_err());
    assert!(OriginPolicy::parse_list("null").is_err());
    assert!(OriginPolicy::parse_list("https://example.com/app").is_err());
    assert!(OriginPolicy::parse_list("ftp://example.com").is_err());
}

#[test]
fn repeated_lists_merge() {
    let merged = policy("https://a.example").merge(policy("https://b.example"));
    assert!(merged.contains("https://a.example"));
    assert!(merged.contains("https://b.example"));
}

mod refusal_log {
    use axum::body::Body;
    use axum::http::Request;
    use axum::routing::any;
    use axum::Router;
    use tower::ServiceExt;

    use super::*;
    use crate::web::log_capture::capture_tracing;

    const TOKEN: &str = "0123456789abcdef0123456789abcdef";

    async fn refused_post(path: &str) -> (StatusCode, String) {
        let app = layer(
            Router::new().route("/{*rest}", any(|| async { StatusCode::OK })),
            OriginPolicy::default(),
        );
        let request = Request::builder()
            .method("POST")
            .uri(path)
            .header(header::HOST, "127.0.0.1:8080")
            .header(header::ORIGIN, "https://evil.example")
            .body(Body::empty())
            .expect("request");
        let (response, logged) = capture_tracing(async { app.oneshot(request).await }).await;
        (response.expect("response").status(), logged)
    }

    #[tokio::test]
    async fn a_refused_canvas_bundle_request_logs_no_token() {
        let (status, logged) = refused_post(&format!("/canvas/cv123/{TOKEN}/app.js")).await;

        assert_eq!(status, StatusCode::FORBIDDEN);
        assert!(logged.contains("rejected request origin"), "{logged}");
        assert!(
            logged.contains("/canvas/cv123/[redacted]/app.js"),
            "{logged}"
        );
        assert!(!logged.contains(TOKEN), "{logged}");
    }

    #[tokio::test]
    async fn a_refused_api_request_still_logs_its_path() {
        let (status, logged) = refused_post("/fs/write").await;

        assert_eq!(status, StatusCode::FORBIDDEN);
        assert!(logged.contains("/fs/write"), "{logged}");
    }

    #[tokio::test]
    async fn allowlisted_origin_receives_cors_headers_while_unlisted_does_not() {
        let app = layer(
            Router::new().route("/{*rest}", any(|| async { StatusCode::OK })),
            policy("https://app.usetroupe.dev"),
        );

        let preflight = Request::builder()
            .method("OPTIONS")
            .uri("/projects")
            .header(header::HOST, "127.0.0.1:8080")
            .header(header::ORIGIN, "https://app.usetroupe.dev")
            .body(Body::empty())
            .expect("preflight");
        let preflight_res = app.clone().oneshot(preflight).await.expect("response");
        assert_eq!(preflight_res.status(), StatusCode::NO_CONTENT);
        assert_eq!(
            preflight_res
                .headers()
                .get(header::ACCESS_CONTROL_ALLOW_ORIGIN)
                .and_then(|v| v.to_str().ok()),
            Some("https://app.usetroupe.dev")
        );
        assert!(preflight_res
            .headers()
            .get(header::ACCESS_CONTROL_ALLOW_HEADERS)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|h| h.contains("Idempotency-Key")));

        let get_unlisted = Request::builder()
            .method("GET")
            .uri("/health")
            .header(header::HOST, "127.0.0.1:8080")
            .header(header::ORIGIN, "https://evil.example")
            .body(Body::empty())
            .expect("get unlisted");
        let unlisted_res = app.oneshot(get_unlisted).await.expect("response");
        assert!(unlisted_res
            .headers()
            .get(header::ACCESS_CONTROL_ALLOW_ORIGIN)
            .is_none());
    }

    #[tokio::test]
    async fn linked_connect_app_origin_is_allowed_while_linked_and_denied_when_unlinked() {
        use crate::remote::connect_service::notify_config_changed;
        use crate::web::auth::connect_grant::ConnectConfigFile;

        let dir = tempfile::tempdir().unwrap();
        let custom_app_origin = "https://app-linked-test.usetroupe.dev";
        let app = layer(
            Router::new().route("/{*rest}", any(|| async { StatusCode::OK })),
            OriginPolicy::default(),
        );

        // Before linking, custom_app_origin is rejected on POST and WS
        assert!(!origin_allowed(
            "POST",
            "/projects/ensure-repo",
            Some(custom_app_origin),
            Some("127.0.0.1:8080"),
            &OriginPolicy::default()
        ));

        // Link host with pinned app_public_url
        let mut cfg = ConnectConfigFile {
            linked: true,
            connect_url: "https://connect.usetroupe.dev".into(),
            app_public_url: Some(custom_app_origin.into()),
            host_link_token: Some("thl_test".into()),
            ..Default::default()
        };
        cfg.save(dir.path()).unwrap();
        notify_config_changed(dir.path());

        assert!(origin_allowed(
            "POST",
            "/projects/ensure-repo",
            Some(custom_app_origin),
            Some("127.0.0.1:8080"),
            &OriginPolicy::default()
        ));
        assert!(origin_allowed(
            "GET",
            "/ws",
            Some("HTTPS://App-Linked-Test.UseTroupe.Dev:443"),
            Some("127.0.0.1:8080"),
            &OriginPolicy::default()
        ));

        let preflight = Request::builder()
            .method("OPTIONS")
            .uri("/projects/ensure-repo")
            .header(header::HOST, "127.0.0.1:8080")
            .header(header::ORIGIN, custom_app_origin)
            .body(Body::empty())
            .expect("preflight");
        let preflight_res = app.clone().oneshot(preflight).await.expect("response");
        assert_eq!(preflight_res.status(), StatusCode::NO_CONTENT);
        assert_eq!(
            preflight_res
                .headers()
                .get(header::ACCESS_CONTROL_ALLOW_ORIGIN)
                .and_then(|v| v.to_str().ok()),
            Some(custom_app_origin)
        );

        // Unlinking immediately revokes the origin allowance
        cfg.linked = false;
        cfg.app_public_url = None;
        cfg.save(dir.path()).unwrap();
        notify_config_changed(dir.path());

        assert!(!origin_allowed(
            "POST",
            "/projects/ensure-repo",
            Some(custom_app_origin),
            Some("127.0.0.1:8080"),
            &OriginPolicy::default()
        ));
    }
}
