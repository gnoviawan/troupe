//! `devices.*`: trust administration for paired remote devices.

use super::*;
use crate::web::auth::devices::{
    approval_code_hash, approve_device_by, emit_device_access_changed, ensure_can_approve, ensure_manager, forget_device_by, list_devices, reject_device,
    request_device_changes, restore_device, revoke_device, set_device_access_and_wake, set_device_can_approve,
    ManagementError, RejectOutcome,
};
use crate::web::auth::principal::RemoteAuth;
use crate::web::auth::registry::Access;
use troupe_protocol::ws::{
    DeviceAccess, DeviceApprovedEvent, DeviceRevokedEvent, DevicesApprovePayload, DevicesListPayload,
    DevicesListReply, DevicesRejectPayload, DevicesRejectReply, DevicesRevokePayload, DevicesRevokeReply,
    DevicesForgetPayload, DevicesForgetReply, DevicesRequestChangesPayload, DevicesRequestChangesReply,
    DevicesRestorePayload, DevicesSetAccessPayload, DeviceSetCanApprovePayload,
};

fn refusal(id: String, error: ManagementError) -> WsReply {
    WsReply::err_with_code(id, error.code, error.message)
}

fn authorized(
    id: &str,
    env: &HandlerEnv,
) -> Result<(std::sync::Arc<RemoteAuth>, crate::web::auth::principal::DevicePrincipal), Box<WsReply>> {
    let Some(principal) = env.principal.get().cloned() else {
        return Err(Box::new(WsReply::err_with_code(
            id,
            crate::web::auth::devices::DEVICE_MANAGEMENT_FORBIDDEN_CODE,
            crate::web::auth::devices::DEVICE_MANAGEMENT_FORBIDDEN_MESSAGE,
        )));
    };
    let Some(auth) = env.remote_auth() else {
        return Err(Box::new(WsReply::err_with_code(
            id,
            crate::web::auth::devices::DEVICE_MANAGEMENT_UNAVAILABLE_CODE,
            crate::web::auth::devices::DEVICE_MANAGEMENT_UNAVAILABLE_MESSAGE,
        )));
    };
    if let Err(error) = ensure_manager(&principal, &auth) {
        return Err(Box::new(refusal(id.to_string(), error)));
    }
    Ok((auth, principal))
}

fn parse_payload<T: serde::de::DeserializeOwned>(
    id: &str,
    payload: &Value,
    request: &str,
) -> Result<T, Box<WsReply>> {
    serde_json::from_value(payload.clone()).map_err(|_| {
        Box::new(WsReply::err(
            id,
            WsErrorCode::Unsupported,
            format!("malformed {request} payload"),
        ))
    })
}

fn wire_access(access: DeviceAccess) -> Access {
    match access {
        DeviceAccess::ViewOnly => Access::ViewOnly,
        DeviceAccess::FullControl => Access::FullControl,
    }
}

const DEVICE_TEARDOWN_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(2);

async fn wait_for_device_teardowns(teardowns: Vec<tokio::sync::watch::Receiver<bool>>) {
    if teardowns.is_empty() {
        return;
    }
    let wait = async move {
        for mut teardown in teardowns {
            let _ = teardown.wait_for(|complete| *complete).await;
        }
    };
    if tokio::time::timeout(DEVICE_TEARDOWN_TIMEOUT, wait).await.is_err() {
        log::warn!("Remote device revocation teardown did not finish before acknowledgement");
    }
}

pub(super) async fn handle_devices_list(id: String, payload: &Value, env: &HandlerEnv) -> WsReply {
    let (auth, _) = match authorized(&id, env) {
        Ok(value) => value,
        Err(reply) => return *reply,
    };
    let _: DevicesListPayload = match parse_payload(&id, payload, "devices.list") {
        Ok(payload) => payload,
        Err(reply) => return *reply,
    };
    ok_with_payload(id, &DevicesListReply(list_devices(&auth)))
}

pub(super) async fn handle_devices_revoke(id: String, payload: &Value, env: &HandlerEnv) -> WsReply {
    let (auth, principal) = match authorized(&id, env) {
        Ok(value) => value,
        Err(reply) => return *reply,
    };
    let payload: DevicesRevokePayload = match parse_payload(&id, payload, "devices.revoke") {
        Ok(payload) => payload,
        Err(reply) => return *reply,
    };
    if let Err(error) = revoke_device(&auth, &payload.device_id) {
        return refusal(id, error);
    }
    // The registry write is already committed. Close `/ws` first, then drop
    // HTTP sessions, then cancel `/terminal/ws`; each terminal connection's
    // teardown detaches its attachments without killing their PTYs.
    let self_revoke = principal.device_id() == payload.device_id;
    let except = self_revoke.then(|| env.connection_id.to_string());
    auth.close_device_ws_sockets_except(&payload.device_id, except.as_deref()).await;
    if let Some(web_auth) = env.web_auth.as_ref() {
        web_auth.sessions.drop_device(&payload.device_id);
    }
    let teardowns = auth.cancel_device_sockets_except(&payload.device_id, except.as_deref());
    auth.emit_device_management_event(
        "device.revoked",
        serde_json::to_value(DeviceRevokedEvent {
            device_id: payload.device_id.clone(),
        })
        .expect("device revoked event serializes"),
    );
    wait_for_device_teardowns(teardowns).await;
    ok_with_payload(
        id,
        &DevicesRevokeReply {
            device_id: payload.device_id,
            revoked: troupe_protocol::True,
        },
    )
}

