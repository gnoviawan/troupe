use super::*;
use crate::web::troupe_mcp::tests::SWITCH;

fn host(dir: &Path, local_listener: bool) -> Host {
    Host {
        state_dir: dir.to_path_buf(),
        local_listener,
        install_helper: false,
        local_error: Mutex::new(None),
        applying: tokio::sync::Mutex::new(()),
        unsaved: Mutex::new(None),
    }
}

fn free_port() -> u16 {
    let probe = std::net::TcpListener::bind("127.0.0.1:0").expect("probe port");
    probe.local_addr().expect("probe address").port()
}

#[test]
fn ports_outside_the_usable_range_are_refused() {
    for port in [0, 80, MIN_PORT - 1, MAX_PORT + 1] {
        let change = SettingsChange {
            port: Some(port),
            ..SettingsChange::default()
        };
        assert_eq!(validate(&change), Err(ControlError::InvalidPort(port)));
    }
    let fine = SettingsChange {
        port: Some(settings::DEFAULT_PORT),
        ..SettingsChange::default()
    };
    assert_eq!(validate(&fine), Ok(()));
    assert!(ControlError::InvalidPort(80).message().contains("1024"));
}

#[test]
fn unknown_fields_in_a_change_are_refused() {
    let parsed: Result<SettingsChange, _> =
        serde_json::from_value(serde_json::json!({ "enabled": true, "token": "x" }));
    assert!(parsed.is_err());
    let parsed: SettingsChange =
        serde_json::from_value(serde_json::json!({ "allowApprovals": true })).expect("parses");
    assert_eq!(parsed.allow_approvals, Some(true));
    assert_eq!(parsed.enabled, None);
}

#[tokio::test]
async fn a_server_without_a_local_listener_shows_none() {
    let _switch = SWITCH.lock().await;
    let dir = tempfile::tempdir().expect("tempdir");
    let host = host(dir.path(), false);
    let status = apply_on(
        &host,
        SettingsChange {
            enabled: Some(true),
            allow_approvals: Some(true),
            ..SettingsChange::default()
        },
    )
    .await
    .expect("applied");
    assert!(status.enabled && status.allow_approvals);
    assert_eq!(status.local, None);
    assert_eq!(status.path, "/mcp");
    assert!(settings::is_enabled() && settings::approvals_allowed());
    assert!(
        !super::super::discovery::path(dir.path()).exists(),
        "a server without a local listener writes no discovery file"
    );

    apply_on(
        &host,
        SettingsChange {
            enabled: Some(false),
            allow_approvals: Some(false),
            ..SettingsChange::default()
        },
    )
    .await
    .expect("applied");
    assert!(!settings::is_enabled() && !settings::approvals_allowed());
}

#[tokio::test]
async fn turning_it_on_and_off_starts_and_stops_the_local_listener() {
    let _switch = SWITCH.lock().await;
    let dir = tempfile::tempdir().expect("tempdir");
    let host = host(dir.path(), true);
    let port = free_port();
    let on = apply_on(
        &host,
        SettingsChange {
            enabled: Some(true),
            port: Some(port),
            ..SettingsChange::default()
        },
    )
    .await
    .expect("turned on");
    let local = on.local.expect("a desktop host shows its listener");
    assert_eq!(local.error, None);
    let listening = local.port.expect("listening");
    assert!(
        (port..=port + super::local::PORT_FALLBACKS).contains(&listening),
        "{listening} near {port}"
    );
    let discovery = super::super::discovery::path(dir.path());
    let endpoint = super::super::discovery::read(&discovery).expect("discovery written");
    assert_eq!(endpoint.port, listening);

    let off = apply_on(
        &host,
        SettingsChange {
            enabled: Some(false),
            ..SettingsChange::default()
        },
    )
    .await
    .expect("turned off");
    assert!(!off.enabled);
    assert_eq!(off.local.expect("still shown").port, None);
    assert!(
        !discovery.exists(),
        "turning off removes the discovery file"
    );
    assert!(local::listener().listening().is_none());
}

#[test]
fn an_unsaved_change_stays_in_the_status_until_a_save_succeeds() {
    let dir = tempfile::tempdir().expect("tempdir");
    let host = host(dir.path(), false);
    *host.unsaved.lock() = Some("disk full".into());
    let status = status_of(&host, settings::current());
    assert_eq!(status.not_saved.as_deref(), Some("disk full"));
    *host.unsaved.lock() = None;
    assert_eq!(status_of(&host, settings::current()).not_saved, None);
}
