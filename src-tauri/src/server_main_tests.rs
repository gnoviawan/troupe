use super::effective_bind_mode_for_start;
use termul_manager_lib::web::config::BindMode;
use termul_manager_lib::web::host_policy::{ensure_bind_allowed, RemotePolicy};

#[test]
fn off_refuses_the_setup_mode_network_bind() {
    let bind = effective_bind_mode_for_start(true, false, Some(BindMode::Localhost));
    assert_eq!(bind, Some(BindMode::All));
    let error = ensure_bind_allowed(RemotePolicy::Off, bind == Some(BindMode::All)).unwrap_err();
    assert_eq!(error.to_string(), "Turned off by your administrator");
}

#[test]
fn off_refuses_an_explicit_primary_network_bind() {
    let bind = effective_bind_mode_for_start(false, false, Some(BindMode::All));
    assert_eq!(bind, Some(BindMode::All));
    assert!(ensure_bind_allowed(RemotePolicy::Off, bind == Some(BindMode::All)).is_err());
}

#[test]
fn off_keeps_loopback_and_explicit_setup_host_choices_available() {
    let explicit_loopback = effective_bind_mode_for_start(true, true, Some(BindMode::Localhost));
    assert_eq!(explicit_loopback, Some(BindMode::Localhost));
    assert!(ensure_bind_allowed(RemotePolicy::Off, explicit_loopback == Some(BindMode::All)).is_ok());

    let normal_loopback = effective_bind_mode_for_start(false, false, Some(BindMode::Localhost));
    assert!(ensure_bind_allowed(RemotePolicy::Off, normal_loopback == Some(BindMode::All)).is_ok());
}
