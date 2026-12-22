#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Effective write-peer enforcement for pairing redemption over real `/ws`
//! and `/terminal/ws` upgrades, plus trust-administration refusal for devices
//! enrolled view-only through a proxy-marked loopback connection.

use super::tests::{ws_read_frame, ws_test_app_state, ws_write_frame};
use super::*;
use crate::web::auth::challenge::{now, TestClientKey};
use crate::web::auth::devices::approval_code_hash;
use crate::web::auth::principal::{DevicePrincipal, RemoteAuth};
use crate::web::auth::registry::{Access, Approval, Device, DeviceOrigin, DeviceRegistry};
use crate::web::auth::{WebAuth, WebAuthToken};
use crate::web::host_policy::RemotePolicy;
use crate::web::terminal_ws::terminal_ws_upgrade;

async fn serve_pairing_host(
    dir: &std::path::Path,
    allow_remote_writes: bool,
    shared_live_writes_denied: bool,
) -> (u16, tokio::task::JoinHandle<()>) {
    let mut state = ws_test_app_state();
    state.web_auth = Some(Arc::new(WebAuth::new(
        WebAuthToken::new("legacy-bearer").unwrap(),
    )));
    state.connections = ConnectionRuntime::default().with_remote_auth_dir(dir.to_path_buf());
    state.allow_remote_writes = allow_remote_writes;
    state.shared_live_writes_denied = shared_live_writes_denied;

    let app = axum::Router::new()
        .route("/ws", axum::routing::get(ws_upgrade))
        .route("/terminal/ws", axum::routing::get(terminal_ws_upgrade))
        .with_state(state);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = tokio::spawn(async move {
        let _ = axum::serve(
            listener,
            app.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await;
    });
    (port, server)
}

async fn connect_ws(
    port: u16,
    path: &str,
    extra_header: Option<&str>,
) -> tokio::net::TcpStream {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let mut stream = tokio::net::TcpStream::connect(("127.0.0.1", port))
        .await
        .unwrap();
    let extra = extra_header
        .map_or_else(String::new, |name| format!("{name}: 203.0.113.7\r\n"));
    let request = format!(
        "GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n{extra}\r\n"
    );
    stream.write_all(request.as_bytes()).await.unwrap();
    let mut headers = Vec::new();
    let mut byte = [0u8; 1];
    while !headers.ends_with(b"\r\n\r\n") {
        stream.read_exact(&mut byte).await.unwrap();
        headers.push(byte[0]);
    }
    assert!(String::from_utf8_lossy(&headers).contains("101"));
    stream
}

async fn read_auth_challenge(stream: &mut tokio::net::TcpStream) -> Value {
    loop {
        let (opcode, body) = ws_read_frame(stream).await;
        if opcode != 0x1 {
            continue;
        }
        let value: Value = serde_json::from_slice(&body).unwrap();
        if value["type"] == "authChallenge" {
            return value["payload"].clone();
        }
        if value["type"] == WS_BATCH_TYPE {
            if let Some(found) = value["events"]
                .as_array()
                .and_then(|events| events.iter().find(|event| event["type"] == "authChallenge"))
            {
                return found["payload"].clone();
            }
        }
    }
}

async fn read_reply(stream: &mut tokio::net::TcpStream, id: &str) -> Value {
    loop {
        let (opcode, body) = ws_read_frame(stream).await;
        if opcode != 0x1 {
            continue;
        }
        let value: Value = serde_json::from_slice(&body).unwrap();
        if value["id"] == id {
            return value;
        }
    }
}

fn mint_full_control_code(dir: &std::path::Path) -> (Arc<RemoteAuth>, String) {
    let auth = RemoteAuth::shared(dir.to_path_buf()).unwrap();
    let code = auth
        .create_pairing(
            &DevicePrincipal::HostLocal {
                device_id: "pairing-test-host".to_string(),
            },
            Access::FullControl,
            now(),
            RemotePolicy::Unrestricted,
        )
        .unwrap()
        .code;
    (auth, code)
}

#[tokio::test]
async fn ws_proxied_loopback_pairing_redemption_respects_write_policy() {
    for (header, allow_remote_writes, shared_live_writes_denied, expected_access, expected_wire, expected_write) in [
        (Some("cf-connecting-ip"), false, false, Access::ViewOnly, "view-only", false),
        (Some("x-forwarded-for"), false, false, Access::ViewOnly, "view-only", false),
        (Some("cf-connecting-ip"), true, false, Access::FullControl, "full-control", true),
        (Some("cf-connecting-ip"), true, true, Access::ViewOnly, "view-only", false),
        (None, false, false, Access::FullControl, "full-control", true),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let (_auth, code) = mint_full_control_code(dir.path());
        let (port, server) =
            serve_pairing_host(dir.path(), allow_remote_writes, shared_live_writes_denied).await;

        let mut stream = connect_ws(port, "/ws", header).await;
        let challenge = read_auth_challenge(&mut stream).await;
        assert_eq!(challenge["carrier"], "ws");
        let key = TestClientKey::new();
        let payload = key.payload(&challenge, "pairingCode", &code, None);
        let frame = json!({ "id": "pair-auth", "type": "authenticate", "payload": payload });
        ws_write_frame(&mut stream, 0x1, frame.to_string().as_bytes()).await;

        let reply = read_reply(&mut stream, "pair-auth").await;
        assert_eq!(reply["ok"], true, "{reply}");
        assert_eq!(reply["payload"]["device"]["access"], expected_wire, "{reply}");
        assert_eq!(
            reply["payload"]["capabilities"]["write"], expected_write,
            "{reply}"
        );

        let registry = DeviceRegistry::load(dir.path()).unwrap();
        assert_eq!(registry.devices.len(), 1);
        assert_eq!(
            registry.devices[0].access, expected_access,
            "header={header:?} allow={allow_remote_writes} denied={shared_live_writes_denied}"
        );
        server.abort();
    }
}

#[tokio::test]
async fn terminal_ws_proxied_loopback_pairing_redemption_respects_write_policy() {
    for (header, allow_remote_writes, shared_live_writes_denied, expected_access, expected_wire, expected_write) in [
        (Some("cf-connecting-ip"), false, false, Access::ViewOnly, "view-only", false),
        (Some("x-forwarded-for"), false, false, Access::ViewOnly, "view-only", false),
        (Some("cf-connecting-ip"), true, false, Access::FullControl, "full-control", true),
        (Some("cf-connecting-ip"), true, true, Access::ViewOnly, "view-only", false),
        (None, false, false, Access::FullControl, "full-control", true),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let (_auth, code) = mint_full_control_code(dir.path());
        let (port, server) =
            serve_pairing_host(dir.path(), allow_remote_writes, shared_live_writes_denied).await;

        let mut stream = connect_ws(port, "/terminal/ws", header).await;
        let challenge = read_auth_challenge(&mut stream).await;
        assert_eq!(challenge["carrier"], "terminal/ws");
        let key = TestClientKey::new();
        let payload = key.payload(&challenge, "pairingCode", &code, None);
        let frame = json!({ "id": "pair-auth", "type": "authenticate", "payload": payload });
        ws_write_frame(&mut stream, 0x1, frame.to_string().as_bytes()).await;

        let reply = read_reply(&mut stream, "pair-auth").await;
        assert_eq!(reply["success"], true, "{reply}");
        assert_eq!(reply["data"]["device"]["access"], expected_wire, "{reply}");
        assert_eq!(
            reply["data"]["capabilities"]["write"], expected_write,
            "{reply}"
        );

        let registry = DeviceRegistry::load(dir.path()).unwrap();
        assert_eq!(registry.devices.len(), 1);
        assert_eq!(
            registry.devices[0].access, expected_access,
            "header={header:?} allow={allow_remote_writes} denied={shared_live_writes_denied}"
        );
        server.abort();
    }
}

#[tokio::test]
async fn proxied_view_only_paired_device_is_refused_trust_administration() {
    let dir = tempfile::tempdir().unwrap();
    let auth = RemoteAuth::shared(dir.path().to_path_buf()).unwrap();
    let mut seeded = DeviceRegistry::load(dir.path()).unwrap();
    seeded
        .upsert(
            dir.path(),
            Device {
                id: "pending-target".to_string(),
                name: "Pending phone".to_string(),
                platform: "ios".to_string(),
                first_seen: 0,
                last_seen: 0,
                access: Access::ViewOnly,
                approval: Approval::Pending,
                public_spki: "pending-spki".to_string(),
                credential_hash: "pending-hash".to_string(),
                revoked: false,
                can_approve: false,
                approval_code_hash: Some(approval_code_hash("123456")),
                origin: DeviceOrigin::Paired,
                legacy_device_id: None,
            },
        )
        .unwrap();
    auth.refresh().unwrap();

    let (_auth_guard, code) = mint_full_control_code(dir.path());
    let (port, server) = serve_pairing_host(dir.path(), false, false).await;

    let mut stream = connect_ws(port, "/ws", Some("cf-connecting-ip")).await;
    let challenge = read_auth_challenge(&mut stream).await;
    let key = TestClientKey::new();
    let payload = key.payload(&challenge, "pairingCode", &code, None);
    let auth_frame = json!({ "id": "pair-auth", "type": "authenticate", "payload": payload });
    ws_write_frame(&mut stream, 0x1, auth_frame.to_string().as_bytes()).await;

    let auth_reply = read_reply(&mut stream, "pair-auth").await;
    assert_eq!(auth_reply["ok"], true, "{auth_reply}");
    assert_eq!(auth_reply["payload"]["device"]["access"], "view-only", "{auth_reply}");
    let enrolled_id = auth_reply["payload"]["device"]["id"]
        .as_str()
        .unwrap()
        .to_string();

    let stored = DeviceRegistry::load(dir.path()).unwrap();
    let enrolled = stored
        .devices
        .iter()
        .find(|device| device.id == enrolled_id)
        .unwrap();
    assert_eq!(enrolled.access, Access::ViewOnly);

    let create_frame = json!({
        "id": "try-create",
        "type": "pairing.create",
        "payload": { "access": "full-control" },
    });
    ws_write_frame(&mut stream, 0x1, create_frame.to_string().as_bytes()).await;
    let create_reply = read_reply(&mut stream, "try-create").await;
    assert_eq!(create_reply["ok"], false, "{create_reply}");
    assert_eq!(
        create_reply["err"]["code"], "PAIRING_NOT_AUTHORIZED",
        "{create_reply}"
    );

    let approve_frame = json!({
        "id": "try-approve",
        "type": "devices.approve",
        "payload": {
            "deviceId": "pending-target",
            "approvalCode": "123456",
            "access": "full-control",
        },
    });
    ws_write_frame(&mut stream, 0x1, approve_frame.to_string().as_bytes()).await;
    let approve_reply = read_reply(&mut stream, "try-approve").await;
    assert_eq!(approve_reply["ok"], false, "{approve_reply}");
    assert_eq!(
        approve_reply["err"]["code"], "DEVICE_MANAGEMENT_FORBIDDEN",
        "{approve_reply}"
    );

    let after = DeviceRegistry::load(dir.path()).unwrap();
    let pending = after
        .devices
        .iter()
        .find(|device| device.id == "pending-target")
        .unwrap();
    assert_eq!(pending.approval, Approval::Pending);
    server.abort();
}
