//! Typed `/ws` request builders and reply/event decoders for device trust
//! administration (`pairing.create`, `devices.list`, `devices.approve`,
//! `devices.reject`, `devices.revoke`, `devices.restore`, `devices.forget`, `devices.set_access`,
//! `devices.request_changes`, and `device.*` live events).

use serde_json::{Value, json};
use troupe_protocol::ws::{
    DeviceAccess, DeviceApprovedEvent, DeviceEnrolledEvent, DevicePairedEvent, DevicePublic,
    DeviceRevokedEvent,
    DevicesApprovePayload, DevicesForgetPayload, DevicesForgetReply, DevicesListPayload, DevicesListReply, DevicesRejectPayload,
    DevicesRejectReply, DevicesRequestChangesPayload, DevicesRequestChangesReply,
    DevicesRestorePayload, DevicesRevokePayload, DevicesRevokeReply, DevicesSetAccessPayload,
    PairingCreatePayload,
    PairingCreateReply, WsError, WsEvent, WsEventType, WsRequestType,
};

use crate::machine::CallId;
use crate::ws::Command;

/// Build a typed `pairing.create` `/ws` command.
#[must_use]
pub fn pairing_create_command(call: CallId, access: DeviceAccess) -> Command {
    let payload = serde_json::to_value(PairingCreatePayload { access }).unwrap_or_else(|_| json!({}));
    Command::Call {
        call,
        kind: WsRequestType::PairingCreate,
        payload,
        ledgered: false,
    }
}

/// Build a typed `devices.list` `/ws` command.
#[must_use]
pub fn devices_list_command(call: CallId) -> Command {
    let payload = serde_json::to_value(DevicesListPayload {}).unwrap_or_else(|_| json!({}));
    Command::Call {
        call,
        kind: WsRequestType::DevicesList,
        payload,
        ledgered: false,
    }
}

/// Build a typed `devices.approve` `/ws` command.
#[must_use]
pub fn devices_approve_command(
    call: CallId,
    device_id: impl Into<String>,
    approval_code: impl Into<String>,
    access: DeviceAccess,
) -> Command {
    let payload = serde_json::to_value(DevicesApprovePayload {
        device_id: device_id.into(),
        approval_code: approval_code.into(),
        access,
    })
    .unwrap_or_else(|_| json!({}));
    Command::Call {
        call,
        kind: WsRequestType::DevicesApprove,
        payload,
        ledgered: false,
    }
}

/// Build a typed `devices.reject` `/ws` command.
#[must_use]
pub fn devices_reject_command(call: CallId, device_id: impl Into<String>) -> Command {
    let payload = serde_json::to_value(DevicesRejectPayload {
        device_id: device_id.into(),
    })
    .unwrap_or_else(|_| json!({}));
    Command::Call {
        call,
        kind: WsRequestType::DevicesReject,
        payload,
        ledgered: false,
    }
}

/// Build a typed `devices.revoke` `/ws` command.
#[must_use]
pub fn devices_revoke_command(call: CallId, device_id: impl Into<String>) -> Command {
    let payload = serde_json::to_value(DevicesRevokePayload {
        device_id: device_id.into(),
    })
    .unwrap_or_else(|_| json!({}));
    Command::Call {
        call,
        kind: WsRequestType::DevicesRevoke,
        payload,
        ledgered: false,
    }
}

/// Build a typed `devices.restore` `/ws` command.
#[must_use]
pub fn devices_restore_command(call: CallId, device_id: impl Into<String>) -> Command {
    let payload = serde_json::to_value(DevicesRestorePayload {
        device_id: device_id.into(),
    })
    .unwrap_or_else(|_| json!({}));
    Command::Call {
        call,
        kind: WsRequestType::DevicesRestore,
        payload,
        ledgered: false,
    }
}

/// Build a typed `devices.forget` `/ws` command.
#[must_use]
pub fn devices_forget_command(call: CallId, device_id: impl Into<String>) -> Command {
    let payload = serde_json::to_value(DevicesForgetPayload {
        device_id: device_id.into(),
    })
    .unwrap_or_else(|_| json!({}));
    Command::Call {
        call,
        kind: WsRequestType::DevicesForget,
        payload,
        ledgered: false,
    }
}

/// Build a typed `devices.set_access` `/ws` command.
#[must_use]
pub fn devices_set_access_command(
    call: CallId,
    device_id: impl Into<String>,
    access: DeviceAccess,
) -> Command {
    let payload = serde_json::to_value(DevicesSetAccessPayload {
        device_id: device_id.into(),
        access,
    })
    .unwrap_or_else(|_| json!({}));
    Command::Call {
        call,
        kind: WsRequestType::DevicesSetAccess,
        payload,
        ledgered: false,
    }
}

/// Build a typed `devices.request_changes` `/ws` command: THIS approved
/// view-only Troupe Connect device asks to make changes. Never ledgered: the
/// reply carries the comparison code.
#[must_use]
pub fn devices_request_changes_command(call: CallId) -> Command {
    let payload = serde_json::to_value(DevicesRequestChangesPayload {}).unwrap_or_else(|_| json!({}));
    Command::Call {
        call,
        kind: WsRequestType::DevicesRequestChanges,
        payload,
        ledgered: false,
    }
}

