use super::*;

fn args(values: &[&str]) -> Vec<String> {
    values.iter().map(|value| (*value).to_string()).collect()
}

#[test]
fn default_and_external_validation() {
    assert_eq!(TunnelMode::default(), TunnelMode::Quick);
    for url in [
        "http://x",
        "https://u:p@x",
        "https://x/?a=1",
        "https://x/#f",
    ] {
        assert!(TunnelMode::External { url: url.into() }.public_url().is_err());
    }
    assert_eq!(
        TunnelMode::External {
            url: "https://x.example".into()
        }
        .public_url()
        .unwrap(),
        Some("https://x.example".into())
    );
}

#[test]
fn named_public_url_is_the_configured_https_hostname() {
    let mode = TunnelMode::Named {
        tunnel_id: "example-id".into(),
        credentials_file: "/credentials.json".into(),
        hostname: "troupe.example.com".into(),
    };
    assert_eq!(
        mode.public_url().unwrap(),
        Some("https://troupe.example.com".into())
    );
}

#[test]
fn named_persists_three_reloads() {
    let dir = tempfile::tempdir().unwrap();
    let mode = TunnelMode::Named {
        tunnel_id: "example-id".into(),
        credentials_file: "/credentials.json".into(),
        hostname: "troupe.example.com".into(),
    };
    mode.save(dir.path()).unwrap();
    for _ in 0..3 {
        let loaded = TunnelMode::load(dir.path()).unwrap();
        assert_eq!(loaded, mode);
        assert_eq!(
            loaded.public_url().unwrap(),
            Some("https://troupe.example.com".into())
        );
    }
}

#[cfg(unix)]
#[test]
fn save_writes_routes_owner_only() {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = tempfile::tempdir().unwrap();
    TunnelMode::External {
        url: "https://x.example".into(),
    }
    .save(dir.path())
    .unwrap();
    let mode = std::fs::metadata(dir.path().join("remote/routes.json"))
        .unwrap()
        .permissions()
        .mode()
        & 0o777;
    assert_eq!(mode, 0o600);
    let dir_mode = std::fs::metadata(dir.path().join("remote"))
        .unwrap()
        .permissions()
        .mode()
        & 0o777;
    assert_eq!(dir_mode, 0o700);
}

#[test]
fn corrupt_routes_are_a_typed_error() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("remote/routes.json");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    crate::acp::atomic_file::replace_private(&path, b"not json").unwrap();
    let error = TunnelMode::load(dir.path()).unwrap_err();
    assert!(
        matches!(error, TunnelConfigError::Corrupt { .. }),
        "want Corrupt, got {error:?}"
    );
}

#[test]
fn unknown_routes_version_is_a_typed_error() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("remote/routes.json");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    crate::acp::atomic_file::replace_private(
        &path,
        br#"{"version":2,"tunnel":{"mode":"quick"}}"#,
    )
    .unwrap();
    let error = TunnelMode::load(dir.path()).unwrap_err();
    assert!(
        matches!(
            error,
            TunnelConfigError::UnsupportedVersion { found: 2, .. }
        ),
        "want UnsupportedVersion(2), got {error:?}"
    );
}

#[cfg(unix)]
#[test]
fn symlinked_routes_are_rejected() {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("remote");
    std::fs::create_dir_all(&root).unwrap();
    let target = dir.path().join("target.json");
    std::fs::write(&target, br#"{"version":1,"tunnel":{"mode":"quick"}}"#).unwrap();
    std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o600)).unwrap();
    std::os::unix::fs::symlink(target, root.join("routes.json")).unwrap();
    let error = TunnelMode::load(dir.path()).unwrap_err();
    assert!(
        matches!(error, TunnelConfigError::Unsafe { .. }),
        "want Unsafe, got {error:?}"
    );
}

#[cfg(unix)]
#[test]
fn symlinked_remote_directory_is_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("real-remote");
    std::fs::create_dir(&target).unwrap();
    std::os::unix::fs::symlink(target, dir.path().join("remote")).unwrap();
    for result in [
        TunnelMode::load(dir.path()).map(|_| ()),
        TunnelMode::Quick.save(dir.path()),
    ] {
        assert!(
            matches!(result, Err(TunnelConfigError::Unsafe { .. })),
            "want Unsafe, got {result:?}"
        );
    }
}

#[cfg(unix)]
#[test]
fn group_or_world_writable_remote_directory_is_rejected() {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = tempfile::tempdir().unwrap();
    let remote = dir.path().join("remote");
    std::fs::create_dir(&remote).unwrap();
    std::fs::set_permissions(&remote, std::fs::Permissions::from_mode(0o770)).unwrap();
    for result in [
        TunnelMode::load(dir.path()).map(|_| ()),
        TunnelMode::Quick.save(dir.path()),
    ] {
        assert!(
            matches!(result, Err(TunnelConfigError::Unsafe { .. })),
            "want Unsafe, got {result:?}"
        );
    }
}

