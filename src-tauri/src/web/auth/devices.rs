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
pub const DEVICE_NOT_APPROVED_CODE: &str = "DEVICE_NOT_APPROVED";
pub const DEVICE_NOT_APPROVED_MESSAGE: &str = "only an approved device can change access";
/// Refusal for an access change on a legacy compatibility device: its legacy
/// sockets bypass the registry-backed request guard and access watchdog, so a
/// stored change would not reach them. Rotate it to a signed device first.
pub const DEVICE_ACCESS_COMPAT_UNSUPPORTED_CODE: &str = "DEVICE_ACCESS_COMPAT_UNSUPPORTED";
pub const DEVICE_ACCESS_COMPAT_UNSUPPORTED_MESSAGE: &str =
    "legacy compatibility devices cannot change access; pair the device again to manage its access";
/// Refusal for a full-control change while administrator policy caps remote
/// access at view-only. The message is the policy's own admin text.
pub const REMOTE_POLICY_VIEW_ONLY_CODE: &str = "REMOTE_POLICY_VIEW_ONLY";
/// Refusal for `devices.request_changes` from a device that cannot ask: not a
/// signed Troupe Connect device, not approved, or already able to make changes.
pub const DEVICE_CHANGES_NOT_ALLOWED_CODE: &str = "DEVICE_CHANGES_NOT_ALLOWED";
pub const DEVICE_CHANGES_NOT_ALLOWED_MESSAGE: &str =
    "only an approved view-only Troupe Connect device can ask to make changes";
/// The shared approval-slot limit (pending devices plus open change requests).
pub const DEVICE_PENDING_LIMIT_CODE: &str = "PAIRING_PENDING_LIMIT";
pub const DEVICE_PENDING_LIMIT_MESSAGE: &str = "too many devices are waiting for approval";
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
        changes_requested: device.changes_requested(),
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
    let changes = current.changes_requested();
    if !changes && !matches!(current.approval, Approval::Pending) {
        return Err(error(DEVICE_NOT_PENDING_CODE, DEVICE_NOT_PENDING_MESSAGE));
    }
    if changes {
        refuse_full_control_under_policy(&access, crate::web::host_policy::current())?;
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
    if changes {
        // Wake the device's sockets so they reconnect (1012) with the new
        // access at once; an unchanged view-only access wakes nothing.
        if matches!(public.access, DeviceAccess::FullControl) {
            let _ = auth.cancel_device_sockets_except(device_id, None);
        }
        log::info!("Remote device allowed to make changes ({:?})", public.access);
    } else {
        log::info!("Remote device approved");
    }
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
    let changes = current.changes_requested();
    if !changes && !matches!(current.approval, Approval::Pending) {
        return Err(error(DEVICE_NOT_PENDING_CODE, DEVICE_NOT_PENDING_MESSAGE));
    }
    // A request to make changes asks for full control; an enrollment keeps
    // the access the device requested while pairing.
    let access = access.unwrap_or(if changes { Access::FullControl } else { current.access });
    if changes {
        refuse_full_control_under_policy(&access, crate::web::host_policy::current())?;
    }
    registry.approve(auth.dir(), device_id, access).map_err(|_| unavailable)?;
    let public = registry
        .devices
        .iter()
        .find(|device| device.id == device_id)
        .map(public_device)
        .ok_or(error(DEVICE_NOT_FOUND_CODE, DEVICE_NOT_FOUND_MESSAGE))?;
    drop(registry);
    if changes {
        // Wake the device's sockets so they reconnect (1012) with the new
        // access at once; an unchanged view-only access wakes nothing.
        if matches!(public.access, DeviceAccess::FullControl) {
            let _ = auth.cancel_device_sockets_except(device_id, None);
        }
        log::info!("Remote device allowed to make changes by the host-local operator ({:?})", public.access);
    } else {
        log::info!("Remote device approved by the host-local operator");
    }
    Ok(public)
}

/// Change the access of an approved, non-revoked device. Callers authorize
/// with [`ensure_manager`] (or the host-local control proof) first. Full
/// control is refused while administrator policy forces view-only.
pub(crate) fn set_device_access(
    auth: &RemoteAuth,
    device_id: &str,
    access: Access,
) -> Result<DevicePublic, ManagementError> {
    set_device_access_with_policy(auth, device_id, access, crate::web::host_policy::current())
}

