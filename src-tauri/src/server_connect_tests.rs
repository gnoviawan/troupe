use super::*;

fn args(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| (*s).to_string()).collect()
}

#[test]
fn parses_status_link_request_and_unlink_subcommands() {
    let status = parse_connect_args(&args(&["status", "--json"])).unwrap();
    assert_eq!(status.command, ConnectCommand::Status { json: true });

    let link = parse_connect_args(&args(&[
        "link",
        "--token",
        "tcs_123",
        "--url",
        "http://127.0.0.1:8787",
        "--name",
        "Cloud VPS",
        "--e2ee-only",
    ]))
    .unwrap();
    assert_eq!(
        link.command,
        ConnectCommand::Link {
            token: "tcs_123".into(),
            url: Some("http://127.0.0.1:8787".into()),
            name: Some("Cloud VPS".into()),
            e2ee_only: true,
        }
    );

    let req = parse_connect_args(&args(&["request", "--for", "gnoviawan", "--no-wait"])).unwrap();
    assert_eq!(
        req.command,
        ConnectCommand::Request {
            github_login: "gnoviawan".into(),
            url: None,
            name: None,
            no_wait: true,
        }
    );

    let wait = parse_connect_args(&args(&["wait", "--state-dir", "/tmp/troupe-state"])).unwrap();
    assert_eq!(wait.command, ConnectCommand::Wait);
    assert_eq!(wait.state_dir, Some(PathBuf::from("/tmp/troupe-state")));

    assert!(parse_connect_args(&args(&["link"])).is_err());
    assert!(parse_connect_args(&args(&["request"])).is_err());
}

#[tokio::test]
async fn waiter_timeout_keeps_a_replacement_pending_request() {
    let dir = tempfile::TempDir::new().unwrap();
    let replacement = PendingHeadlessRequest {
        version: 1,
        connect_url: "https://connect.example".into(),
        request_id: "req-new".into(),
        code: "123456".into(),
        target_github_login: "octo".into(),
        display_name: None,
        expires_at_ms: now_ms() + 120_000,
    };
    replacement.save(dir.path()).unwrap();

    let code = wait_for_pending_approval(
        dir.path(),
        "https://connect.example",
        "req-old",
        "octo",
        None,
        now_ms().saturating_sub(1),
    )
    .await;

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(PendingHeadlessRequest::load(dir.path()), Some(replacement));
}
