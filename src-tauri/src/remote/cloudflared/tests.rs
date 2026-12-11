use super::*;

#[test]
fn sidecar_name_is_nonempty() {
    assert!(!cloudflared_sidecar_name().is_empty());
}

#[test]
fn resolve_path_returns_a_string_and_known_source() {
    let (path, source) = resolve_cloudflared_path();
    assert!(!path.is_empty());
    // "env" only with the env var set; "sidecar" when a bundled file is
    // found; "system" for a Homebrew-style dir; "path" is the bare-name
    // fallback (dev/CI without the binary).
    assert!(
        matches!(source.as_str(), "env" | "sidecar" | "system" | "path"),
        "unexpected source: {source}"
    );
}

#[test]
fn find_system_cloudflared_returns_first_existing_file() {
    let first = tempfile::tempdir().unwrap();
    let second = tempfile::tempdir().unwrap();
    std::fs::write(second.path().join("cloudflared"), b"").unwrap();
    let dirs = [
        first.path().to_str().unwrap(),
        second.path().to_str().unwrap(),
    ];
    assert_eq!(
        find_system_cloudflared(&dirs),
        Some(second.path().join("cloudflared"))
    );
}

#[test]
fn find_system_cloudflared_returns_none_when_missing() {
    let empty = tempfile::tempdir().unwrap();
    let dirs = [empty.path().to_str().unwrap()];
    assert_eq!(find_system_cloudflared(&dirs), None);
}

#[test]
fn find_system_cloudflared_ignores_the_per_target_sidecar_name() {
    // Homebrew installs plain `cloudflared`; a file named like the sidecar
    // (e.g. `cloudflared-aarch64-apple-darwin`) is not a system install.
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join(cloudflared_sidecar_name()), b"").unwrap();
    let dirs = [dir.path().to_str().unwrap()];
    if cloudflared_sidecar_name() != SYSTEM_BINARY_NAME {
        assert_eq!(find_system_cloudflared(&dirs), None);
    }
    std::fs::write(dir.path().join(SYSTEM_BINARY_NAME), b"").unwrap();
    assert_eq!(
        find_system_cloudflared(&dirs),
        Some(dir.path().join(SYSTEM_BINARY_NAME))
    );
}

#[test]
fn detect_caches_first_resolution() {
    let a = detect_cloudflared_path();
    let b = detect_cloudflared_path();
    assert_eq!(a, b, "detect_cloudflared_path must be idempotent");
}

#[test]
fn url_regex_matches_trycloudflare_hostnames() {
    let line = "2026-07-30 INF Your quick Tunnel has been created! Visit it at: https://foo-bar-baz.trycloudflare.com";
    let m = TRY_TUNNEL_URL_RE.find(line).expect("must match");
    assert_eq!(m.as_str(), "https://foo-bar-baz.trycloudflare.com");
}

#[test]
fn url_regex_matches_inside_json_logs() {
    let line = "{\"level\":\"info\",\"url\":\"https://random-words-1234.trycloudflare.com\"}";
    let m = TRY_TUNNEL_URL_RE.find(line).expect("must match");
    assert_eq!(m.as_str(), "https://random-words-1234.trycloudflare.com");
}

#[test]
fn url_regex_ignores_localhost_urls() {
    // The QR must encode the PUBLIC tunnel URL, never the local one.
    assert!(TRY_TUNNEL_URL_RE
        .find("listening on http://localhost:5123")
        .is_none());
}

#[test]
fn url_regex_ignores_arbitrary_https_urls() {
    assert!(TRY_TUNNEL_URL_RE
        .find("redirect to https://example.com/path")
        .is_none());
}

#[tokio::test]
async fn scanner_keeps_pipe_open_after_url_delivered() {
    use tokio::io::AsyncWriteExt;

    let (mut writer, reader) = tokio::io::duplex(1024);
    let (tx, rx) = oneshot::channel();
    let tx = std::sync::Arc::new(Mutex::new(Some(tx)));

    spawn_line_scanner(reader, tx, ScanFor::QuickUrl);

    // Deliver the URL line.
    writer
        .write_all(b"Your quick Tunnel has been created at https://abc-123.trycloudflare.com\n")
        .await
        .expect("write URL line");
    let url = rx.await.expect("URL must be delivered");
    assert!(url.contains("trycloudflare"));

    // Let the scanner reach its next poll. With the pre-fix early `return`
    // the reader half was dropped here and the write below would fail —
    // the EPIPE the real cloudflared hits on its next log write (issue
    // #593). With the fix the scanner is parked on read_line and the
    // writer stays writable.
    tokio::task::yield_now().await;
    writer
        .write_all(b"2026-08-15 INF periodic keepalive log line\n")
        .await
        .expect("writer must stay writable after URL delivery — scanner must keep draining");

    // A dropped read end also surfaces as ConnectionReset on subsequent
    // writes; drain the line the scanner consumed, then a second write
    // must still succeed.
    writer
        .write_all(b"another log line\n")
        .await
        .expect("writer must stay writable across repeated writes");
}

