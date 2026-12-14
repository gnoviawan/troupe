#[test]
fn projects_against_local_test_server() {
    let Ok(url) = std::env::var("TROUPE_TEST_SERVER") else {
        return;
    };
    let port = url
        .strip_prefix("http://127.0.0.1:")
        .and_then(|p| p.trim_end_matches('/').parse::<u16>().ok());
    assert!(
        port.is_some_and(|p| (8190..=8199).contains(&p)),
        "test server must be http://127.0.0.1 on a reserved test port (8190-8199): {url}"
    );
    let config = client::Config {
        base_url: url,
        token: None,
        device_id: "test".into(),
        client_instance_id: "test".into(),
        seed: 1,
        expected_host_id: None,
        host_local: None,
        device: None,
    };
    let data =
        client::native::http_send(&config, &client::http::HttpRequest::get("/projects")).unwrap();
    assert!(
        data.get("projects")
            .is_some_and(serde_json::Value::is_array)
    );
}

/// A device-only config reaches a legacy-gated server's HTTP routes through a signed device
/// session. Needs `TROUPE_TEST_SERVER` (a reserved test port) and `TROUPE_TEST_TOKEN` (the
/// server's `--web-auth-token`); the device enrolls over `/ws` with that token first.
#[test]
fn device_only_git_status_against_legacy_gated_test_server() {
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use client::http::{HttpError, HttpRequest, Method};
    use client::native::{Driver, http_send, http_send_raw};
    use client::ws::{Output, WsClient};

    let (Ok(url), Ok(token)) = (std::env::var("TROUPE_TEST_SERVER"), std::env::var("TROUPE_TEST_TOKEN")) else {
        return;
    };
    assert!(url.starts_with("http://127.0.0.1:819"), "reserved test port only: {url}");
    let device = client::DeviceAuth::new(Arc::new(client::device::MemoryDeviceStore::new()));
    let config = |token: Option<String>| client::Config {
        base_url: url.clone(),
        token,
        device_id: "rune-session-test".into(),
        client_instance_id: "rune-session-test".into(),
        seed: 7,
        expected_host_id: None,
        host_local: None,
        device: Some(device.clone()),
    };

    // Enroll this device over /ws with the legacy token.
    let mut driver = Driver::new(WsClient::new(config(Some(token))));
    driver.start();
    let deadline = Instant::now() + Duration::from_secs(20);
    while !device.has_stored_credential() {
        assert!(Instant::now() < deadline, "the device never enrolled");
        if let Some(Output::Status(status)) = driver.next(Duration::from_millis(200)) {
            eprintln!("ws status: {status:?}");
        }
    }
    driver.stop();

    let device_only = config(None);
    let projects = http_send(&device_only, &HttpRequest::get("/projects")).expect("GET /projects with a device session");
    let cwd = projects["projects"][0]["path"].as_str().expect("a seeded project").to_owned();
    let body = serde_json::json!({ "cwd": cwd });
    let status_request = HttpRequest {
        method: Method::Post,
        path: "/git/status".into(),
        body: Some(body.clone()),
        command_id: None,
    };

    // Control: the same route without a bearer is refused by the legacy gate.
    let (bare, _) = http_send_raw(&format!("{url}/git/status"), Method::Post, &[], Some(&body.to_string())).unwrap();
    assert_eq!(bare, 401);

    let result = http_send(&device_only, &status_request);
    eprintln!("POST /git/status with a device-only config: {result:?}");
    assert!(
        !matches!(result, Err(HttpError::Refused { status: 401, .. })),
        "device-only HTTP is still refused: {result:?}"
    );
    result.expect("POST /git/status succeeds");

    // The terminal socket of the same config (token and enrolled device, as Rune web on a
    // direct origin) signs the host's challenge too instead of signing in as a compat device.
    let mut terminal = Driver::new(client::terminal::TerminalClient::new(config(std::env::var("TROUPE_TEST_TOKEN").ok())));
    terminal.start();
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        assert!(Instant::now() < deadline, "/terminal/ws never came up");
        if let Some(client::terminal::Output::Status(status)) = terminal.next(Duration::from_millis(200)) {
            eprintln!("terminal status: {status:?}");
            if status == client::link::Status::Live {
                break;
            }
        }
    }
    terminal.stop();
}
