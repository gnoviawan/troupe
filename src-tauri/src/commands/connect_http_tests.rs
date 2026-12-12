use super::connect_http::{
    send_connect_request, validate_connect_origin, validate_connect_path, validate_connect_request,
    ConnectHttpRequest, DEFAULT_TIMEOUT_MS, MAX_REQUEST_BODY_BYTES, MAX_RESPONSE_BODY_BYTES,
    MAX_TIMEOUT_MS,
};
use std::collections::BTreeMap;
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

#[test]
fn accepts_https_origins_and_http_loopback_only() {
    for ok in [
        "https://connect.usetroupe.dev",
        "https://connect.usetroupe.dev/",
        "https://connect.example.test:8443",
        "http://127.0.0.1:8787",
        "http://localhost:8787",
        "http://[::1]:8787",
    ] {
        assert!(
            validate_connect_origin(ok).is_ok(),
            "{ok} should be accepted"
        );
    }
    for bad in [
        "http://connect.usetroupe.dev",
        "http://192.168.1.5:8787",
        "ftp://connect.usetroupe.dev",
        "file:///etc/passwd",
        "https://user:pw@connect.usetroupe.dev",
        "https://connect.usetroupe.dev/prefix",
        "https://connect.usetroupe.dev/?x=1",
        "https://connect.usetroupe.dev/#frag",
        "not a url",
        "",
    ] {
        let err = validate_connect_origin(bad).expect_err(bad);
        assert_eq!(err.code, "CONNECT_HTTP_INVALID_URL", "{bad}");
    }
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
    ] {
        let err = validate_connect_path(bad).expect_err(bad);
        assert_eq!(err.code, "CONNECT_HTTP_INVALID_PATH", "{bad}");
    }
}

#[test]
fn builds_the_target_on_the_connect_origin() {
    let validated =
        validate_connect_request(&request("https://connect.usetroupe.dev", "/v1/meta", "get"))
            .unwrap();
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
            validate_connect_request(&request("https://connect.usetroupe.dev", "/v1/meta", bad))
                .expect_err(bad);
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
    let validated = validate_connect_request(&req).unwrap();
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
        let err = validate_connect_request(&req).expect_err(bad);
        assert_eq!(err.code, "CONNECT_HTTP_INVALID_HEADER", "{bad}");
    }

    let mut req = request("https://connect.usetroupe.dev", "/v1/meta", "GET");
    req.headers
        .insert("Authorization".into(), "Bearer a\r\nX-Evil: 1".into());
    let err = validate_connect_request(&req).unwrap_err();
    assert_eq!(err.code, "CONNECT_HTTP_INVALID_HEADER");
}

#[test]
fn caps_the_request_body_and_clamps_the_timeout() {
    let mut req = request("https://connect.usetroupe.dev", "/v1/auth/poll", "POST");
    req.body = Some("x".repeat(MAX_REQUEST_BODY_BYTES + 1));
    let err = validate_connect_request(&req).unwrap_err();
    assert_eq!(err.code, "CONNECT_HTTP_BODY_TOO_LARGE");

    req.body = Some("{}".into());
    req.timeout_ms = Some(10 * MAX_TIMEOUT_MS);
    let validated = validate_connect_request(&req).unwrap();
    assert_eq!(validated.timeout, Duration::from_millis(MAX_TIMEOUT_MS));

    req.timeout_ms = Some(0);
    let validated = validate_connect_request(&req).unwrap();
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
        "HTTP/1.1 201 Created\r\nContent-Type: application/json\r\nSet-Cookie: s=1\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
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
    let response = send_connect_request(validate_connect_request(&req).unwrap())
        .await
        .unwrap();
    assert_eq!(response.status, 201);
    assert_eq!(response.body, body);
    assert_eq!(
        response.headers.get("content-type").map(String::as_str),
        Some("application/json")
    );
    assert!(!response.headers.contains_key("set-cookie"));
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
    let response = send_connect_request(validate_connect_request(&req).unwrap())
        .await
        .unwrap();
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
    let err = send_connect_request(
        validate_connect_request(&request(&origin, "/v1/meta", "GET")).unwrap(),
    )
    .await
    .unwrap_err();
    assert_eq!(err.code, "CONNECT_HTTP_RESPONSE_TOO_LARGE");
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
    let err = send_connect_request(validate_connect_request(&req).unwrap())
        .await
        .unwrap_err();
    assert_eq!(err.code, "CONNECT_HTTP_TIMEOUT");
}