#[cfg(unix)]
#[tokio::test]
async fn real_child_stays_alive_after_url_delivery() {
    // End-to-end mirror of issue #593: a subprocess that prints the tunnel
    // URL and then keeps writing log lines (like cloudflared's periodic
    // output). The child must stay alive after the URL is delivered — with
    // the pre-fix early `return` the pipe read end closed and the child
    // died on SIGPIPE/EPIPE within a second.
    use std::process::Stdio;

    let mut child = tokio::process::Command::new("sh")
        .arg("-c")
        .arg(
            "printf 'Your quick Tunnel at https://abc-123.trycloudflare.com\\n'; \
                 i=0; while [ $i -lt 4 ]; do echo tick-$i; sleep 1; i=$((i+1)); done",
        )
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn child");

    let stdout = child.stdout.take().expect("stdout pipe");
    let (tx, rx) = oneshot::channel();
    let tx = std::sync::Arc::new(Mutex::new(Some(tx)));
    spawn_line_scanner(stdout, tx, ScanFor::QuickUrl);

    let url = rx.await.expect("URL must be delivered");
    assert!(url.contains("trycloudflare"));

    // The child keeps writing a log line every second. It must still be
    // alive well after URL delivery (it runs ~4s total), proving the pipe
    // read end stayed open and was drained.
    tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
    assert!(
        child.try_wait().expect("try_wait").is_none(),
        "child must stay alive while the tunnel runs (issue #593)"
    );

    // Drain until the child exits naturally (EOF → scanner exits cleanly).
    let status = child.wait().await.expect("child wait");
    assert!(
        status.success(),
        "child should exit cleanly after its script"
    );
}

