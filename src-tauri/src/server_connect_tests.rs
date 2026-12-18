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
            github_login: Some("gnoviawan".into()),
            url: None,
            name: None,
            no_wait: true,
        }
    );

    let wait = parse_connect_args(&args(&["wait", "--state-dir", "/tmp/troupe-state"])).unwrap();
    assert_eq!(wait.command, ConnectCommand::Wait);
    assert_eq!(wait.state_dir, Some(PathBuf::from("/tmp/troupe-state")));

    assert!(parse_connect_args(&args(&["link"])).is_err());
    assert!(parse_connect_args(&args(&["request", "--for", "@"])).is_err());
}

#[test]
fn bare_connect_starts_a_one_click_link_and_for_stays_optional() {
    let bare = parse_connect_args(&args(&[])).unwrap();
    assert_eq!(
        bare.command,
        ConnectCommand::Request {
            github_login: None,
            url: None,
            name: None,
            no_wait: false
        }
    );

    let with_url = parse_connect_args(&args(&[
        "--url",
        "https://connect.example",
        "--for",
        "octo",
    ]))
    .unwrap();
    assert_eq!(
        with_url.command,
        ConnectCommand::Request {
            github_login: Some("octo".into()),
            url: Some("https://connect.example".into()),
            name: None,
            no_wait: false,
        }
    );

    let request = parse_connect_args(&args(&["request"])).unwrap();
    assert!(matches!(
        request.command,
        ConnectCommand::Request {
            github_login: None,
            ..
        }
    ));

    let status = parse_connect_args(&args(&["--json"])).unwrap();
    assert_eq!(status.command, ConnectCommand::Status { json: true });
}

fn ticket(link_url: Option<&str>) -> HeadlessHostRequestTicket {
    HeadlessHostRequestTicket {
        request_id: "req-1".into(),
        code: "123456".into(),
        expires_at_ms: now_ms() + 15 * 60_000,
        link_url: link_url.map(str::to_string),
    }
}

#[test]
fn link_instructions_print_one_url_and_name_the_only_account_with_for() {
    let link = "https://app.usetroupe.dev/link?code=abc";
    let open = link_instructions(&ticket(Some(link)), None, None);
    assert_eq!(open.matches("https://").count(), 1, "{open}");
    assert!(open.contains(link));
    assert!(open.contains("expires in 15 min"), "{open}");
    assert!(
        !open.contains("123456"),
        "the 6-digit code is only for --for: {open}"
    );

    let targeted = link_instructions(&ticket(Some(link)), Some("octo"), Some("QR"));
    assert!(targeted.contains("Only @octo can confirm it"));
    assert!(targeted.contains("123456"));
    assert!(targeted.contains("QR"));

    let old_server = link_instructions(&ticket(None), Some("octo"), None);
    assert!(old_server.contains("Verification code: 123456"));
}

#[tokio::test]
async fn waiter_timeout_keeps_a_replacement_pending_request() {
    let dir = tempfile::TempDir::new().unwrap();
    let replacement = PendingHeadlessRequest {
        version: 1,
        connect_url: "https://connect.example".into(),
        request_id: "req-new".into(),
        code: "123456".into(),
        target_github_login: Some("octo".into()),
        link_url: None,
        display_name: None,
        expires_at_ms: now_ms() + 120_000,
    };
    replacement.save(dir.path()).unwrap();

    let code = wait_for_pending_approval(
        dir.path(),
        "https://connect.example",
        "req-old",
        None,
        now_ms().saturating_sub(1),
    )
    .await;

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(PendingHeadlessRequest::load(dir.path()), Some(replacement));
}

fn linked_status(link_lost: bool) -> ConnectLinkStatus {
    ConnectLinkStatus {
        linked: true,
        connect_url: "https://connect.example".into(),
        host_id: "host-1".into(),
        display_name: "Cloud VPS".into(),
        e2ee_only: false,
        workspace_root: "/srv".into(),
        relay_connected: false,
        github_user_id: Some(7),
        github_login: Some("octo".into()),
        managed_hostname: None,
        plan: None,
        max_hosts: None,
        active_hosts: None,
        last_error: None,
        link_lost,
    }
}

#[test]
fn status_text_says_a_lost_link_is_lost_and_how_to_relink() {
    assert_eq!(
        status_text(&linked_status(true)),
        "Link lost: Troupe Connect (https://connect.example) no longer has this computer linked\n  Computer: Cloud VPS (host-1)\n  Workspace: /srv\n  Run `troupe-server connect` to link it again, or turn Reachable through Troupe Connect off and on in Settings -> Remote access."
    );
    assert_eq!(
        status_text(&linked_status(false)),
        "Linked to Troupe Connect (https://connect.example)\n  Account: @octo\n  Computer: Cloud VPS (host-1)\n  Workspace: /srv"
    );
}
