//! Device trust administration shared by the `/ws` management requests.

use base64::{engine::general_purpose::URL_SAFE_NO_PAD as B64, Engine};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;
use troupe_protocol::ws::{DeviceAccess, DeviceApproval, DeviceOrigin as WireDeviceOrigin, DevicePublic};

use super::principal::{state_refusal, DevicePrincipal, LiveDeviceState, RemoteAuth};
use super::registry::{Access, Approval, Device, DeviceOrigin};

pub const DEVICE_MANAGEMENT_FORBIDDEN_CODE: &str = "DEVICE_MANAGEMENT_FORBIDDEN";
pub const DEVICE_MANAGEMENT_FORBIDDEN_MESSAGE: &str =
    "only an approved full-control device or the host-local operator may manage devices";
pub const DEVICE_NOT_FOUND_CODE: &str = "DEVICE_NOT_FOUND";
pub const DEVICE_NOT_FOUND_MESSAGE: &str = "device is not registered";
pub const DEVICE_APPROVAL_CODE_INVALID_CODE: &str = "DEVICE_APPROVAL_CODE_INVALID";
pub const DEVICE_APPROVAL_CODE_INVALID_MESSAGE: &str = "approval code does not match";
pub const DEVICE_NOT_PENDING_CODE: &str = "DEVICE_NOT_PENDING";
pub const DEVICE_NOT_PENDING_MESSAGE: &str = "device is not waiting for approval";
pub const DEVICE_MANAGEMENT_UNAVAILABLE_CODE: &str = "AUTH_UNAVAILABLE";
pub const DEVICE_MANAGEMENT_UNAVAILABLE_MESSAGE: &str = "device registry unavailable";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ManagementError {
    pub code: &'static str,
    pub message: &'static str,
}

fn error(code: &'static str, message: &'static str) -> ManagementError {
    ManagementError { code, message }
}

/// The public projection of one paired device: no public key and no credential hash.
pub(crate) fn public_device(device: &Device) -> DevicePublic {
    DevicePublic {
        id: device.id.clone(),
        name: device.name.clone(),
        platform: device.platform.clone(),
        first_seen: device.first_seen,
        last_seen: device.last_seen,
        access: match &device.access {
            Access::ViewOnly => DeviceAccess::ViewOnly,
            Access::FullControl => DeviceAccess::FullControl,
        },
        approval: match &device.approval {
            Approval::Pending => DeviceApproval::Pending,
            Approval::Approved => DeviceApproval::Approved,
            Approval::Rejected => DeviceApproval::Rejected,
        },
        revoked: device.revoked,
        origin: match device.origin {
            DeviceOrigin::Paired => WireDeviceOrigin::Paired,
            DeviceOrigin::LegacyEnrolled => WireDeviceOrigin::LegacyEnrolled,
            DeviceOrigin::Connect => WireDeviceOrigin::Connect,
            DeviceOrigin::Compat => WireDeviceOrigin::Compat,
        },
        compat: matches!(device.origin, DeviceOrigin::Compat),
        requires_token_rotation: matches!(device.origin, DeviceOrigin::Compat),
    }
}

pub(crate) fn approval_code_hash(code: &str) -> String {
    B64.encode(Sha256::digest(code.as_bytes()))
}

fn approval_code_matches(code: &str, hash: &str) -> bool {
    if code.len() != 6 || !code.bytes().all(|byte| byte.is_ascii_digit()) {
        return false;
    }
    let Ok(expected) = B64.decode(hash) else {
        return false;
    };
    Sha256::digest(code.as_bytes())
        .as_slice()
        .ct_eq(&expected)
        .into()
}

/// Live trust-administration authorization. A signed device is evaluated
/// against the current registry, not the access snapshot it authenticated
/// with; legacy bearer principals never manage trust.
pub(crate) fn ensure_manager(
    principal: &DevicePrincipal,
    auth: &RemoteAuth,
) -> Result<(), ManagementError> {
    match principal {
        DevicePrincipal::HostLocal { .. } => Ok(()),
        DevicePrincipal::Legacy { .. } => Err(error(
            DEVICE_MANAGEMENT_FORBIDDEN_CODE,
            DEVICE_MANAGEMENT_FORBIDDEN_MESSAGE,
        )),
        DevicePrincipal::Device { device_id, .. } => {
            let state = auth.live_state(device_id);
            if let Some((code, message)) = state_refusal(state) {
                return Err(error(code, message));
            }
            let device = auth.device(device_id).ok_or(error(
                DEVICE_NOT_FOUND_CODE,
                DEVICE_NOT_FOUND_MESSAGE,
            ))?;
            if matches!(device.approval, Approval::Pending) {
                return Err(error(
                    super::principal::DEVICE_PENDING_CODE,
                    super::principal::DEVICE_PENDING_MESSAGE,
                ));
            }
            if matches!(device.access, Access::FullControl) && matches!(state, LiveDeviceState::Approved) {
                Ok(())
            } else {
                Err(error(
                    DEVICE_MANAGEMENT_FORBIDDEN_CODE,
                    DEVICE_MANAGEMENT_FORBIDDEN_MESSAGE,
                ))
            }
        }
    }
}

pub(crate) fn list_devices(auth: &RemoteAuth) -> Vec<DevicePublic> {
    auth.with_registry(|registry| registry.devices.iter().map(public_device).collect())
}