/// [`set_device_access`], then wake the device's live signed sockets (all but
/// `except`, the requesting connection on a self-change) through the same
/// cancellation tokens revocation uses, so they close with 1012
/// `DEVICE_ACCESS_CHANGED` at once instead of on the next watchdog tick. The
/// excluded connection and any socket missed here still converge through the
/// one-second live-state watchdog. An unchanged access wakes nothing.
pub(crate) fn set_device_access_and_wake(
    auth: &RemoteAuth,
    device_id: &str,
    access: Access,
    except: Option<&str>,
) -> Result<DevicePublic, ManagementError> {
    let before = auth.device(device_id).map(|device| device.access);
    let changed = before.as_ref() != Some(&access);
    let device = set_device_access(auth, device_id, access)?;
    if changed {
        auth.cancel_device_sockets_except(device_id, except);
    }
    Ok(device)
}

pub(crate) fn set_device_access_with_policy(
    auth: &RemoteAuth,
    device_id: &str,
    access: Access,
    policy: crate::web::host_policy::RemotePolicy,
) -> Result<DevicePublic, ManagementError> {
    if matches!(access, Access::FullControl) && policy.forces_view_only() {
        log::warn!("Remote device access change refused by administrator policy");
        return Err(error(
            REMOTE_POLICY_VIEW_ONLY_CODE,
            crate::web::host_policy::ADMIN_VIEW_ONLY_MESSAGE,
        ));
    }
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
    if !matches!(current.approval, Approval::Approved) {
        return Err(error(DEVICE_NOT_APPROVED_CODE, DEVICE_NOT_APPROVED_MESSAGE));
    }
    if matches!(current.origin, DeviceOrigin::Compat) {
        log::warn!("Remote device access change refused for a legacy compatibility device");
        return Err(error(
            DEVICE_ACCESS_COMPAT_UNSUPPORTED_CODE,
            DEVICE_ACCESS_COMPAT_UNSUPPORTED_MESSAGE,
        ));
    }
    if current.access != access {
        registry.set_access(auth.dir(), device_id, access).map_err(|_| unavailable)?;
    }
    let public = registry
        .devices
        .iter()
        .find(|device| device.id == device_id)
        .map(public_device)
        .ok_or(error(DEVICE_NOT_FOUND_CODE, DEVICE_NOT_FOUND_MESSAGE))?;
    drop(registry);
    log::info!("Remote device access changed to {:?}", public.access);
    Ok(public)
}

/// Tell every open device-management screen that an approved device's access
/// changed. It reuses the secret-free `device.approved` event (device id and
/// its current access), which the React and Rune device lists already refresh
/// on, so no new event type is needed.
pub(crate) fn emit_device_access_changed(auth: &RemoteAuth, device: &DevicePublic) {
    auth.emit_device_management_event(
        "device.approved",
        serde_json::to_value(troupe_protocol::ws::DeviceApprovedEvent {
            device_id: device.id.clone(),
            access: device.access,
        })
        .expect("device approved event serializes"),
    );
}

/// Close code for a signed socket whose device access changed: 1012 (service
/// restart) makes clients reconnect, unlike the 4001 revoked close.
pub const DEVICE_ACCESS_CHANGED_CLOSE_CODE: u16 = 1012;
pub const DEVICE_ACCESS_CHANGED_REASON: &str = "DEVICE_ACCESS_CHANGED";

/// Whether a socket that authenticated as an approved device with
/// `authenticated_access` must reconnect because the live registry now holds
/// a different access for it. Pending, rejected and revoked states are left
/// to [`super::principal::device_socket_must_close`].
pub(crate) fn device_access_changed(
    auth: &RemoteAuth,
    device_id: &str,
    authenticated_access: &Access,
    authenticated_approval: &Approval,
) -> bool {
    if !matches!(authenticated_approval, Approval::Approved) {
        return false;
    }
    auth.device(device_id).is_some_and(|device| {
        !device.revoked
            && matches!(device.approval, Approval::Approved)
            && &device.access != authenticated_access
    })
}

/// The live-state watchdog verdict for a signed socket that authenticated as
/// `device_id` with `authenticated_access` and `authenticated_approval`: the
/// 4001 revoked close when it may no longer stay, the 1012
/// `DEVICE_ACCESS_CHANGED` reconnect close when only its access changed, and
/// `None` while it may keep running. Every watchdog tick of a signed
/// `/terminal/ws` socket uses this one check, including the tick that runs
/// while a request is pending, so neither close waits for a blocked send.
pub(crate) fn device_watch_close(
    auth: &RemoteAuth,
    device_id: &str,
    authenticated_access: &Access,
    authenticated_approval: &Approval,
) -> Option<(u16, &'static str)> {
    if super::principal::device_socket_must_close(auth.live_state(device_id), authenticated_approval) {
        return Some((4001, super::principal::DEVICE_REVOKED_CODE));
    }
    if device_access_changed(auth, device_id, authenticated_access, authenticated_approval) {
        return Some((DEVICE_ACCESS_CHANGED_CLOSE_CODE, DEVICE_ACCESS_CHANGED_REASON));
    }
    None
}