#[tokio::test]
async fn probe_returns_err_for_unreachable_url_near_deadline() {
    // Port 1 on loopback → connection refused (fast), so each GET returns
    // immediately; the 2s deadline bounds total elapsed time. Asserts the
    // probe gives up near the deadline (never hangs) + surfaces the error.
    let start = std::time::Instant::now();
    let result = probe_tunnel_ready_with(
        "http://127.0.0.1:1/",
        std::time::Duration::from_secs(2),
        std::time::Duration::from_millis(250),
    )
    .await;
    assert!(
        result.is_err(),
        "unreachable URL must not be reported ready"
    );
    // Tight bound: the deadline + capped retry sleep can't overshoot by a
    // full interval, so ~2s + small epsilon — well under 3s.
    assert!(
        start.elapsed() < std::time::Duration::from_secs(3),
        "probe must give up near the deadline, not hang; took {:?}",
        start.elapsed()
    );
    assert!(result.unwrap_err().contains("not reachable within 2s"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn probe_bounded_by_deadline_against_hanging_listener() {
    // A listener that accepts the TCP connection but never sends an HTTP
    // response — so the only thing that unblocks each GET is the probe's
    // per-request timeout. This exercises the timeout + capped-retry-sleep
    // path the port-1 (instant-refuse) test can't.
    let addr = spawn_hanging_listener().await;
    let url = format!("http://{addr}/");
    let start = std::time::Instant::now();
    let result = probe_tunnel_ready_with(
        &url,
        std::time::Duration::from_secs(2),
        std::time::Duration::from_millis(500),
    )
    .await;
    assert!(
        result.is_err(),
        "hanging listener must not be reported ready"
    );
    // The per-request timeout is capped to the remaining deadline, so total
    // wait must hug the 2s bound — not the 3s per-request default.
    assert!(
        start.elapsed() < std::time::Duration::from_secs(3),
        "probe overshot the deadline: {:?}",
        start.elapsed()
    );
}

/// A local TCP listener that accepts connections but never sends an HTTP
/// response, so a probe client's per-request timeout is the only unblock.
async fn spawn_hanging_listener() -> std::net::SocketAddr {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind hanging listener");
    let addr = listener.local_addr().expect("local addr");
    tokio::spawn(async move {
        // Accept connections but never send an HTTP response — a probe
        // client's per-request timeout is the only unblock.
        while let Ok((stream, _)) = listener.accept().await {
            tokio::spawn(async move {
                let _ = tokio::time::sleep(std::time::Duration::from_secs(120)).await;
                drop(stream);
            });
        }
    });
    addr
}

#[test]
fn the_quick_tunnel_runs_on_an_isolated_config() {
    let config = write_isolated_config().unwrap();
    let args = quick_tunnel_args(8191, &config);
    assert_eq!(args[0], "tunnel");
    let at = args.iter().position(|a| a == "--config").expect("--config passed");
    assert_eq!(std::path::Path::new(&args[at + 1]), config.as_path());
    assert!(args.ends_with(&["--url".to_string(), "http://localhost:8191".to_string()]));
    assert_eq!(
        std::fs::read_to_string(&config).unwrap(),
        "no-autoupdate: true\n",
        "nothing a named tunnel or an ingress could come from"
    );
    let _ = std::fs::remove_file(config);
}

#[test]
fn quick_tunnel_args_are_unchanged_exactly() {
    let config = std::path::Path::new("/tmp/troupe-cloudflared.yml");
    assert_eq!(
        quick_tunnel_args(8191, config),
        vec![
            "tunnel",
            "--config",
            "/tmp/troupe-cloudflared.yml",
            "--url",
            "http://localhost:8191",
        ]
    );
}

#[test]
fn named_tunnel_args_match_the_cloudflared_run_shape() {
    let config = std::path::Path::new("/tmp/troupe-cloudflared.yml");
    assert_eq!(
        named_tunnel_args(8191, config, "/cred.json", "example-id"),
        vec![
            "tunnel",
            "--config",
            "/tmp/troupe-cloudflared.yml",
            "run",
            "--credentials-file",
            "/cred.json",
            "--url",
            "http://localhost:8191",
            "example-id",
        ]
    );
}

#[test]
fn scan_for_accepts_a_registered_connection_line() {
    assert_eq!(
        ScanFor::RegisteredConnection.scan(
            "2026-10-03 INF \"message\":\"Registered tunnel connection connIndex=0\""
        ),
        Some("registered".into())
    );
    assert_eq!(ScanFor::QuickUrl.scan("Registered tunnel connection"), None);
}

#[cfg(unix)]
#[tokio::test]
async fn named_mode_reports_the_stable_url_through_three_start_stop_cycles() {
    use std::os::unix::fs::PermissionsExt as _;

    let dir = tempfile::tempdir().unwrap();
    let fake = dir.path().join("cloudflared-fake");
    std::fs::write(
        &fake,
        concat!(
            "#!/bin/sh\n",
            "sleep 1\n",
            "printf '%s\\n' '2026-10-03T00:00:00Z INF Registered tunnel connection connIndex=0'\n",
            "exec sleep 1000\n",
        ),
    )
    .unwrap();
    std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o700)).unwrap();
    let mode = super::super::tunnel_config::TunnelMode::Named {
        tunnel_id: "example-id".into(),
        credentials_file: "/credentials.json".into(),
        hostname: "troupe.example.com".into(),
    };
    let binary = fake.to_str().expect("fake cloudflared path is utf-8");

    for _ in 0..3 {
        let started_at = std::time::Instant::now();
        let mut started = start_configured_tunnel_inner(&mode, 8191, Some(binary))
            .await
            .unwrap();
        assert!(
            started_at.elapsed() >= std::time::Duration::from_millis(500),
            "start returned before the delayed registered-connection line"
        );
        assert_eq!(started.url, "https://troupe.example.com");
        assert!(started.uses_cloudflared);
        let mut child = started.child.take().expect("named mode spawns cloudflared");
        child.kill().await.expect("stop fake cloudflared");
        child.wait().await.expect("reap fake cloudflared");
    }
}

#[tokio::test]
async fn external_mode_reports_its_url_without_a_process() {
    let mode = super::super::tunnel_config::TunnelMode::External {
        url: "https://troupe.example.com".into(),
    };
    let started = start_configured_tunnel(&mode, 8191).await.unwrap();
    assert_eq!(started.url, "https://troupe.example.com");
    assert!(started.child.is_none());
    assert!(!started.uses_cloudflared);
}
