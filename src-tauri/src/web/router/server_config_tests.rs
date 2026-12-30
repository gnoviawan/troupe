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

const APPROVAL_HOST_LOCAL: &str = "device-approval-host-local-credential";

fn device_approval_app(dir: &std::path::Path) -> (axum::Router, std::sync::Arc<crate::web::auth::principal::RemoteAuth>) {
    let mut host = crate::web::ws::harness::Host::new(|_, _| {});
    host.state.connections = crate::web::connection_runtime::ConnectionRuntime::default()
        .with_remote_auth_dir(dir.to_path_buf());
    let gate = crate::web::auth::WebAuth::new(auth::WebAuthToken::new("device-approval-bearer").unwrap());
    gate.set_host_local_credential(auth::WebAuthToken::new(APPROVAL_HOST_LOCAL).unwrap());
    host.state.web_auth = Some(std::sync::Arc::new(gate));
    let remote_auth = host.state.connections.remote_auth().expect("remote auth");
    let app = axum::Router::new()
        .route("/server/device-approval", axum::routing::post(server_device_approval_post))
        .with_state(host.state);
    (app, remote_auth)
}

fn device_approval_request(
    peer: [u8; 4],
    host_local: bool,
    principal: Option<crate::web::auth::registry::Access>,
    require: bool,
) -> axum::http::Request<axum::body::Body> {
    let mut builder = axum::http::Request::builder()
        .method("POST")
        .uri("/server/device-approval")
        .header("content-type", "application/json")
        .extension(ConnectInfo(SocketAddr::from((peer, 4242))));
    if host_local {
        builder = builder.header(troupe_protocol::HOST_LOCAL_HEADER, APPROVAL_HOST_LOCAL);
    }
    if let Some(access) = principal {
        builder = builder.extension(crate::web::auth::principal::DevicePrincipal::Device {
            device_id: "signed-device".into(),
            access,
            approval: crate::web::auth::registry::Approval::Approved,
        });
    }
    builder
        .body(axum::body::Body::from(format!(r#"{{"requireApproval":{require}}}"#)))
        .unwrap()
}

async fn reply_json(response: Response) -> serde_json::Value {
    let bytes = axum::body::to_bytes(response.into_body(), 64 * 1024).await.unwrap();
    serde_json::from_slice(&bytes).unwrap()
}

#[tokio::test]
async fn device_approval_refuses_devices_without_the_host_local_credential() {
    use crate::web::auth::registry::Access;
    use tower::ServiceExt;
    let dir = tempfile::tempdir().unwrap();
    let (app, remote_auth) = device_approval_app(dir.path());
    for (label, request) in [
        ("view-only device", device_approval_request([127, 0, 0, 1], false, Some(Access::ViewOnly), true)),
        ("full-control device that is not host-local", device_approval_request([127, 0, 0, 1], false, Some(Access::FullControl), true)),
        ("remote peer presenting the host-local credential", device_approval_request([192, 168, 1, 9], true, None, true)),
    ] {
        let reply = reply_json(app.clone().oneshot(request).await.unwrap()).await;
        assert_eq!(reply["success"], false, "{label}: {reply}");
        assert_eq!(reply["code"], "FORBIDDEN", "{label}: {reply}");
    }
    assert!(!remote_auth.require_approval(), "a refused request changes nothing");
}

#[tokio::test]
async fn device_approval_changes_live_for_the_host_local_owner() {
    use tower::ServiceExt;
    let dir = tempfile::tempdir().unwrap();
    let (app, remote_auth) = device_approval_app(dir.path());
    let on = reply_json(app.clone().oneshot(device_approval_request([127, 0, 0, 1], true, None, true)).await.unwrap()).await;
    assert_eq!(on["success"], true, "{on}");
    assert_eq!(on["data"]["requireApproval"], true);
    assert!(remote_auth.require_approval());
    assert!(crate::web::auth::registry::DeviceRegistry::load(dir.path()).unwrap().require_approval);

    let off = reply_json(app.oneshot(device_approval_request([127, 0, 0, 1], true, None, false)).await.unwrap()).await;
    assert_eq!(off["data"]["requireApproval"], false, "{off}");
    assert!(!remote_auth.require_approval());
}

#[test]
fn off_policy_refuses_the_device_approval_setting() {
    let refusal = tunnel_policy_refusal(host_policy::RemotePolicy::Off).expect("refused");
    assert_eq!(refusal.code.as_deref(), Some(host_policy::REMOTE_POLICY_OFF_CODE));
    assert_eq!(DEVICE_APPROVAL_ADMIN.route, "/server/device-approval");
}