#[cfg(unix)]
#[test]
fn group_or_world_writable_routes_are_rejected() {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = tempfile::tempdir().unwrap();
    TunnelMode::Quick.save(dir.path()).unwrap();
    let path = dir.path().join("remote/routes.json");
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o660)).unwrap();
    let error = TunnelMode::load(dir.path()).unwrap_err();
    assert!(
        matches!(error, TunnelConfigError::Unsafe { .. }),
        "want Unsafe, got {error:?}"
    );
}

#[cfg(unix)]
#[test]
fn foreign_owned_remote_directory_is_rejected_when_root_can_chown() {
    if unsafe { libc::geteuid() } != 0 {
        return;
    }
    use std::os::unix::ffi::OsStrExt as _;
    let dir = tempfile::tempdir().unwrap();
    let remote = dir.path().join("remote");
    std::fs::create_dir(&remote).unwrap();
    let name = std::ffi::CString::new(remote.as_os_str().as_bytes()).unwrap();
    assert_eq!(unsafe { libc::chown(name.as_ptr(), 65534, !0) }, 0);
    let error = TunnelMode::load(dir.path()).unwrap_err();
    assert!(
        matches!(error, TunnelConfigError::Unsafe { .. }),
        "want Unsafe, got {error:?}"
    );
}

#[test]
fn cli_accepts_a_complete_named_tunnel() {
    let (mode, rest) = TunnelMode::take_cli_args(args(&[
        "--host",
        "127.0.0.1",
        "--tunnel-name",
        "example-id",
        "--tunnel-credentials",
        "/credentials.json",
        "--tunnel-hostname",
        "troupe.example.com",
        "--port",
        "8190",
    ]))
    .unwrap();
    assert_eq!(
        mode,
        Some(TunnelMode::Named {
            tunnel_id: "example-id".into(),
            credentials_file: "/credentials.json".into(),
            hostname: "troupe.example.com".into(),
        })
    );
    assert_eq!(rest, args(&["--host", "127.0.0.1", "--port", "8190"]));
}

#[test]
fn cli_accepts_a_valid_public_url() {
    let (mode, rest) = TunnelMode::take_cli_args(args(&[
        "--public-url",
        "https://x.example",
    ]))
    .unwrap();
    assert_eq!(
        mode,
        Some(TunnelMode::External {
            url: "https://x.example".into()
        })
    );
    assert!(rest.is_empty());
}

#[test]
fn cli_rejects_invalid_public_urls() {
    for url in [
        "http://x",
        "https://u:p@x",
        "https://x/?a=1",
        "https://x/#f",
    ] {
        assert!(TunnelMode::take_cli_args(args(&["--public-url", url])).is_err());
    }
}

#[test]
fn cli_rejects_partial_or_mixed_tunnel_modes() {
    assert!(TunnelMode::take_cli_args(args(&["--tunnel-name", "example-id"])).is_err());
    assert!(TunnelMode::take_cli_args(args(&[
        "--public-url",
        "https://x.example",
        "--tunnel-name",
        "example-id",
        "--tunnel-credentials",
        "/credentials.json",
        "--tunnel-hostname",
        "troupe.example.com",
    ]))
    .is_err());
}

#[test]
fn cli_rejects_a_missing_value() {
    assert_eq!(
        TunnelMode::take_cli_args(args(&["--tunnel-name"])).unwrap_err(),
        "missing value for --tunnel-name"
    );
}

fn write_connect_config(state: &Path, linked: bool, e2ee_only: bool, token: Option<&str>) {
    let cfg = crate::web::auth::connect_grant::ConnectConfigFile {
        linked,
        e2ee_only,
        managed_hostname: Some("h1.connect.usetroupe.dev".into()),
        managed_tunnel_token: token.map(str::to_string),
        ..Default::default()
    };
    cfg.save(state).unwrap();
}

fn stale_managed() -> TunnelMode {
    TunnelMode::Managed {
        tunnel_token: "cf_stale_token".into(),
        hostname: "old.connect.usetroupe.dev".into(),
    }
}

#[test]
fn saved_managed_falls_back_to_quick_after_unlink() {
    let dir = tempfile::tempdir().unwrap();
    stale_managed().save(dir.path()).unwrap();
    assert_eq!(TunnelMode::load(dir.path()).unwrap(), TunnelMode::Quick);

    write_connect_config(dir.path(), false, false, Some("cf_current_token"));
    assert_eq!(TunnelMode::load(dir.path()).unwrap(), TunnelMode::Quick);
}

#[test]
fn saved_managed_falls_back_to_quick_when_e2ee_only() {
    let dir = tempfile::tempdir().unwrap();
    stale_managed().save(dir.path()).unwrap();
    write_connect_config(dir.path(), true, true, Some("cf_current_token"));
    assert_eq!(TunnelMode::load(dir.path()).unwrap(), TunnelMode::Quick);
}