/// Decode a `devices.request_changes` reply: the fresh six-digit code.
pub fn decode_devices_request_changes_reply(
    result: Result<Option<Value>, WsError>,
) -> Result<DevicesRequestChangesReply, WsError> {
    let raw = result?.ok_or_else(|| bad_reply("devices.request_changes", "missing payload"))?;
    serde_json::from_value(raw).map_err(|e| bad_reply("devices.request_changes", e))
}

fn bad_reply(what: &str, detail: impl std::fmt::Display) -> WsError {
    WsError {
        code: "bad_reply".into(),
        message: format!("unreadable {what} reply: {detail}"),
        details: None,
    }
}

/// Decode a `pairing.create` reply payload.
pub fn decode_pairing_create_reply(
    result: Result<Option<Value>, WsError>,
) -> Result<PairingCreateReply, WsError> {
    let raw = result?.ok_or_else(|| bad_reply("pairing.create", "missing payload"))?;
    serde_json::from_value(raw).map_err(|e| bad_reply("pairing.create", e))
}

/// Decode a `devices.list` reply payload.
pub fn decode_devices_list_reply(
    result: Result<Option<Value>, WsError>,
) -> Result<Vec<DevicePublic>, WsError> {
    let Some(raw) = result? else {
        return Ok(Vec::new());
    };
    serde_json::from_value::<DevicesListReply>(raw)
        .map(|reply| reply.0)
        .map_err(|e| bad_reply("devices.list", e))
}

/// Decode a `devices.approve` reply payload.
pub fn decode_devices_approve_reply(
    result: Result<Option<Value>, WsError>,
) -> Result<DevicePublic, WsError> {
    let raw = result?.ok_or_else(|| bad_reply("devices.approve", "missing payload"))?;
    serde_json::from_value(raw).map_err(|e| bad_reply("devices.approve", e))
}

/// Decode a `devices.reject` reply payload.
pub fn decode_devices_reject_reply(
    result: Result<Option<Value>, WsError>,
) -> Result<DevicesRejectReply, WsError> {
    let raw = result?.ok_or_else(|| bad_reply("devices.reject", "missing payload"))?;
    serde_json::from_value(raw).map_err(|e| bad_reply("devices.reject", e))
}

/// Decode a `devices.revoke` reply payload.
pub fn decode_devices_revoke_reply(
    result: Result<Option<Value>, WsError>,
) -> Result<DevicesRevokeReply, WsError> {
    let raw = result?.ok_or_else(|| bad_reply("devices.revoke", "missing payload"))?;
    serde_json::from_value(raw).map_err(|e| bad_reply("devices.revoke", e))
}

/// Decode a `devices.restore` reply payload: the restored public device.
pub fn decode_devices_restore_reply(
    result: Result<Option<Value>, WsError>,
) -> Result<DevicePublic, WsError> {
    let raw = result?.ok_or_else(|| bad_reply("devices.restore", "missing payload"))?;
    serde_json::from_value(raw).map_err(|e| bad_reply("devices.restore", e))
}

/// Decode a `devices.forget` reply payload.
pub fn decode_devices_forget_reply(
    result: Result<Option<Value>, WsError>,
) -> Result<DevicesForgetReply, WsError> {
    let raw = result?.ok_or_else(|| bad_reply("devices.forget", "missing payload"))?;
    serde_json::from_value(raw).map_err(|e| bad_reply("devices.forget", e))
}

/// Decode a `devices.set_access` reply payload: the updated public device.
pub fn decode_devices_set_access_reply(
    result: Result<Option<Value>, WsError>,
) -> Result<DevicePublic, WsError> {
    let raw = result?.ok_or_else(|| bad_reply("devices.set_access", "missing payload"))?;
    serde_json::from_value(raw).map_err(|e| bad_reply("devices.set_access", e))
}

/// Live host-level device-trust events delivered over `/ws`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DeviceTrustEvent {
    Paired(DevicePairedEvent),
    Approved(DeviceApprovedEvent),
    Revoked(DeviceRevokedEvent),
    Enrolled(DeviceEnrolledEvent),
}

/// Parse a host-level `device.paired`, `device.approved`, `device.revoked`, or
/// `device.enrolled` event.
#[must_use]
pub fn decode_device_trust_event(event: &WsEvent) -> Option<DeviceTrustEvent> {
    if event.sid.is_some() {
        return None;
    }
    match event.kind {
        WsEventType::DevicePaired => serde_json::from_value::<DevicePairedEvent>(event.payload.clone())
            .ok()
            .map(DeviceTrustEvent::Paired),
        WsEventType::DeviceApproved => serde_json::from_value::<DeviceApprovedEvent>(event.payload.clone())
            .ok()
            .map(DeviceTrustEvent::Approved),
        WsEventType::DeviceRevoked => serde_json::from_value::<DeviceRevokedEvent>(event.payload.clone())
            .ok()
            .map(DeviceTrustEvent::Revoked),
        WsEventType::DeviceEnrolled => serde_json::from_value::<DeviceEnrolledEvent>(event.payload.clone())
            .ok()
            .map(DeviceTrustEvent::Enrolled),
        _ => None,
    }
}

#[cfg(test)]
#[path = "device_trust_tests.rs"]
mod tests;