/// Whether a signed socket's principal now holds a stale access, the
/// [`device_access_changed`] check for an optional principal and service.
pub(crate) fn principal_access_changed(
    auth: Option<&RemoteAuth>,
    principal: Option<&DevicePrincipal>,
) -> bool {
    principal
        .and_then(DevicePrincipal::signed_device)
        .zip(auth)
        .is_some_and(|((device_id, access, approval), auth)| {
            device_access_changed(auth, device_id, access, approval)
        })
}

/// The close frame for a signed socket woken by its device cancellation
/// token. An access change wakes the token too, so a socket whose device is
/// still approved with a different access reconnects with 1012
/// `DEVICE_ACCESS_CHANGED`; every other wake (revocation) keeps the 4001
/// revoked close.
pub(crate) fn device_wake_close(
    auth: Option<&RemoteAuth>,
    principal: Option<&DevicePrincipal>,
) -> (u16, &'static str) {
    if principal_access_changed(auth, principal) {
        (DEVICE_ACCESS_CHANGED_CLOSE_CODE, DEVICE_ACCESS_CHANGED_REASON)
    } else {
        (4001, super::principal::DEVICE_REVOKED_CODE)
    }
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
    if current.changes_requested() {
        // Declining a request to make changes keeps the device view-only.
        registry.set_change_request(auth.dir(), device_id, None).map_err(|_| unavailable)?;
        drop(registry);
        log::info!("Remote device request to make changes declined; it stays view-only");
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

fn refuse_full_control_under_policy(
    access: &Access,
    policy: crate::web::host_policy::RemotePolicy,
) -> Result<(), ManagementError> {
    if matches!(access, Access::FullControl) && policy.forces_view_only() {
        log::warn!("Remote device request to make changes refused by administrator policy");
        return Err(error(
            REMOTE_POLICY_VIEW_ONLY_CODE,
            crate::web::host_policy::ADMIN_VIEW_ONLY_MESSAGE,
        ));
    }
    Ok(())
}

fn six_digit_code() -> Result<String, ManagementError> {
    let mut bytes = [0u8; 4];
    getrandom::getrandom(&mut bytes).map_err(|_| {
        error(DEVICE_MANAGEMENT_UNAVAILABLE_CODE, DEVICE_MANAGEMENT_UNAVAILABLE_MESSAGE)
    })?;
    Ok(format!("{:06}", u32::from_le_bytes(bytes) % 1_000_000))
}

/// `devices.request_changes`: an approved view-only Troupe Connect device
/// asks the owner to let it make changes. Opens (or renews) the request with
/// a fresh six-digit code and returns it for the device to show. The request
/// takes one of the shared approval slots ([`super::pairing::MAX_PENDING_DEVICES`]).
pub(crate) fn request_device_changes(
    auth: &RemoteAuth,
    device_id: &str,
    policy: crate::web::host_policy::RemotePolicy,
) -> Result<(DevicePublic, String), ManagementError> {
    if policy.forces_view_only() {
        log::warn!("Remote device request to make changes refused by administrator policy");
        return Err(error(
            REMOTE_POLICY_VIEW_ONLY_CODE,
            crate::web::host_policy::ADMIN_VIEW_ONLY_MESSAGE,
        ));
    }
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
    if !matches!(current.approval, Approval::Approved)
        || !matches!(current.access, Access::ViewOnly)
        || !matches!(current.origin, DeviceOrigin::Connect)
    {
        log::warn!("Remote device request to make changes refused: device cannot ask");
        return Err(error(
            DEVICE_CHANGES_NOT_ALLOWED_CODE,
            DEVICE_CHANGES_NOT_ALLOWED_MESSAGE,
        ));
    }
    let waiting = registry
        .devices
        .iter()
        .filter(|device| device.id != device_id && device.awaits_owner())
        .count();
    if waiting >= super::pairing::MAX_PENDING_DEVICES {
        log::warn!("Remote device request to make changes refused: approval slots are full");
        return Err(error(DEVICE_PENDING_LIMIT_CODE, DEVICE_PENDING_LIMIT_MESSAGE));
    }
    let code = six_digit_code()?;
    registry
        .set_change_request(auth.dir(), device_id, Some(approval_code_hash(&code)))
        .map_err(|_| unavailable)?;
    let public = registry
        .devices
        .iter()
        .find(|device| device.id == device_id)
        .map(public_device)
        .ok_or(error(DEVICE_NOT_FOUND_CODE, DEVICE_NOT_FOUND_MESSAGE))?;
    drop(registry);
    log::info!("Remote device asked to make changes");
    Ok((public, code))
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
