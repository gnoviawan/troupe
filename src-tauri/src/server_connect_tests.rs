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
