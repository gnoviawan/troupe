use super::*;

#[test]
fn off_policy_refuses_tunnel_administration_with_the_typed_policy_error() {
    let refusal = tunnel_policy_refusal(host_policy::RemotePolicy::Off)
        .expect("off policy refuses tunnel administration");
    assert!(!refusal.success);
    assert_eq!(
        refusal.error.as_deref(),
        Some("Turned off by your administrator")
    );
    assert_eq!(refusal.code.as_deref(), Some("REMOTE_POLICY_OFF"));
}

#[test]
fn view_only_policy_refuses_tunnel_administration() {
    let refusal = tunnel_policy_refusal(host_policy::RemotePolicy::ViewOnly)
        .expect("view-only policy refuses tunnel administration");
    assert!(!refusal.success);
    assert_eq!(
        refusal.error.as_deref(),
        Some("administrator policy makes this connection read-only")
    );
    assert_eq!(refusal.code.as_deref(), Some("FORBIDDEN"));
}

#[test]
fn unrestricted_policy_has_no_tunnel_policy_refusal() {
    assert!(tunnel_policy_refusal(host_policy::RemotePolicy::Unrestricted).is_none());
}

#[test]
fn tunnel_status_read_strips_a_share_token_fragment() {
    let status = crate::web::listeners_api::ListenersStatus {
        tunnel_mode: Some(crate::remote::TunnelMode::External {
            url: "https://troupe.example.com".to_string(),
        }),
        tunnel_config_error: None,
        lan: None,
        tunnel: Some("https://troupe.example.com#token=secret".to_string()),
        tunnel_running: true,
        connect_tunnel: crate::remote::tunnel_config::ConnectTunnelChoice {
            available: false,
            hostname: None,
            unavailable_reason: Some(
                crate::remote::tunnel_config::ConnectTunnelUnavailable::NotLinked,
            ),
        },
        remote_writes: false,
    };
    let read = tunnel_status_read(status);
    assert_eq!(read.tunnel.as_deref(), Some("https://troupe.example.com"));
    assert!(!serde_json::to_string(&read).unwrap().contains("secret"));
    assert!(read.tunnel_running);
    assert!(!read.remote_writes);
}

#[test]
fn tunnel_status_read_reports_the_host_remote_writes_setting() {
    let status = crate::web::listeners_api::ListenersStatus {
        tunnel_mode: None,
        tunnel_config_error: None,
        lan: None,
        tunnel: None,
        tunnel_running: false,
        connect_tunnel: crate::remote::tunnel_config::ConnectTunnelChoice {
            available: false,
            hostname: None,
            unavailable_reason: Some(
                crate::remote::tunnel_config::ConnectTunnelUnavailable::NotLinked,
            ),
        },
        remote_writes: true,
    };
    let read = serde_json::to_value(tunnel_status_read(status)).unwrap();
    assert_eq!(read["remoteWrites"], serde_json::json!(true));
}
