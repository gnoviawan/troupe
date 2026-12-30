//! The host-wide "Require approval for new devices" setting (owner decision,
//! 2026-12-13, reversing #2840 H2).
//!
//! Off (the default): a device that proves the host owner's Troupe Connect
//! account gets the access ceiling at once. A device that enrolled view-only
//! only because the ceiling was view-only then is raised to the ceiling the
//! next time it presents a freshly verified owner grant. A stored credential
//! never raises access, and a device the owner decided about (or any device
//! enrolled before `ceilingCappedDevices` existed) keeps its access.
//! On: new devices enter the pending flow and wait for the owner.

use serde::Serialize;
use troupe_protocol::ws::{DeviceAccess, DeviceApproval, DeviceApprovedEvent, DevicePublic};

use super::devices::{
    approval_code_matches, approve_device, public_device, ManagementError,
    DEVICE_APPROVAL_CODE_INVALID_CODE, DEVICE_APPROVAL_CODE_INVALID_MESSAGE,
    DEVICE_MANAGEMENT_UNAVAILABLE_CODE, DEVICE_MANAGEMENT_UNAVAILABLE_MESSAGE,
};
use super::principal::RemoteAuth;
use super::registry::{Access, Approval, Device, DeviceOrigin, DeviceRegistry};

/// Refusal for `devices approve --code` when more than one waiting device
/// shows the same code: the owner must pick one by id.
pub const DEVICE_APPROVAL_CODE_AMBIGUOUS_CODE: &str = "DEVICE_APPROVAL_CODE_AMBIGUOUS";
pub const DEVICE_APPROVAL_CODE_AMBIGUOUS_MESSAGE: &str =
    "more than one device shows this code; approve it by id with `troupe-server devices approve <id>`";

/// Whether an existing account device is raised to full access when it
/// presents a freshly verified owner grant. Call only on that path. `ceiling`
/// is the access a new device would get on this connection, already capped
/// by the remote-writes switch and policy.
pub(crate) fn upgrades_to_full_access(
    registry: &DeviceRegistry,
    device: &Device,
    ceiling: &Access,
) -> bool {
    !registry.require_approval
        && matches!(ceiling, Access::FullControl)
        && device.origin == DeviceOrigin::Connect
        && !device.revoked
        && matches!(device.approval, Approval::Approved)
        && matches!(device.access, Access::ViewOnly)
        && registry
            .ceiling_capped_devices
            .iter()
            .any(|id| id == &device.id)
}

/// `device.enrolled` payload: secret-free, for the managers' "New device
/// signed in" notice.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DeviceEnrolledEvent {
    device_id: String,
    name: String,
    platform: String,
    access: DeviceAccess,
    approval: DeviceApproval,
}

fn unavailable() -> ManagementError {
    ManagementError {
        code: DEVICE_MANAGEMENT_UNAVAILABLE_CODE,
        message: DEVICE_MANAGEMENT_UNAVAILABLE_MESSAGE,
    }
}

impl RemoteAuth {
    pub(crate) fn require_approval(&self) -> bool {
        self.with_registry(|registry| registry.require_approval)
    }

    /// Change the setting live and persist it in `remote/devices.json`.
    pub(crate) fn set_require_approval(&self, require: bool) -> Result<bool, ManagementError> {
        let mut registry = self.registry.write();
        if registry.require_approval != require {
            registry
                .set_require_approval(self.dir(), require)
                .map_err(|_| {
                    log::warn!("Remote device approval setting could not be saved");
                    unavailable()
                })?;
        }
        log::info!("Remote device approval setting is now requireApproval={require}");
        Ok(require)
    }

    /// Tell managers an account device now has full access, the event an
    /// owner approval sends.
    pub(crate) fn emit_device_approved(&self, device: &Device) {
        let payload = serde_json::to_value(DeviceApprovedEvent {
            device_id: device.id.clone(),
            access: public_device(device).access,
        })
        .expect("device approved event serializes");
        self.emit_device_management_event("device.approved", payload);
    }

    /// Tell managers a new device row exists (`device.enrolled`).
    pub(crate) fn emit_device_enrolled(&self, device: &Device) {
        let public = public_device(device);
        let payload = serde_json::to_value(DeviceEnrolledEvent {
            device_id: public.id,
            name: public.name,
            platform: public.platform,
            access: public.access,
            approval: public.approval,
        })
        .expect("device enrolled event serializes");
        self.emit_device_management_event("device.enrolled", payload);
    }
}

/// The one waiting device (pending, or asking to make changes) whose open
/// code is `code`. No match and more than one match are both refusals.
pub(crate) fn device_showing_code<'a>(
    devices: &'a [Device],
    code: &str,
) -> Result<&'a Device, ManagementError> {
    let mut matches = devices.iter().filter(|device| {
        !device.revoked
            && device.awaits_owner()
            && device
                .approval_code_hash
                .as_deref()
                .is_some_and(|hash| approval_code_matches(code, hash))
    });
    match (matches.next(), matches.next()) {
        (Some(device), None) => Ok(device),
        (None, _) => {
            log::warn!("Remote device approval by code refused: no waiting device shows it");
            Err(ManagementError {
                code: DEVICE_APPROVAL_CODE_INVALID_CODE,
                message: DEVICE_APPROVAL_CODE_INVALID_MESSAGE,
            })
        }
        (Some(_), Some(_)) => {
            log::warn!("Remote device approval by code refused: the code is ambiguous");
            Err(ManagementError {
                code: DEVICE_APPROVAL_CODE_AMBIGUOUS_CODE,
                message: DEVICE_APPROVAL_CODE_AMBIGUOUS_MESSAGE,
            })
        }
    }
}

/// `troupe-server devices approve --code` on a running server: approve the
/// device [`device_showing_code`] finds, with the same check as
/// `devices.approve`. `None` access keeps a pending device's requested
/// access and gives a request to make changes full control.
pub(crate) fn approve_device_by_code(
    auth: &RemoteAuth,
    code: &str,
    access: Option<Access>,
) -> Result<DevicePublic, ManagementError> {
    let device =
        auth.with_registry(|registry| device_showing_code(&registry.devices, code).cloned())?;
    let access = access.unwrap_or(if device.changes_requested() {
        Access::FullControl
    } else {
        device.access.clone()
    });
    approve_device(auth, &device.id, code, access)
}

#[cfg(test)]
#[path = "device_approval_tests.rs"]
mod tests;
