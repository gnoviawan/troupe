use super::connect_http::{
    check_resolved_addrs, is_public_ip, pin_public_addresses, remaining_time,
    response_cap_for_path, send_connect_request, validate_connect_origin, validate_connect_path,
    validate_connect_request, validate_fixture_request, ConnectHttpRequest, ConnectOriginPolicy,
    OriginTrust, PinnedHost, ValidatedConnectRequest, DEFAULT_TIMEOUT_MS,
    MAX_LIST_RESPONSE_BODY_BYTES, MAX_REQUEST_BODY_BYTES, MAX_RESPONSE_BODY_BYTES, MAX_TIMEOUT_MS,
};
use crate::web::auth::connect_grant::ConnectConfigFile;
use std::collections::BTreeMap;
use std::net::{IpAddr, SocketAddr};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

fn request(connect_url: &str, path: &str, method: &str) -> ConnectHttpRequest {
    ConnectHttpRequest {
        connect_url: connect_url.to_string(),
        path: path.to_string(),
        method: method.to_string(),
        body: None,
        headers: BTreeMap::new(),
        timeout_ms: None,
    }
}

fn validate(
    req: &ConnectHttpRequest,
) -> Result<ValidatedConnectRequest, super::connect_http::ConnectHttpError> {
    validate_connect_request(req, &ConnectOriginPolicy::default())
}

/// Validate a request to an `http://127.0.0.1` socket fixture. Release builds
/// refuse HTTP loopback origins (see `accepts_http_loopback_only_in_debug_builds`),
/// so socket tests skip only the origin policy and keep every other check.
fn fixture(req: &ConnectHttpRequest) -> ValidatedConnectRequest {
    validate_fixture_request(req).unwrap()
}

fn origin_trust(raw: &str, policy: &ConnectOriginPolicy) -> Result<OriginTrust, &'static str> {
    validate_connect_origin(raw, policy)
        .map(|(_, trust)| trust)
        .map_err(|err| err.code)
}

#[test]
fn trusts_the_default_origin() {
    let none = ConnectOriginPolicy::default();
    for ok in [
        "https://connect.usetroupe.dev",
        "https://connect.usetroupe.dev/",
        "https://connect.usetroupe.dev:443",
    ] {
        assert_eq!(origin_trust(ok, &none), Ok(OriginTrust::Known), "{ok}");
    }
}

#[test]
fn trusts_the_hosts_linked_origin_from_its_state_dir() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = ConnectConfigFile {
        connect_url: "https://connect.example.test:8443".into(),
        ..ConnectConfigFile::default()
    };
    cfg.save(dir.path()).unwrap();
    let policy = ConnectOriginPolicy::from_state_dir(dir.path());
    assert_eq!(
        policy.linked_origin.as_deref(),
        Some("https://connect.example.test:8443")
    );
    assert_eq!(
        origin_trust("https://connect.example.test:8443/", &policy),
        Ok(OriginTrust::Known)
    );
    // The same non-443 origin is refused when it is not the linked one.
    assert_eq!(
        origin_trust(
            "https://connect.example.test:8443",
            &ConnectOriginPolicy::default()
        ),
        Err("CONNECT_HTTP_ORIGIN_REFUSED")
    );
    // A private linked origin is trusted only because the host chose it.
    let private = ConnectOriginPolicy::with_linked("https://10.0.0.5");
    assert_eq!(
        origin_trust("https://10.0.0.5", &private),
        Ok(OriginTrust::Known)
    );
    assert_eq!(
        origin_trust("https://10.0.0.6", &private),
        Err("CONNECT_HTTP_ORIGIN_REFUSED")
    );
    // No config file: only the default is known.
    let empty = tempfile::tempdir().unwrap();
    assert_eq!(
        ConnectOriginPolicy::from_state_dir(empty.path()),
        ConnectOriginPolicy::default()
    );
}

