//! Standalone-only `/server/devices` loopback control routes.
//!
//! These handlers are the running-server transport used by
//! `troupe-server devices`. The bearer gate is not sufficient for device
//! trust administration: every handler independently requires the owner-only
//! host-local credential from a direct loopback peer.

use std::net::SocketAddr;
use std::time::Duration;

use axum::extract::{ConnectInfo, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use troupe_protocol::ws::{DeviceAccess, DeviceApprovedEvent, DeviceRevokedEvent};

use crate::web::auth::devices::{
    approve_device_as_operator, emit_device_access_changed, list_devices, reject_device, revoke_device, set_device_access_and_wake,
    set_device_can_approve, ManagementError,
};
use crate::web::auth::device_approval::approve_device_by_code;
use crate::web::auth::principal::RemoteAuth;
use crate::web::auth::registry::Access;
use crate::web::capabilities;
use crate::web::fs_api::IpcBody;
use crate::web::ws::AppState;

/// Exact HTTP control paths. The outer bearer gate deliberately lets these
/// routes through so the handlers can apply the stronger owner-only
/// host-local proof themselves; unknown `/server/devices/*` paths stay behind
/// the ordinary gate and fall through to the static 404/fallback only after
/// authentication.
pub(crate) const CONTROL_PATHS: &[&str] = &[
    "/server/devices",
    "/server/devices/approve",
    "/server/devices/reject",
    "/server/devices/revoke",
    "/server/devices/access",
    "/server/devices/can-approve",
    "/server/devices/approve-code",
    "/server/devices/approval",
];

pub(crate) fn is_control_path(path: &str) -> bool {
    CONTROL_PATHS.contains(&path)
}

pub(crate) const HOST_LOCAL_REQUIRED_CODE: &str = "HOST_LOCAL_REQUIRED";
const HOST_LOCAL_REQUIRED_MESSAGE: &str =
    "device management requires the owner-only host-local credential from a direct loopback connection";

fn ipc_ok<T: Serialize>(data: T) -> IpcBody<Value> {
    IpcBody {
        success: true,
        data: serde_json::to_value(data).ok(),
        error: None,
        code: None,
        receipt: None,
    }
}

fn ipc_err(error: &str, code: &str) -> IpcBody<Value> {
    IpcBody {
        success: false,
        data: None,
        error: Some(error.to_string()),
        code: Some(code.to_string()),
        receipt: None,
    }
}

fn management_refusal(error: ManagementError) -> Response {
    Json(ipc_err(error.message, error.code)).into_response()
}

fn unavailable() -> Response {
    Json(ipc_err(
        crate::web::auth::devices::DEVICE_MANAGEMENT_UNAVAILABLE_MESSAGE,
        crate::web::auth::devices::DEVICE_MANAGEMENT_UNAVAILABLE_CODE,
    ))
    .into_response()
}

fn host_local_operator_proof(peer: SocketAddr, headers: &HeaderMap, state: &AppState) -> bool {
    if !peer.ip().is_loopback()
        || state.shared_live_writes_denied
        || capabilities::names_a_proxy(headers)
    {
        return false;
    }
    let Some(admin) = &state.server_admin else {
        return false;
    };
    let Some(credential) = &admin.host_local_credential else {
        return false;
    };
    use crate::server_devices_proof as proof;
    let value = |name| headers.get(name).and_then(|v| v.to_str().ok());
    let (Some(client), Some(server), Some(mac)) = (
        value(proof::CLIENT_NONCE), value(proof::SERVER_NONCE), value(proof::CLIENT_PROOF),
    ) else { return false; };
    proof::consume(server, client)
        && proof::verify(credential.as_str(), "troupe-control-client", server, client, mac)
}

fn control_admission(
    peer: SocketAddr,
    headers: &HeaderMap,
    state: &AppState,
) -> Result<std::sync::Arc<RemoteAuth>, Box<Response>> {
    if !host_local_operator_proof(peer, headers, state) {
        return Err(Box::new((
            StatusCode::FORBIDDEN,
            Json(ipc_err(HOST_LOCAL_REQUIRED_MESSAGE, HOST_LOCAL_REQUIRED_CODE)),
        )
            .into_response()));
    }
    state.connections.remote_auth().ok_or_else(|| Box::new(unavailable()))
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ServerDeviceIdBody {
    device_id: String,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ServerDeviceApproveBody {
    device_id: String,
    /// Omitted access keeps the access requested while pairing.
    #[serde(default)]
    access: Option<DeviceAccess>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ServerDeviceApproveCodeBody {
    /// The six digits the waiting device shows.
    approval_code: String,
    /// Omitted access keeps a pending device's requested access and gives a
    /// request to make changes full control.
    #[serde(default)]
    access: Option<DeviceAccess>,
}

#[derive(Debug, Deserialize, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ServerDeviceApprovalSetting {
    require_approval: bool,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ServerDeviceAccessBody {
    device_id: String,
    access: DeviceAccess,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ServerDeviceCanApproveBody {
    device_id: String,
    can_approve: bool,
}

#[derive(Debug, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ServerDeviceRejectedReply {
    device_id: String,
    rejected: bool,
}

#[derive(Debug, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ServerDeviceRevokedReply {
    device_id: String,
    revoked: bool,
}

fn registry_access(access: DeviceAccess) -> Access {
    match access {
        DeviceAccess::ViewOnly => Access::ViewOnly,
        DeviceAccess::FullControl => Access::FullControl,
    }
}

/// `GET /server/devices`: owner-only local device list. Registered only on
/// standalone servers, and independently host-local-authenticated because the
/// `/server/` bearer gate alone must never be enough to manage device trust.
pub(crate) async fn control_devices_list(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
) -> Response {
    use crate::server_devices_proof as proof;
    if headers.contains_key(proof::CLIENT_NONCE) && !headers.contains_key(proof::CLIENT_PROOF) {
        if !peer.ip().is_loopback() || state.shared_live_writes_denied || capabilities::names_a_proxy(&headers) {
            return (StatusCode::FORBIDDEN, Json(ipc_err(HOST_LOCAL_REQUIRED_MESSAGE, HOST_LOCAL_REQUIRED_CODE))).into_response();
        }
        let credential = state.server_admin.as_ref().and_then(|a| a.host_local_credential.as_ref());
        let client = headers.get(proof::CLIENT_NONCE).and_then(|v| v.to_str().ok()).filter(|v| proof::valid_nonce(v));
        if let (Some(key), Some(client)) = (credential, client) {
            if let Ok(server) = proof::challenge(client) {
                let mac = proof::proof(key.as_str(), "troupe-control-server", client, &server);
                return Json(serde_json::json!({"serverNonce": server, "serverProof": mac})).into_response();
            }
        }
        return (StatusCode::FORBIDDEN, Json(ipc_err(HOST_LOCAL_REQUIRED_MESSAGE, HOST_LOCAL_REQUIRED_CODE))).into_response();
    }
    let auth = match control_admission(peer, &headers, &state) {
        Ok(auth) => auth,
        Err(response) => return *response,
    };
    Json(ipc_ok(list_devices(&auth))).into_response()
}

/// `POST /server/devices/approve`: host-operator approval. No pairing approval
/// code is requested here because the owner-only host-local credential is the
/// stronger proof; a missing access keeps the access requested during pairing.
pub(crate) async fn control_devices_approve(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(body): Json<ServerDeviceApproveBody>,
) -> Response {
    let auth = match control_admission(peer, &headers, &state) {
        Ok(auth) => auth,
        Err(response) => return *response,
    };
    match approve_device_as_operator(
        &auth,
        &body.device_id,
        body.access.map(registry_access),
    ) {
        Ok(device) => {
            emit_device_approved(&auth, &device);
            Json(ipc_ok(device)).into_response()
        }
        Err(error) => management_refusal(error),
    }
}

fn emit_device_approved(auth: &RemoteAuth, device: &troupe_protocol::ws::DevicePublic) {
    auth.emit_device_management_event(
        "device.approved",
        serde_json::to_value(DeviceApprovedEvent {
            device_id: device.id.clone(),
            access: device.access,
        })
        .expect("device approved event serializes"),
    );
}

/// `POST /server/devices/approve-code`: approve the one waiting device whose
/// open code matches, checked exactly as `devices.approve` checks it. Two
/// devices showing the same code are refused; the owner approves by id.
pub(crate) async fn control_devices_approve_code(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(body): Json<ServerDeviceApproveCodeBody>,
) -> Response {
    let auth = match control_admission(peer, &headers, &state) {
        Ok(auth) => auth,
        Err(response) => return *response,
    };
    match approve_device_by_code(&auth, &body.approval_code, body.access.map(registry_access)) {
        Ok(device) => {
            emit_device_approved(&auth, &device);
            Json(ipc_ok(device)).into_response()
        }
        Err(error) => management_refusal(error),
    }
}

/// `GET /server/devices/approval`: whether new devices wait for the owner.
pub(crate) async fn control_devices_approval_get(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
) -> Response {
    let auth = match control_admission(peer, &headers, &state) {
        Ok(auth) => auth,
        Err(response) => return *response,
    };
    Json(ipc_ok(ServerDeviceApprovalSetting { require_approval: auth.require_approval() })).into_response()
}

/// `POST /server/devices/approval`: change "Require approval for new
/// devices", the same service as `POST /server/device-approval`.
pub(crate) async fn control_devices_approval_post(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(body): Json<ServerDeviceApprovalSetting>,
) -> Response {
    let auth = match control_admission(peer, &headers, &state) {
        Ok(auth) => auth,
        Err(response) => return *response,
    };
    match auth.set_require_approval(body.require_approval) {
        Ok(require_approval) => Json(ipc_ok(ServerDeviceApprovalSetting { require_approval })).into_response(),
        Err(error) => management_refusal(error),
    }
}

/// `POST /server/devices/access`: owner-only access change for an approved
/// device, the same service as `devices.set_access`. The device's live sockets
/// wake at once and reconnect with 1012 to pick the new access up.
pub(crate) async fn control_devices_access(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(body): Json<ServerDeviceAccessBody>,
) -> Response {
    let auth = match control_admission(peer, &headers, &state) {
        Ok(auth) => auth,
        Err(response) => return *response,
    };
    match set_device_access_and_wake(&auth, None, &body.device_id, registry_access(body.access), None) {
        Ok(device) => {
            emit_device_access_changed(&auth, &device);
            Json(ipc_ok(device)).into_response()
        }
        Err(error) => management_refusal(error),
    }
}

/// `POST /server/devices/can-approve`: the owner's choice whether an approved
/// device may approve, the same service as `device_set_can_approve`. The host
/// may turn it on for any device, so the owner always has a way back in.
pub(crate) async fn control_devices_can_approve(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(body): Json<ServerDeviceCanApproveBody>,
) -> Response {
    let auth = match control_admission(peer, &headers, &state) {
        Ok(auth) => auth,
        Err(response) => return *response,
    };
    match set_device_can_approve(&auth, &body.device_id, body.can_approve) {
        Ok(device) => {
            emit_device_access_changed(&auth, &device);
            Json(ipc_ok(device)).into_response()
        }
        Err(error) => management_refusal(error),
    }
}

/// `POST /server/devices/reject`: owner-only rejection of a pending device.
pub(crate) async fn control_devices_reject(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(body): Json<ServerDeviceIdBody>,
) -> Response {
    let auth = match control_admission(peer, &headers, &state) {
        Ok(auth) => auth,
        Err(response) => return *response,
    };
    match reject_device(&auth, &body.device_id) {
        Ok(outcome) => {
            if let crate::web::auth::devices::RejectOutcome::ChangesDeclined(device) = &outcome {
                // Declining a request to make changes keeps the device view-only.
                emit_device_access_changed(&auth, device);
            }
            Json(ipc_ok(ServerDeviceRejectedReply {
                device_id: body.device_id,
                rejected: true,
            }))
            .into_response()
        }
        Err(error) => management_refusal(error),
    }
}

async fn wait_for_device_teardowns(teardowns: Vec<tokio::sync::watch::Receiver<bool>>) {
    if teardowns.is_empty() {
        return;
    }
    let wait = async move {
        for mut teardown in teardowns {
            let _ = teardown.wait_for(|complete| *complete).await;
        }
    };
    if tokio::time::timeout(Duration::from_secs(2), wait).await.is_err() {
        tracing::warn!("Remote device revocation teardown did not finish before acknowledgement");
    }
}

/// `POST /server/devices/revoke`: owner-only revocation. This uses the same
/// registry mutation as `devices.revoke` and then performs the same socket,
/// HTTP-session, and terminal cancellation sequence, so a revoked live device
/// drops rather than merely failing its next registry read.
pub(crate) async fn control_devices_revoke(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(body): Json<ServerDeviceIdBody>,
) -> Response {
    let auth = match control_admission(peer, &headers, &state) {
        Ok(auth) => auth,
        Err(response) => return *response,
    };
    if let Err(error) = revoke_device(&auth, &body.device_id) {
        return management_refusal(error);
    }
    auth.close_device_ws_sockets_except(&body.device_id, None).await;
    if let Some(web_auth) = state.web_auth.as_ref() {
        web_auth.sessions.drop_device(&body.device_id);
    }
    let teardowns = auth.cancel_device_sockets_except(&body.device_id, None);
    auth.emit_device_management_event(
        "device.revoked",
        serde_json::to_value(DeviceRevokedEvent {
            device_id: body.device_id.clone(),
        })
        .expect("device revoked event serializes"),
    );
    wait_for_device_teardowns(teardowns).await;
    Json(ipc_ok(ServerDeviceRevokedReply {
        device_id: body.device_id,
        revoked: true,
    }))
    .into_response()
}

