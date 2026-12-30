#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::net::{IpAddr, SocketAddr};

use tauri::Url;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

use super::{classify, connect_any, AddressClass, InternalAddresses, Perimeter};

fn ip(text: &str) -> IpAddr {
    text.parse().unwrap()
}

#[test]
fn addresses_fall_in_the_expected_classes() {
    let cases = [
        ("8.8.8.8", AddressClass::Public),
        ("2606:4700::1111", AddressClass::Public),
        ("127.0.0.1", AddressClass::Loopback),
        ("::1", AddressClass::Loopback),
        ("::ffff:127.0.0.1", AddressClass::Loopback),
        ("10.1.2.3", AddressClass::Private),
        ("172.16.0.1", AddressClass::Private),
        ("192.168.1.1", AddressClass::Private),
        ("100.64.0.1", AddressClass::Private),
        ("0.1.2.3", AddressClass::Private),
        ("fd12::1", AddressClass::Private),
        ("::ffff:10.0.0.1", AddressClass::Private),
        ("0.0.0.0", AddressClass::Never),
        ("::", AddressClass::Never),
        ("169.254.169.254", AddressClass::Never),
        ("fe80::1", AddressClass::Never),
        ("fd00:ec2::254", AddressClass::Never),
        ("100.100.100.200", AddressClass::Never),
        ("224.0.0.1", AddressClass::Never),
        ("255.255.255.255", AddressClass::Never),
    ];
    for (text, class) in cases {
        assert_eq!(classify(ip(text)), class, "{text}");
    }
}

#[tokio::test]
async fn the_url_verdict_follows_the_internal_address_switch() {
    let deny = Perimeter::start(InternalAddresses::Deny)
        .await
        .unwrap()
        .policy();
    let allow = Perimeter::start(InternalAddresses::Allow)
        .await
        .unwrap()
        .policy();
    let cases = [
        ("https://example.com/", true, true),
        ("http://127.0.0.1:3000/", false, true),
        ("http://localhost:3000/", false, true),
        ("http://app.localhost/", false, true),
        ("http://192.168.1.10/", false, true),
        ("http://[::1]:8000/", false, true),
        ("http://169.254.169.254/latest/meta-data/", false, false),
        ("http://metadata.google.internal/", false, false),
        ("http://0.0.0.0:3000/", false, false),
        ("file:///etc/passwd", false, false),
        ("chrome://settings/", false, false),
        ("about:blank", true, true),
        ("data:text/html,hi", false, false),
        ("javascript:alert(1)", false, false),
        ("blob:https://example.com/id", false, false),
        ("about:config", false, false),
        ("about:blank#fragment", false, false),
    ];
    for (url, denied_mode, allowed_mode) in cases {
        let url = Url::parse(url).unwrap();
        assert_eq!(deny.allows_url(&url), denied_mode, "deny mode: {url}");
        assert_eq!(allow.allows_url(&url), allowed_mode, "allow mode: {url}");
    }
}

#[tokio::test]
async fn no_tab_may_loop_back_into_the_proxy() {
    let perimeter = Perimeter::start(InternalAddresses::Allow).await.unwrap();
    let own = SocketAddr::new(ip("127.0.0.1"), perimeter.port());
    assert!(!perimeter.policy().allows(own));
}

async fn ask(port: u16, request: &str) -> String {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    stream.write_all(request.as_bytes()).await.unwrap();
    let mut reply = Vec::new();
    let _ = tokio::time::timeout(
        std::time::Duration::from_secs(5),
        stream.read_to_end(&mut reply),
    )
    .await;
    String::from_utf8_lossy(&reply).into_owned()
}

/// A loopback server that answers every request with `upstream-ok`.
async fn upstream() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let mut buf = [0u8; 4096];
            let _ = stream.read(&mut buf).await;
            let _ = stream
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 11\r\nConnection: close\r\n\r\nupstream-ok")
                .await;
        }
    });
    port
}

#[tokio::test]
async fn a_host_is_reached_at_its_second_address_when_the_first_refuses() {
    // A port nothing listens on: bound, then released.
    let closed = TcpListener::bind("127.0.0.1:0").await.unwrap().local_addr().unwrap();
    let live = SocketAddr::from(([127, 0, 0, 1], upstream().await));

    let reached = connect_any(&[closed, live]).await.unwrap();

    assert_eq!(reached.peer_addr().unwrap(), live);
    assert!(connect_any(&[closed]).await.is_err());
}