#[test]
fn accepts_other_public_https_origins_on_443_only() {
    let none = ConnectOriginPolicy::default();
    for ok in [
        "https://connect.example.com",
        "https://connect.example.com:443",
        "https://8.8.8.8",
        "https://[2606:4700:4700::1111]",
    ] {
        assert_eq!(origin_trust(ok, &none), Ok(OriginTrust::Public), "{ok}");
    }
    for bad in [
        "https://connect.example.com:8443",
        "https://connect.example.com:80",
        "https://localhost",
        "https://LOCALHOST.",
        "https://app.localhost",
        "https://127.0.0.1",
        "https://127.1.2.3",
        "https://0x7f.1",
        "https://0.0.0.0",
        "https://10.1.2.3",
        "https://172.16.0.1",
        "https://192.168.1.5",
        "https://100.64.0.1",
        "https://100.127.255.254",
        "https://169.254.169.254",
        "https://[::1]",
        "https://[::]",
        "https://[fe80::1]",
        "https://[fc00::1]",
        "https://[fd12:3456::1]",
        "https://[::ffff:10.0.0.1]",
        "https://[::ffff:169.254.169.254]",
        "http://connect.usetroupe.dev",
        "http://connect.example.com",
        "http://192.168.1.5:8787",
    ] {
        assert_eq!(
            origin_trust(bad, &none),
            Err("CONNECT_HTTP_ORIGIN_REFUSED"),
            "{bad}"
        );
    }
}

#[test]
fn accepts_http_loopback_only_in_debug_builds() {
    let none = ConnectOriginPolicy::default();
    for raw in [
        "http://127.0.0.1:8787",
        "http://localhost:8787",
        "http://[::1]:8787",
    ] {
        let expected = if cfg!(debug_assertions) {
            Ok(OriginTrust::Known)
        } else {
            Err("CONNECT_HTTP_ORIGIN_REFUSED")
        };
        assert_eq!(origin_trust(raw, &none), expected, "{raw}");
    }
}

#[test]
fn refuses_malformed_origins() {
    let none = ConnectOriginPolicy::default();
    for bad in [
        "ftp://connect.usetroupe.dev",
        "file:///etc/passwd",
        "https://user:pw@connect.usetroupe.dev",
        "https://connect.usetroupe.dev/prefix",
        "https://connect.usetroupe.dev/?x=1",
        "https://connect.usetroupe.dev/#frag",
        "not a url",
        "",
    ] {
        assert_eq!(
            origin_trust(bad, &none),
            Err("CONNECT_HTTP_INVALID_URL"),
            "{bad}"
        );
    }
}

#[test]
fn classifies_public_and_private_addresses() {
    for public in ["8.8.8.8", "1.1.1.1", "2606:4700:4700::1111", "2a00:1450::1"] {
        assert!(is_public_ip(public.parse().unwrap()), "{public}");
    }
    for private in [
        "0.0.0.0",
        "0.1.2.3",
        "127.0.0.1",
        "10.0.0.1",
        "172.31.255.255",
        "192.168.0.1",
        "100.64.0.1",
        "169.254.169.254",
        "192.0.0.1",
        "198.18.0.1",
        "192.0.2.1",
        "224.0.0.1",
        "240.0.0.1",
        "255.255.255.255",
        "::",
        "::1",
        "::7f00:1",
        "fe80::1",
        "fc00::1",
        "fdff::1",
        "ff02::1",
        "2001:db8::1",
        "::ffff:127.0.0.1",
        "::ffff:192.168.1.1",
    ] {
        let ip: IpAddr = private.parse().unwrap();
        assert!(!is_public_ip(ip), "{private}");
    }
}

#[test]
fn refuses_resolved_addresses_unless_all_are_public() {
    let addr = |s: &str| -> SocketAddr { s.parse().unwrap() };
    assert!(check_resolved_addrs(&[addr("8.8.8.8:443")]).is_ok());
    assert_eq!(
        check_resolved_addrs(&[]).unwrap_err().code,
        "CONNECT_HTTP_NETWORK"
    );
    // DNS rebinding: one public and one private answer is refused.
    for mixed in [
        vec![addr("8.8.8.8:443"), addr("127.0.0.1:443")],
        vec![addr("8.8.8.8:443"), addr("169.254.169.254:443")],
        vec![addr("[::1]:443")],
        vec![addr("10.0.0.1:443")],
    ] {
        assert_eq!(
            check_resolved_addrs(&mixed).unwrap_err().code,
            "CONNECT_HTTP_ORIGIN_REFUSED",
            "{mixed:?}"
        );
    }
}

#[tokio::test]
async fn pins_only_public_domain_origins() {
    // Known origins and IP literals need no lookup and are not pinned.
    let mut known = validate(&request("https://connect.usetroupe.dev", "/v1/meta", "GET")).unwrap();
    pin_public_addresses(&mut known).await.unwrap();
    assert_eq!(known.pinned, None);
    let mut literal = validate(&request("https://8.8.8.8", "/v1/meta", "GET")).unwrap();
    assert_eq!(literal.trust, OriginTrust::Public);
    pin_public_addresses(&mut literal).await.unwrap();
    assert_eq!(literal.pinned, None);
}

