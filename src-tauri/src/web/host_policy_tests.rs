use super::*;

#[test]
fn env_values_parse() {
    assert_eq!(parse_policy_value("off"), Ok(RemotePolicy::Off));
    assert_eq!(parse_policy_value("view-only"), Ok(RemotePolicy::ViewOnly));
    assert_eq!(parse_policy_value("allow"), Ok(RemotePolicy::Unrestricted));
}

#[test]
fn invalid_env_values_fail_closed_to_off() {
    assert!(parse_policy_value("sometimes").is_err());
    assert!(parse_policy_value("").is_err());
    assert_eq!(env_value_or_off("sometimes"), RemotePolicy::Off);
    assert_eq!(env_value_or_off(""), RemotePolicy::Off);
}

#[test]
fn file_values_parse() {
    for (contents, expected) in [
        ("remote = \"off\"", RemotePolicy::Off),
        ("remote = \"view-only\"", RemotePolicy::ViewOnly),
        ("remote = \"allow\"", RemotePolicy::Unrestricted),
        ("# comment\n\nremote = 'off' # trailing", RemotePolicy::Off),
    ] {
        assert_eq!(parse_policy_toml(contents), Ok(expected), "{contents}");
    }
}

#[test]
fn invalid_file_values_fail_closed_to_off() {
    for contents in [
        "remote = \"sometimes\"",
        "remote = sometimes",
        "remote = \"off\"\nremote = \"view-only\"",
        "other = \"off\"",
        "remote \"off\"",
        "",
        "# only a comment\n",
    ] {
        assert!(parse_policy_toml(contents).is_err(), "{contents}");
        assert_eq!(
            file_contents_or_off(contents),
            RemotePolicy::Off,
            "{contents}"
        );
    }
}

#[test]
fn missing_file_is_absent_and_unreadable_file_is_invalid() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(
        read_policy_file(&dir.path().join("missing.toml")),
        PolicyFile::Absent
    );
    assert!(matches!(
        read_policy_file(dir.path()),
        PolicyFile::Invalid(_)
    ));
}

#[test]
fn off_produces_the_typed_admin_error() {
    let error = ensure_remote_start_allowed(RemotePolicy::Off).unwrap_err();
    assert_eq!(error, RemotePolicyError);
    assert_eq!(error.to_string(), "Turned off by your administrator");
    assert!(ensure_remote_start_allowed(RemotePolicy::ViewOnly).is_ok());
    assert!(ensure_remote_start_allowed(RemotePolicy::Unrestricted).is_ok());
}

#[test]
fn off_refuses_only_non_loopback_primary_or_setup_binds() {
    let error = ensure_bind_allowed(RemotePolicy::Off, true).unwrap_err();
    assert_eq!(error.to_string(), "Turned off by your administrator");
    assert!(ensure_bind_allowed(RemotePolicy::Off, false).is_ok());
    assert!(ensure_bind_allowed(RemotePolicy::ViewOnly, true).is_ok());
    assert!(ensure_bind_allowed(RemotePolicy::Unrestricted, true).is_ok());
}

#[test]
fn only_off_refuses_non_loopback_token_auth() {
    let lan = std::net::SocketAddr::from(([192, 168, 1, 20], 4444));
    let local = std::net::SocketAddr::from(([127, 0, 0, 1], 4444));
    assert!(!token_auth_allowed_for_peer(lan, RemotePolicy::Off));
    assert!(token_auth_allowed_for_peer(local, RemotePolicy::Off));
    assert!(token_auth_allowed_for_peer(lan, RemotePolicy::ViewOnly));
    assert!(token_auth_allowed_for_peer(lan, RemotePolicy::Unrestricted));
    assert!(!token_auth_allowed_for_origin(local, true, RemotePolicy::Off));
    assert!(token_auth_allowed_for_origin(local, true, RemotePolicy::ViewOnly));
}