#[tokio::test]
async fn the_proxy_refuses_loopback_by_default_and_forwards_it_on_opt_in() {
    let target = upstream().await;
    let deny = Perimeter::start(InternalAddresses::Deny).await.unwrap();
    let refused = ask(
        deny.port(),
        &format!("GET http://127.0.0.1:{target}/ HTTP/1.1\r\nHost: x\r\n\r\n"),
    )
    .await;
    assert!(refused.starts_with("HTTP/1.1 403"), "{refused}");
    let refused = ask(
        deny.port(),
        &format!("CONNECT localhost:{target} HTTP/1.1\r\n\r\n"),
    )
    .await;
    assert!(refused.starts_with("HTTP/1.1 403"), "{refused}");

    let allow = Perimeter::start(InternalAddresses::Allow).await.unwrap();
    let forwarded = ask(
        allow.port(),
        &format!("GET http://127.0.0.1:{target}/ HTTP/1.1\r\nHost: x\r\n\r\n"),
    )
    .await;
    assert!(forwarded.ends_with("upstream-ok"), "{forwarded}");
    let metadata = ask(
        allow.port(),
        "GET http://169.254.169.254/ HTTP/1.1\r\nHost: x\r\n\r\n",
    )
    .await;
    assert!(metadata.starts_with("HTTP/1.1 403"), "{metadata}");
}

/// A loopback server claimed as Troupe's own port that serves previews; it
/// answers with what was asked, or a redirect for `/preview/<t>/go`.
async fn own_preview_listener() -> (
    u16,
    crate::host_perimeter::OwnedPort,
    crate::html_preview::ServingPort,
) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let mut buf = [0u8; 4096];
            let n = stream.read(&mut buf).await.unwrap_or(0);
            let head = String::from_utf8_lossy(&buf[..n]).into_owned();
            let line = head.lines().next().unwrap_or("").to_string();
            let reply = if line.contains("/go ") {
                "HTTP/1.1 302 Found\r\nLocation: /api/projects\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_string()
            } else {
                format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{line}", line.len())
            };
            let _ = stream.write_all(reply.as_bytes()).await;
        }
    });
    (
        port,
        crate::host_perimeter::OwnedPort::claim(port),
        crate::html_preview::ServingPort::claim(port),
    )
}

/// An open preview session's token, and the folder that keeps it valid.
fn live_token() -> (String, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("index.html");
    std::fs::write(&file, "<p>hi</p>").unwrap();
    let info = crate::html_preview::registry()
        .open(file.to_str().unwrap(), String::new())
        .unwrap();
    (info.token, dir)
}

#[tokio::test]
async fn a_live_preview_path_is_the_only_own_port_url_a_tab_may_load() {
    let (port, _owned, _serving) = own_preview_listener().await;
    let (token, _dir) = live_token();
    for internal in [InternalAddresses::Deny, InternalAddresses::Allow] {
        let policy = Perimeter::start(internal).await.unwrap().policy();
        let allowed = |url: String| policy.allows_url(&Url::parse(&url).unwrap());
        assert!(allowed(format!("http://127.0.0.1:{port}/preview/{token}/index.html?r=1")));
        assert!(allowed(format!("http://localhost:{port}/preview/{token}/css/a.css")));
        // Unknown token, a bare prefix, other paths, traversal out of the
        // prefix, https, credentials and non-loopback hosts stay refused.
        assert!(!allowed(format!("http://127.0.0.1:{port}/preview/deadbeef/index.html")));
        assert!(!allowed(format!("http://127.0.0.1:{port}/preview/{token}")));
        assert!(!allowed(format!("http://127.0.0.1:{port}/")));
        assert!(!allowed(format!("http://127.0.0.1:{port}/api/projects")));
        assert!(!allowed(format!("http://127.0.0.1:{port}/ws")));
        assert!(!allowed(format!("http://127.0.0.1:{port}/preview/{token}/../../api/projects")));
        assert!(!allowed(format!("http://127.0.0.1:{port}/preview/{token}/%2e%2e/%2e%2e/api")));
        assert!(!allowed(format!("https://127.0.0.1:{port}/preview/{token}/index.html")));
        assert!(!allowed(format!("http://u:p@127.0.0.1:{port}/preview/{token}/index.html")));
        assert!(!allowed(format!("http://app.localhost:{port}/preview/{token}/index.html")));
        assert!(!allowed(format!("ws://127.0.0.1:{port}/preview/{token}/x")));
    }
}