#[tokio::test]
async fn sends_to_the_pinned_address_not_a_fresh_lookup() {
    let reply = "HTTP/1.1 204 No Content\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
    let (origin, server) = serve_once(reply.as_bytes().to_vec()).await;
    let addr: SocketAddr = origin.trim_start_matches("http://").parse().unwrap();
    // `pinned.invalid` never resolves; the request only lands if the pin is used.
    let mut validated = fixture(&request(&origin, "/v1/meta", "GET"));
    validated.url = format!("http://pinned.invalid:{}/v1/meta", addr.port())
        .parse()
        .unwrap();
    validated.pinned = Some(PinnedHost {
        domain: "pinned.invalid".into(),
        addrs: vec![addr],
    });
    let response = send_connect_request(validated).await.unwrap();
    assert_eq!(response.status, 204);
    let received = server.await.unwrap().to_ascii_lowercase();
    assert!(received.contains("host: pinned.invalid"));
}

#[test]
fn accepts_only_plain_v1_paths() {
    for ok in [
        "/v1/meta",
        "/v1/auth/poll",
        "/v1/auth/poll/abc%2Fdef",
        "/v1/hosts/host-1",
        "/v1/host-requests/r1/approve",
    ] {
        assert!(validate_connect_path(ok).is_ok(), "{ok} should be accepted");
    }
    for bad in [
        "/v2/meta",
        "v1/meta",
        "/v1",
        "//evil.example/v1/meta",
        "/v1/../admin",
        "/v1/%2e%2e/admin",
        "/v1/%2E/meta",
        "/v1/meta?x=1",
        "/v1/meta#x",
        "/v1/a\\b",
        "/v1/a b",
        "/v1/a\nb",
        "/v1/a%00b",
        "/v1/a%2500",
        "/v1/%252e%252e/admin",
        "/v1/a%25",
    ] {
        let err = validate_connect_path(bad).expect_err(bad);
        assert_eq!(err.code, "CONNECT_HTTP_INVALID_PATH", "{bad}");
    }
}

#[test]
fn builds_the_target_on_the_connect_origin() {
    let validated = validate(&request("https://connect.usetroupe.dev", "/v1/meta", "get")).unwrap();
    assert_eq!(
        validated.url.as_str(),
        "https://connect.usetroupe.dev/v1/meta"
    );
    assert_eq!(validated.origin, "https://connect.usetroupe.dev");
    assert_eq!(validated.method, reqwest::Method::GET);
    assert_eq!(validated.timeout, Duration::from_millis(DEFAULT_TIMEOUT_MS));
}

#[test]
fn refuses_unknown_methods() {
    for bad in ["TRACE", "CONNECT", "OPTIONS", "HEAD", ""] {
        let err =
            validate(&request("https://connect.usetroupe.dev", "/v1/meta", bad)).expect_err(bad);
        assert_eq!(err.code, "CONNECT_HTTP_INVALID_METHOD", "{bad}");
    }
}

#[test]
fn allows_only_the_connect_client_headers() {
    let mut req = request("https://connect.usetroupe.dev", "/v1/grants", "POST");
    req.headers
        .insert("Authorization".into(), "Bearer tcs_x".into());
    req.headers
        .insert("Content-Type".into(), "application/json".into());
    req.headers.insert("X-Troupe-Dpop".into(), "a.b".into());
    req.headers
        .insert("X-Troupe-Poll-Secret".into(), "secret".into());
    let validated = validate(&req).unwrap();
    let names: Vec<&str> = validated.headers.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(
        names,
        [
            "authorization",
            "content-type",
            "x-troupe-dpop",
            "x-troupe-poll-secret"
        ]
    );

    for bad in [
        "Cookie",
        "Host",
        "Origin",
        "X-Forwarded-For",
        "Proxy-Authorization",
    ] {
        let mut req = request("https://connect.usetroupe.dev", "/v1/meta", "GET");
        req.headers.insert(bad.into(), "x".into());
        let err = validate(&req).expect_err(bad);
        assert_eq!(err.code, "CONNECT_HTTP_INVALID_HEADER", "{bad}");
    }

    let mut req = request("https://connect.usetroupe.dev", "/v1/meta", "GET");
    req.headers
        .insert("Authorization".into(), "Bearer a\r\nX-Evil: 1".into());
    let err = validate(&req).unwrap_err();
    assert_eq!(err.code, "CONNECT_HTTP_INVALID_HEADER");
}