pub(super) async fn handle_devices_approve(id: String, payload: &Value, env: &HandlerEnv) -> WsReply {
    let (auth, _) = match authorized(&id, env) {
        Ok(value) => value,
        Err(reply) => return *reply,
    };
    let by = super::dispatch::approving_principal(env);
    let payload: DevicesApprovePayload = match parse_payload(&id, payload, "devices.approve") {
        Ok(payload) => payload,
        Err(reply) => return *reply,
    };
    match approve_device_by(
        &auth,
        by.as_ref(),
        &payload.device_id,
        &payload.approval_code,
        wire_access(payload.access),
    ) {
        Ok(device) => {
            auth.emit_device_management_event(
                "device.approved",
                serde_json::to_value(DeviceApprovedEvent {
                    device_id: device.id.clone(),
                    access: payload.access,
                })
                .expect("device approved event serializes"),
            );
            ok_with_payload(id, &device)
        }
        Err(error) => refusal(id, error),
    }
}

pub(super) async fn handle_devices_reject(id: String, payload: &Value, env: &HandlerEnv) -> WsReply {
    let (auth, _) = match authorized(&id, env) {
        Ok(value) => value,
        Err(reply) => return *reply,
    };
    let payload: DevicesRejectPayload = match parse_payload(&id, payload, "devices.reject") {
        Ok(payload) => payload,
        Err(reply) => return *reply,
    };
    match reject_device(&auth, &payload.device_id) {
        // Declining a request to make changes keeps the device approved and
        // view-only; tell open device lists so the request row goes away.
        Ok(RejectOutcome::ChangesDeclined(device)) => emit_device_access_changed(&auth, &device),
        Ok(RejectOutcome::Rejected) => {}
        Err(error) => return refusal(id, error),
    }
    ok_with_payload(
        id,
        &DevicesRejectReply {
            device_id: payload.device_id,
            rejected: troupe_protocol::True,
        },
    )
}

/// `devices.restore`: undo a removal. Open device lists refresh on the same
/// `device.approved` event an access change sends.
pub(super) async fn handle_devices_restore(id: String, payload: &Value, env: &HandlerEnv) -> WsReply {
    let (auth, _) = match authorized(&id, env) {
        Ok(value) => value,
        Err(reply) => return *reply,
    };
    let payload: DevicesRestorePayload = match parse_payload(&id, payload, "devices.restore") {
        Ok(payload) => payload,
        Err(reply) => return *reply,
    };
    match restore_device(&auth, &payload.device_id) {
        Ok(device) => {
            emit_device_access_changed(&auth, &device);
            ok_with_payload(id, &device)
        }
        Err(error) => refusal(id, error),
    }
}

/// `devices.forget`: delete a removed or rejected device's record. A removed
/// device has no live sockets left to close. One whose approving is off can
/// only be deleted by a caller that may approve.
pub(super) async fn handle_devices_forget(id: String, payload: &Value, env: &HandlerEnv) -> WsReply {
    let (auth, _) = match authorized(&id, env) {
        Ok(value) => value,
        Err(reply) => return *reply,
    };
    let payload: DevicesForgetPayload = match parse_payload(&id, payload, "devices.forget") {
        Ok(payload) => payload,
        Err(reply) => return *reply,
    };
    let by = super::dispatch::approving_principal(env);
    if let Err(error) = forget_device_by(&auth, by.as_ref(), &payload.device_id) {
        return refusal(id, error);
    }
    auth.emit_device_management_event(
        "device.revoked",
        serde_json::to_value(DeviceRevokedEvent {
            device_id: payload.device_id.clone(),
        })
        .expect("device revoked event serializes"),
    );
    ok_with_payload(
        id,
        &DevicesForgetReply {
            device_id: payload.device_id,
            forgotten: troupe_protocol::True,
        },
    )
}