#[tokio::test]
async fn a_closed_session_or_a_port_that_serves_no_previews_is_refused() {
    let (port, _owned, _serving) = own_preview_listener().await;
    let (token, _dir) = live_token();
    let policy = Perimeter::start(InternalAddresses::Allow).await.unwrap().policy();
    let url = Url::parse(&format!("http://127.0.0.1:{port}/preview/{token}/index.html")).unwrap();
    assert!(policy.allows_url(&url));
    assert!(crate::html_preview::registry().close(&token));
    assert!(!policy.allows_url(&url), "an expired token is refused");

    // An own port that does not serve previews keeps the full refusal.
    let other = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let other_port = other.local_addr().unwrap().port();
    let _claim = crate::host_perimeter::OwnedPort::claim(other_port);
    let (token, _dir) = live_token();
    let url = Url::parse(&format!("http://127.0.0.1:{other_port}/preview/{token}/index.html")).unwrap();
    assert!(!policy.allows_url(&url));
}

#[tokio::test]
async fn the_proxy_forwards_only_preview_requests_to_the_own_port() {
    let (port, _owned, _serving) = own_preview_listener().await;
    let (token, _dir) = live_token();
    let perimeter = Perimeter::start(InternalAddresses::Deny).await.unwrap();
    let get = |path: String| format!("GET http://127.0.0.1:{port}{path} HTTP/1.1\r\nHost: x\r\n\r\n");

    let ok = ask(perimeter.port(), &get(format!("/preview/{token}/index.html"))).await;
    assert!(ok.starts_with("HTTP/1.1 200"), "{ok}");
    assert!(ok.contains(&format!("GET /preview/{token}/index.html HTTP/1.1")), "{ok}");

    for path in [
        "/api/projects".to_string(),
        "/".to_string(),
        "/preview/deadbeef/index.html".to_string(),
        format!("/preview/{token}/../../api/projects"),
    ] {
        let refused = ask(perimeter.port(), &get(path.clone())).await;
        assert!(refused.starts_with("HTTP/1.1 403"), "{path}: {refused}");
    }
    let post = ask(
        perimeter.port(),
        &format!("POST http://127.0.0.1:{port}/preview/{token}/index.html HTTP/1.1\r\nHost: x\r\nContent-Length: 0\r\n\r\n"),
    )
    .await;
    assert!(post.starts_with("HTTP/1.1 403"), "{post}");
    let connect = ask(perimeter.port(), &format!("CONNECT 127.0.0.1:{port} HTTP/1.1\r\n\r\n")).await;
    assert!(connect.starts_with("HTTP/1.1 403"), "{connect}");
}

#[tokio::test]
async fn a_redirect_from_a_preview_to_another_own_port_path_is_refused() {
    let (port, _owned, _serving) = own_preview_listener().await;
    let (token, _dir) = live_token();
    let perimeter = Perimeter::start(InternalAddresses::Allow).await.unwrap();
    let hop = ask(
        perimeter.port(),
        &format!("GET http://127.0.0.1:{port}/preview/{token}/go HTTP/1.1\r\nHost: x\r\n\r\n"),
    )
    .await;
    assert!(hop.starts_with("HTTP/1.1 302"), "{hop}");
    // The browser follows the redirect as a new hop: both the navigation
    // hook and the proxy refuse it.
    let target = format!("http://127.0.0.1:{port}/api/projects");
    assert!(!perimeter.policy().allows_url(&Url::parse(&target).unwrap()));
    let followed = ask(perimeter.port(), &format!("GET {target} HTTP/1.1\r\nHost: x\r\n\r\n")).await;
    assert!(followed.starts_with("HTTP/1.1 403"), "{followed}");
}