#[test]
fn caps_the_request_body_and_clamps_the_timeout() {
    let mut req = request("https://connect.usetroupe.dev", "/v1/auth/poll", "POST");
    req.body = Some("x".repeat(MAX_REQUEST_BODY_BYTES + 1));
    let err = validate(&req).unwrap_err();
    assert_eq!(err.code, "CONNECT_HTTP_BODY_TOO_LARGE");

    req.body = Some("{}".into());
    req.timeout_ms = Some(10 * MAX_TIMEOUT_MS);
    let validated = validate(&req).unwrap();
    assert_eq!(validated.timeout, Duration::from_millis(MAX_TIMEOUT_MS));

    req.timeout_ms = Some(0);
    let validated = validate(&req).unwrap();
    assert_eq!(validated.timeout, Duration::from_millis(1));
}

/// Serve one canned HTTP reply on loopback and return its origin plus the raw
/// request the server received.
async fn serve_once(reply: Vec<u8>) -> (String, tokio::task::JoinHandle<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let handle = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut buf = vec![0u8; 8192];
        let mut received = Vec::new();
        loop {
            let n = socket.read(&mut buf).await.unwrap();
            received.extend_from_slice(&buf[..n]);
            if n == 0 || received.windows(4).any(|w| w == b"\r\n\r\n") {
                break;
            }
        }
        let _ = socket.write_all(&reply).await;
        let _ = socket.shutdown().await;
        String::from_utf8_lossy(&received).into_owned()
    });
    (origin, handle)
}

#[tokio::test]
async fn sends_the_request_and_returns_status_headers_and_body() {
    let body = r#"{"pollId":"p1"}"#;
    let reply = format!(
        "HTTP/1.1 201 Created\r\nContent-Type: application/json\r\nSet-Cookie: s=1\r\nRetry-After: 5\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        body.len(),
        body
    );
    let (origin, server) = serve_once(reply.into_bytes()).await;
    let mut req = request(&origin, "/v1/auth/poll", "POST");
    req.body = Some("{}".into());
    req.headers
        .insert("Content-Type".into(), "application/json".into());
    req.headers
        .insert("X-Troupe-Poll-Secret".into(), "s3cret".into());
    let response = send_connect_request(fixture(&req)).await.unwrap();
    assert_eq!(response.status, 201);
    assert_eq!(response.body, body);
    assert_eq!(
        response.headers.get("content-type").map(String::as_str),
        Some("application/json")
    );
    assert!(!response.headers.contains_key("set-cookie"));
    assert!(!response.headers.contains_key("retry-after"));
    let received = server.await.unwrap().to_ascii_lowercase();
    assert!(received.starts_with("post /v1/auth/poll http/1.1"));
    assert!(received.contains("x-troupe-poll-secret: s3cret"));
}

#[tokio::test]
async fn does_not_follow_redirects() {
    let reply = "HTTP/1.1 302 Found\r\nLocation: https://evil.example/steal\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
    let (origin, server) = serve_once(reply.as_bytes().to_vec()).await;
    let mut req = request(&origin, "/v1/meta", "GET");
    req.headers
        .insert("Authorization".into(), "Bearer tcs_x".into());
    let response = send_connect_request(fixture(&req)).await.unwrap();
    assert_eq!(response.status, 302);
    server.await.unwrap();
}

#[tokio::test]
async fn refuses_a_reply_over_the_size_cap() {
    let reply = format!(
        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        MAX_RESPONSE_BODY_BYTES + 1
    );
    let (origin, _server) = serve_once(reply.into_bytes()).await;
    let err = send_connect_request(fixture(&request(&origin, "/v1/meta", "GET")))
        .await
        .unwrap_err();
    assert_eq!(err.code, "CONNECT_HTTP_RESPONSE_TOO_LARGE");
}