/// `devices.set_access`: change an approved device's access. Its live sockets
/// wake at once through their cancellation tokens and close with a reconnect
/// (1012, not revoked) close so they re-authenticate with the new access. On a
/// self-change this connection is left to the one-second watchdog so its own
/// acknowledgement is queued ahead of the close.
pub(super) async fn handle_devices_set_access(id: String, payload: &Value, env: &HandlerEnv) -> WsReply {
    let (auth, principal) = match authorized(&id, env) {
        Ok(value) => value,
        Err(reply) => return *reply,
    };
    let payload: DevicesSetAccessPayload = match parse_payload(&id, payload, "devices.set_access") {
        Ok(payload) => payload,
        Err(reply) => return *reply,
    };
    let self_change = principal.device_id() == payload.device_id;
    let except = self_change.then(|| env.connection_id.to_string());
    let by = super::dispatch::approving_principal(env);
    match set_device_access_and_wake(&auth, by.as_ref(), &payload.device_id, wire_access(payload.access), except.as_deref()) {
        Ok(device) => {
            emit_device_access_changed(&auth, &device);
            ok_with_payload(id, &device)
        }
        Err(error) => refusal(id, error),
    }
}

/// `device_set_can_approve`: change whether an approved device may answer
/// permission requests. The outer frame is ledgered (`commandId` required);
/// the handler supplies the live trust-administration authorization. Device
/// lists already refresh from the access-changed announcement, so the same
/// secret-free event carries this change too.
pub(super) async fn handle_device_set_can_approve(id: String, payload: &Value, env: &HandlerEnv) -> WsReply {
    let (auth, _) = match authorized(&id, env) {
        Ok(value) => value,
        Err(reply) => return *reply,
    };
    let payload: DeviceSetCanApprovePayload = match parse_payload(&id, payload, "device_set_can_approve") {
        Ok(payload) => payload,
        Err(reply) => return *reply,
    };
    // The host's own app may turn on any device, its own row included.
    let by = super::dispatch::approving_principal(env);
    if payload.can_approve
        && by.as_ref().is_some_and(|by| by.signed_device().is_some() && by.device_id() == payload.device_id)
    {
        return WsReply::err_with_code(
            id,
            crate::web::auth::devices::APPROVE_SELF_GRANT_CODE,
            crate::web::auth::devices::APPROVE_SELF_GRANT_MESSAGE,
        );
    }
    // Nor may a device that cannot approve turn it on for another one, which
    // could then turn it back on here.
    if let Some(by) = by.as_ref().filter(|_| payload.can_approve) {
        if let Err(error) = ensure_can_approve(by, &auth) {
            return refusal(id, error);
        }
    }
    match set_device_can_approve(&auth, &payload.device_id, payload.can_approve) {
        Ok(device) => {
            emit_device_access_changed(&auth, &device);
            ok_with_payload(id, &device)
        }
        Err(error) => refusal(id, error),
    }
}

/// `devices.request_changes`: the signed device on this connection, approved
/// view-only through Troupe Connect, asks the owner to let it make changes. It
/// gets a six-digit code to show (the open request's own code when it asks
/// again); open device-management screens get a new code through
/// `device.paired`. Refused while this connection's ceiling is view-only.
pub(super) async fn handle_devices_request_changes(id: String, payload: &Value, env: &HandlerEnv) -> WsReply {
    let Some(device_id) = env
        .principal
        .get()
        .and_then(|principal| principal.signed_device())
        .map(|(device_id, _, _)| device_id.to_string())
    else {
        return WsReply::err_with_code(
            id,
            crate::web::auth::devices::DEVICE_CHANGES_NOT_ALLOWED_CODE,
            crate::web::auth::devices::DEVICE_CHANGES_NOT_ALLOWED_MESSAGE,
        );
    };
    let Some(auth) = env.remote_auth() else {
        return WsReply::err_with_code(
            id,
            crate::web::auth::devices::DEVICE_MANAGEMENT_UNAVAILABLE_CODE,
            crate::web::auth::devices::DEVICE_MANAGEMENT_UNAVAILABLE_MESSAGE,
        );
    };
    let _: DevicesRequestChangesPayload = match parse_payload(&id, payload, "devices.request_changes") {
        Ok(payload) => payload,
        Err(reply) => return *reply,
    };
    let issued = request_device_changes(
        &auth,
        &device_id,
        crate::web::host_policy::current(),
        env.connect_access_ceiling.clone(),
        crate::web::auth::change_requests::now_ms(),
    );
    match issued {
        Ok(issued) => {
            // Only a new code reaches this computer's device lists; handing
            // back the open request's code leaves them as they are. A request
            // the owner already answered, or one that has since been given
            // another code, is not announced.
            if issued.fresh {
                let issued_hash = approval_code_hash(&issued.approval_code);
                if let Some(device) = auth.device(&device_id).filter(|device| {
                    device.changes_requested()
                        && device.approval_code_hash.as_deref() == Some(issued_hash.as_str())
                }) {
                    auth.emit_device_paired(&device, Some(issued.approval_code.clone()), false);
                }
            }
            ok_with_payload(
                id,
                &DevicesRequestChangesReply {
                    device_id,
                    approval_code: issued.approval_code,
                },
            )
        }
        Err(error) => refusal(id, error),
    }
}