#[test]
fn saved_managed_uses_current_connect_credentials_not_the_persisted_token() {
    let dir = tempfile::tempdir().unwrap();
    stale_managed().save(dir.path()).unwrap();
    write_connect_config(dir.path(), true, false, Some("cf_current_token"));
    assert_eq!(
        TunnelMode::load(dir.path()).unwrap(),
        TunnelMode::Managed {
            tunnel_token: "cf_current_token".into(),
            hostname: "h1.connect.usetroupe.dev".into(),
        }
    );
}

#[test]
fn explicit_quick_survives_reload_on_a_connect_eligible_host() {
    let dir = tempfile::tempdir().unwrap();
    write_connect_config(dir.path(), true, false, Some("cf_current_token"));
    assert!(matches!(
        TunnelMode::load(dir.path()).unwrap(),
        TunnelMode::Managed { .. }
    ));

    TunnelMode::Quick.save(dir.path()).unwrap();
    assert_eq!(TunnelMode::load(dir.path()).unwrap(), TunnelMode::Quick);
}

#[test]
fn use_connect_clears_a_saved_quick_override() {
    let dir = tempfile::tempdir().unwrap();
    TunnelMode::Quick.save(dir.path()).unwrap();
    write_connect_config(dir.path(), true, false, Some("cf_current_token"));
    assert_eq!(TunnelMode::load(dir.path()).unwrap(), TunnelMode::Quick);

    let current = TunnelMode::Managed {
        tunnel_token: "cf_current_token".into(),
        hostname: "h1.connect.usetroupe.dev".into(),
    };
    assert_eq!(TunnelMode::use_connect(dir.path()).unwrap(), current);
    assert!(!dir.path().join("remote/routes.json").exists());
    assert_eq!(TunnelMode::load(dir.path()).unwrap(), current);

    write_connect_config(dir.path(), false, false, Some("cf_current_token"));
    assert_eq!(TunnelMode::load(dir.path()).unwrap(), TunnelMode::Quick);
}

#[test]
fn use_connect_refuses_unlinked_or_e2ee_hosts_and_keeps_the_saved_mode() {
    let dir = tempfile::tempdir().unwrap();
    TunnelMode::Quick.save(dir.path()).unwrap();
    let error = TunnelMode::use_connect(dir.path()).unwrap_err().to_string();
    assert!(error.contains("Link this host to Troupe Connect"), "{error}");

    write_connect_config(dir.path(), true, true, Some("cf_current_token"));
    let error = TunnelMode::use_connect(dir.path()).unwrap_err().to_string();
    assert!(error.contains("end-to-end encrypted relay only"), "{error}");

    write_connect_config(dir.path(), true, false, None);
    let error = TunnelMode::use_connect(dir.path()).unwrap_err().to_string();
    assert!(error.contains("not assigned this host an address"), "{error}");
    assert!(dir.path().join("remote/routes.json").exists());
}

#[test]
fn managed_request_deserializes_without_a_token() {
    let mode: TunnelMode = serde_json::from_str(r#"{"mode":"managed"}"#).unwrap();
    assert!(matches!(mode, TunnelMode::Managed { .. }));
}

#[test]
fn connect_choice_reports_availability_without_the_token() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(
        ConnectTunnelChoice::load(dir.path()).unavailable_reason,
        Some(ConnectTunnelUnavailable::NotLinked)
    );
    write_connect_config(dir.path(), true, true, Some("cf_current_token"));
    assert_eq!(
        ConnectTunnelChoice::load(dir.path()).unavailable_reason,
        Some(ConnectTunnelUnavailable::E2eeOnly)
    );
    write_connect_config(dir.path(), true, false, None);
    assert_eq!(
        ConnectTunnelChoice::load(dir.path()).unavailable_reason,
        Some(ConnectTunnelUnavailable::NotProvisioned)
    );
    write_connect_config(dir.path(), true, false, Some("cf_current_token"));
    let choice = ConnectTunnelChoice::load(dir.path());
    assert!(choice.available);
    assert_eq!(choice.hostname.as_deref(), Some("h1.connect.usetroupe.dev"));
    let json = serde_json::to_string(&choice).unwrap();
    assert!(!json.contains("cf_current_token"), "{json}");
    assert!(json.contains("\"unavailableReason\":null"), "{json}");
}

#[test]
fn public_address_is_blocked_exactly_when_e2ee_only_is_saved() {
    let dir = tempfile::tempdir().unwrap();
    assert!(!public_address_blocked(dir.path()));

    write_connect_config(dir.path(), true, false, Some("cf_current_token"));
    assert!(!public_address_blocked(dir.path()));

    write_connect_config(dir.path(), true, true, None);
    assert!(public_address_blocked(dir.path()));

    write_connect_config(dir.path(), false, true, None);
    assert!(public_address_blocked(dir.path()));
}

#[test]
fn an_unreadable_connect_config_reads_like_the_connect_status() {
    let dir = tempfile::tempdir().unwrap();
    write_connect_config(dir.path(), true, true, None);
    std::fs::write(dir.path().join("remote/connect.json"), b"{not json").unwrap();
    assert!(!crate::remote::connect_service::current_status(dir.path()).e2ee_only);
    assert!(!public_address_blocked(dir.path()));
}