#[test]
fn caps_list_replies_higher_than_other_replies() {
    assert_eq!(
        response_cap_for_path("/v1/fleet"),
        MAX_LIST_RESPONSE_BODY_BYTES
    );
    assert_eq!(
        response_cap_for_path("/v1/github/repos"),
        MAX_LIST_RESPONSE_BODY_BYTES
    );
    for other in [
        "/v1/meta",
        "/v1/fleet/x",
        "/v1/auth/poll",
        "/v1/github/repo-token",
    ] {
        assert_eq!(
            response_cap_for_path(other),
            MAX_RESPONSE_BODY_BYTES,
            "{other}"
        );
    }
    let fleet = validate(&request(
        "https://connect.usetroupe.dev",
        "/v1/fleet",
        "GET",
    ))
    .unwrap();
    assert_eq!(fleet.max_response_bytes, MAX_LIST_RESPONSE_BODY_BYTES);
    let meta = validate(&request("https://connect.usetroupe.dev", "/v1/meta", "GET")).unwrap();
    assert_eq!(meta.max_response_bytes, MAX_RESPONSE_BODY_BYTES);
}

#[tokio::test]
async fn returns_a_fleet_reply_larger_than_the_default_cap() {
    // A team fleet (50 hosts with many repository slugs) passes 2 MiB.
    let body = format!(
        r#"{{"hosts":"{}"}}"#,
        "r".repeat(MAX_RESPONSE_BODY_BYTES + 1024)
    );
    let reply = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        body.len(),
        body
    );
    let (origin, _server) = serve_once(reply.into_bytes()).await;
    let response = send_connect_request(fixture(&request(&origin, "/v1/fleet", "GET")))
        .await
        .unwrap();
    assert_eq!(response.status, 200);
    assert_eq!(response.body.len(), body.len());
}

#[tokio::test]
async fn refuses_a_fleet_reply_over_the_list_cap() {
    let reply = format!(
        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        MAX_LIST_RESPONSE_BODY_BYTES + 1
    );
    let (origin, _server) = serve_once(reply.into_bytes()).await;
    let err = send_connect_request(fixture(&request(&origin, "/v1/fleet", "GET")))
        .await
        .unwrap_err();
    assert_eq!(err.code, "CONNECT_HTTP_RESPONSE_TOO_LARGE");
}

#[tokio::test]
async fn does_not_send_a_request_after_its_deadline() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let mut validated = fixture(&request(&origin, "/v1/auth/poll/p1", "POST"));
    // The caller's deadline passed (e.g. spent in DNS resolution).
    validated.deadline = tokio::time::Instant::now() - Duration::from_millis(1);
    let err = send_connect_request(validated).await.unwrap_err();
    assert_eq!(err.code, "CONNECT_HTTP_TIMEOUT");
    // Nothing connected: the poll was never sent.
    let accepted = tokio::time::timeout(Duration::from_millis(200), listener.accept()).await;
    assert!(accepted.is_err(), "the request reached the server");
}

#[tokio::test]
async fn dns_resolution_spends_the_request_deadline() {
    let mut validated =
        validate(&request("https://connect.example.com", "/v1/meta", "GET")).unwrap();
    assert_eq!(validated.trust, OriginTrust::Public);
    validated.deadline = tokio::time::Instant::now() - Duration::from_millis(1);
    let err = pin_public_addresses(&mut validated).await.unwrap_err();
    assert_eq!(err.code, "CONNECT_HTTP_TIMEOUT");
    assert_eq!(validated.pinned, None);
}

#[tokio::test]
async fn sets_the_deadline_from_the_caller_timeout() {
    let mut req = request("https://connect.usetroupe.dev", "/v1/meta", "GET");
    req.timeout_ms = Some(2_000);
    let before = tokio::time::Instant::now();
    let validated = validate(&req).unwrap();
    assert!(validated.deadline >= before + Duration::from_millis(2_000));
    assert!(validated.deadline <= tokio::time::Instant::now() + Duration::from_millis(2_000));
    let remaining = remaining_time(validated.deadline).unwrap();
    assert!(remaining <= Duration::from_millis(2_000));
    assert_eq!(
        remaining_time(before - Duration::from_millis(1))
            .unwrap_err()
            .code,
        "CONNECT_HTTP_TIMEOUT"
    );
}

#[tokio::test]
async fn reports_a_timeout() {
    // Accept the connection but never answer.
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let _hold = tokio::spawn(async move {
        let (socket, _) = listener.accept().await.unwrap();
        tokio::time::sleep(Duration::from_secs(5)).await;
        drop(socket);
    });
    let mut req = request(&origin, "/v1/meta", "GET");
    req.timeout_ms = Some(200);
    let err = send_connect_request(fixture(&req)).await.unwrap_err();
    assert_eq!(err.code, "CONNECT_HTTP_TIMEOUT");
}