pub(crate) fn approve_device(
    auth: &RemoteAuth,
    device_id: &str,
    approval_code: &str,
    access: Access,
) -> Result<DevicePublic, ManagementError> {
    let unavailable = error(
        DEVICE_MANAGEMENT_UNAVAILABLE_CODE,
        DEVICE_MANAGEMENT_UNAVAILABLE_MESSAGE,
    );
    let mut registry = auth.registry.write();
    let current = registry
        .devices
        .iter()
        .find(|device| device.id == device_id)
        .cloned()
        .ok_or(error(DEVICE_NOT_FOUND_CODE, DEVICE_NOT_FOUND_MESSAGE))?;
    if current.revoked {
        return Err(error(
            super::principal::DEVICE_REVOKED_CODE,
            super::principal::DEVICE_REVOKED_MESSAGE,
        ));
    }
    if !matches!(current.approval, Approval::Pending) {
        return Err(error(DEVICE_NOT_PENDING_CODE, DEVICE_NOT_PENDING_MESSAGE));
    }
    let valid = current
        .approval_code_hash
        .as_deref()
        .is_some_and(|hash| approval_code_matches(approval_code, hash));
    if !valid {
        return Err(error(
            DEVICE_APPROVAL_CODE_INVALID_CODE,
            DEVICE_APPROVAL_CODE_INVALID_MESSAGE,
        ));
    }
    registry.approve(auth.dir(), device_id, access).map_err(|_| unavailable)?;
    let public = registry
        .devices
        .iter()
        .find(|device| device.id == device_id)
        .map(public_device)
        .ok_or(error(DEVICE_NOT_FOUND_CODE, DEVICE_NOT_FOUND_MESSAGE))?;
    drop(registry);
    log::info!("Remote device approved");
    Ok(public)
}

/// Approve a pending device as the host-local operator. Unlike the remote
/// management request this path needs no six-digit approval code: the
/// caller has already proved possession of the owner-only host-local
/// credential. `None` keeps the access the device requested while pairing.
pub(crate) fn approve_device_as_operator(
    auth: &RemoteAuth,
    device_id: &str,
    access: Option<Access>,
) -> Result<DevicePublic, ManagementError> {
    let unavailable = error(
        DEVICE_MANAGEMENT_UNAVAILABLE_CODE,
        DEVICE_MANAGEMENT_UNAVAILABLE_MESSAGE,
    );
    let mut registry = auth.registry.write();
    let current = registry
        .devices
        .iter()
        .find(|device| device.id == device_id)
        .cloned()
        .ok_or(error(DEVICE_NOT_FOUND_CODE, DEVICE_NOT_FOUND_MESSAGE))?;
    if current.revoked {
        return Err(error(
            super::principal::DEVICE_REVOKED_CODE,
            super::principal::DEVICE_REVOKED_MESSAGE,
        ));
    }
    if !matches!(current.approval, Approval::Pending) {
        return Err(error(DEVICE_NOT_PENDING_CODE, DEVICE_NOT_PENDING_MESSAGE));
    }
    let access = access.unwrap_or(current.access);
    registry.approve(auth.dir(), device_id, access).map_err(|_| unavailable)?;
    let public = registry
        .devices
        .iter()
        .find(|device| device.id == device_id)
        .map(public_device)
        .ok_or(error(DEVICE_NOT_FOUND_CODE, DEVICE_NOT_FOUND_MESSAGE))?;
    drop(registry);
    log::info!("Remote device approved by the host-local operator");
    Ok(public)
}

pub(crate) fn reject_device(
    auth: &RemoteAuth,
    device_id: &str,
) -> Result<(), ManagementError> {
    let unavailable = error(
        DEVICE_MANAGEMENT_UNAVAILABLE_CODE,
        DEVICE_MANAGEMENT_UNAVAILABLE_MESSAGE,
    );
    let mut registry = auth.registry.write();
    let current = registry
        .devices
        .iter()
        .find(|device| device.id == device_id)
        .cloned()
        .ok_or(error(DEVICE_NOT_FOUND_CODE, DEVICE_NOT_FOUND_MESSAGE))?;
    if current.revoked {
        return Err(error(
            super::principal::DEVICE_REVOKED_CODE,
            super::principal::DEVICE_REVOKED_MESSAGE,
        ));
    }
    if matches!(current.approval, Approval::Rejected) {
        return Ok(());
    }
    if !matches!(current.approval, Approval::Pending) {
        return Err(error(DEVICE_NOT_PENDING_CODE, DEVICE_NOT_PENDING_MESSAGE));
    }
    registry.reject(auth.dir(), device_id).map_err(|_| unavailable)?;
    drop(registry);
    log::info!("Remote device rejected");
    Ok(())
}

pub(crate) fn revoke_device(
    auth: &RemoteAuth,
    device_id: &str,
) -> Result<(), ManagementError> {
    if auth.device(device_id).is_none() {
        return Err(error(DEVICE_NOT_FOUND_CODE, DEVICE_NOT_FOUND_MESSAGE));
    }
    auth.revoke(device_id).map_err(|_| {
        error(
            DEVICE_MANAGEMENT_UNAVAILABLE_CODE,
            DEVICE_MANAGEMENT_UNAVAILABLE_MESSAGE,
        )
    })?;
    log::info!("Remote device revoked");
    Ok(())
}

#[cfg(test)]
#[path = "devices_tests.rs"]
mod tests;
