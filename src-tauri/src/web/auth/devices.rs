//! Device trust administration shared by the `/ws` management requests.

use base64::{engine::general_purpose::URL_SAFE_NO_PAD as B64, Engine};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;
use troupe_protocol::ws::{DeviceAccess, DeviceApproval, DeviceOrigin as WireDeviceOrigin, DevicePublic};

use super::principal::{state_refusal, DevicePrincipal, LiveDeviceState, RemoteAuth};
use super::registry::{Access, Approval, Device, DeviceOrigin, DeviceRegistry};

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
/// Refusal when a signed device may write but its owner turned off approving
/// for it (or it is not an approved full-control device). It covers answering
/// a request and changing a setting so that agents ask less.
pub const APPROVE_NOT_ALLOWED_CODE: &str = "APPROVE_NOT_ALLOWED";
pub const APPROVE_NOT_ALLOWED_MESSAGE: &str =
    "this device is not allowed to approve, or to let agents ask less";
/// The host-local principal always may approve; it has no registry row whose
/// capability can be edited through device management.
pub const DEVICE_HOST_LOCAL_IMMUTABLE_CODE: &str = "DEVICE_HOST_LOCAL_IMMUTABLE";
pub const DEVICE_HOST_LOCAL_IMMUTABLE_MESSAGE: &str =
    "the host-local entry always can approve and cannot be changed";
/// A signed device may not turn approving on for itself.
pub const APPROVE_SELF_GRANT_CODE: &str = "APPROVE_SELF_GRANT";
pub const APPROVE_SELF_GRANT_MESSAGE: &str =
    "a device cannot grant itself permission to approve";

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
        can_approve: device.may_approve(),
        changes_requested: device.changes_requested(),
    }
}

pub(crate) fn approval_code_hash(code: &str) -> String {
    B64.encode(Sha256::digest(code.as_bytes()))
}

pub(crate) fn approval_code_matches(code: &str, hash: &str) -> bool {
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

/// Whether this principal may answer a permission request. This is the one
/// capability check shared by `respond_permission` and the durable approval
/// commands: host-local always may, legacy principals keep their previous
/// write-only behavior, and a signed device must currently be an approved,
/// non-revoked full-control device whose `can_approve` owner preference is on.
pub(crate) fn ensure_can_approve(
    principal: &DevicePrincipal,
    auth: &RemoteAuth,
) -> Result<(), ManagementError> {
    let DevicePrincipal::Device { device_id, .. } = principal else {
        return Ok(());
    };
    let state = auth.live_state(device_id);
    if let Some((code, message)) = state_refusal(state) {
        return Err(error(code, message));
    }
    let device = auth.device(device_id).ok_or(error(
        DEVICE_NOT_FOUND_CODE,
        DEVICE_NOT_FOUND_MESSAGE,
    ))?;
    if device.may_approve() {
        Ok(())
    } else {
        Err(error(APPROVE_NOT_ALLOWED_CODE, APPROVE_NOT_ALLOWED_MESSAGE))
    }
}

pub(crate) fn list_devices(auth: &RemoteAuth) -> Vec<DevicePublic> {
    auth.with_registry(|registry| registry.devices.iter().map(public_device).collect())
}

/// Whether a device added or promoted by `signed` starts with approving off:
/// a signed device that may not approve now, or is gone, cannot hand
/// approving to another one. `None` is the host, which always may.
pub(super) fn withholds_approving(signed: Option<&str>, registry: &DeviceRegistry) -> bool {
    signed.is_some_and(|id| {
        !registry.devices.iter().any(|device| device.id == id && device.may_approve())
    })
}

/// Whether giving `target` this access also stores approving explicitly off:
/// `by` may not approve, and the change would make `target` approve.
fn withhold_on_change(
    registry: &DeviceRegistry,
    by: Option<&DevicePrincipal>,
    target: &Device,
    access: &Access,
) -> bool {
    let by = by.and_then(DevicePrincipal::signed_device).map(|(id, _, _)| id);
    let withhold = matches!(access, Access::FullControl)
        && !target.may_approve()
        && withholds_approving(by, registry);
    if withhold {
        log::info!("Remote device {} gets approving off: the device raising it may not approve", target.id);
    }
    withhold
}

/// [`approve_device_by`] the host.
pub(crate) fn approve_device(
    auth: &RemoteAuth,
    device_id: &str,
    approval_code: &str,
    access: Access,
) -> Result<DevicePublic, ManagementError> {
    approve_device_by(auth, None, device_id, approval_code, access)
}

/// Approve a pending device, or a view-only device's request to make
/// changes, with its code. `by` is the device approving it, `None` the host;
/// see [`withholds_approving`].
pub(crate) fn approve_device_by(
    auth: &RemoteAuth,
    by: Option<&DevicePrincipal>,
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
    let withhold = withhold_on_change(&registry, by, &current, &access);
    registry.approve_with(auth.dir(), device_id, access, withhold).map_err(|_| unavailable)?;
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

/// [`set_device_access_by`] the host under the current policy.
#[cfg(test)]
pub(crate) fn set_device_access(
    auth: &RemoteAuth,
    device_id: &str,
    access: Access,
) -> Result<DevicePublic, ManagementError> {
    set_device_access_with_policy(auth, device_id, access, crate::web::host_policy::current())
}

/// [`set_device_access_by`], then wake the device's live signed sockets (all but
/// `except`, the requesting connection on a self-change) through the same
/// cancellation tokens revocation uses, so they close with 1012
/// `DEVICE_ACCESS_CHANGED` at once instead of on the next watchdog tick. The
/// excluded connection and any socket missed here still converge through the
/// one-second live-state watchdog. An unchanged access wakes nothing.
pub(crate) fn set_device_access_and_wake(
    auth: &RemoteAuth,
    by: Option<&DevicePrincipal>,
    device_id: &str,
    access: Access,
    except: Option<&str>,
) -> Result<DevicePublic, ManagementError> {
    let before = auth.device(device_id).map(|device| device.access);
    let changed = before.as_ref() != Some(&access);
    let device = set_device_access_by(auth, by, device_id, access, crate::web::host_policy::current())?;
    if changed {
        auth.cancel_device_sockets_except(device_id, except);
    }
    Ok(device)
}

/// [`set_device_access_by`] the host.
#[cfg(test)]
pub(crate) fn set_device_access_with_policy(
    auth: &RemoteAuth,
    device_id: &str,
    access: Access,
    policy: crate::web::host_policy::RemotePolicy,
) -> Result<DevicePublic, ManagementError> {
    set_device_access_by(auth, None, device_id, access, policy)
}

/// Change the access of an approved, non-revoked device. Callers authorize
/// with [`ensure_manager`] (or the host-local control proof) first. Full
/// control is refused while administrator policy forces view-only. `by` is
/// the device making the change, `None` the host; see
/// [`withholds_approving`].
pub(crate) fn set_device_access_by(
    auth: &RemoteAuth,
    by: Option<&DevicePrincipal>,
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
        let withhold = withhold_on_change(&registry, by, &current, &access);
        registry.set_access_with(auth.dir(), device_id, access, withhold).map_err(|_| unavailable)?;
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

/// Whether the owner's approving setting may change on this device: it must be
/// approved, not revoked, and not a compatibility record.
pub(crate) fn ensure_can_approve_editable(current: &Device) -> Result<(), ManagementError> {
    if current.revoked {
        return Err(error(
            super::principal::DEVICE_REVOKED_CODE,
            super::principal::DEVICE_REVOKED_MESSAGE,
        ));
    }
    if !matches!(current.approval, Approval::Approved) {
        return Err(error(DEVICE_NOT_APPROVED_CODE, DEVICE_NOT_APPROVED_MESSAGE));
    }
    // Its socket keeps the legacy write-only behavior, so the setting would
    // report a restriction that is not enforced.
    if matches!(current.origin, DeviceOrigin::Compat) {
        return Err(error(
            DEVICE_ACCESS_COMPAT_UNSUPPORTED_CODE,
            DEVICE_ACCESS_COMPAT_UNSUPPORTED_MESSAGE,
        ));
    }
    Ok(())
}

/// Change whether an approved, non-revoked device may answer permission
/// requests. Callers authorize with [`ensure_manager`] first. The preference
/// may be edited while the device is view-only, but it takes effect only with
/// full control. The host-local entry is not a registry row and is immutable.
pub(crate) fn set_device_can_approve(
    auth: &RemoteAuth,
    device_id: &str,
    can_approve: bool,
) -> Result<DevicePublic, ManagementError> {
    if device_id == auth.host().id || device_id == "host-local" {
        return Err(error(
            DEVICE_HOST_LOCAL_IMMUTABLE_CODE,
            DEVICE_HOST_LOCAL_IMMUTABLE_MESSAGE,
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
    ensure_can_approve_editable(&current)?;
    let changed = current.can_approve != Some(can_approve);
    if changed {
        registry
            .set_can_approve(auth.dir(), device_id, can_approve)
            .map_err(|_| unavailable)?;
    }
    let public = registry
        .devices
        .iter()
        .find(|device| device.id == device_id)
        .map(public_device)
        .ok_or(error(DEVICE_NOT_FOUND_CODE, DEVICE_NOT_FOUND_MESSAGE))?;
    drop(registry);
    if changed {
        log::info!("Remote device {device_id} approve capability changed to {can_approve}");
    }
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
/// token. Only a device that may no longer stay (revoked, rejected, or
/// pending again after approval) gets the 4001 revoked close; a device that is
/// still allowed reconnects with 1012 `DEVICE_ACCESS_CHANGED`. Deciding from
/// the live state, not from whether the access differs, keeps a socket that
/// authenticated with the new access just before an access-change wake from
/// being told it was revoked.
pub(crate) fn device_wake_close(
    auth: Option<&RemoteAuth>,
    principal: Option<&DevicePrincipal>,
) -> (u16, &'static str) {
    let still_allowed = principal
        .and_then(DevicePrincipal::signed_device)
        .zip(auth)
        .is_some_and(|((device_id, _, approval), auth)| {
            !super::principal::device_socket_must_close(auth.live_state(device_id), approval)
        });
    if still_allowed {
        (DEVICE_ACCESS_CHANGED_CLOSE_CODE, DEVICE_ACCESS_CHANGED_REASON)
    } else {
        (4001, super::principal::DEVICE_REVOKED_CODE)
    }
}

/// Whether the request to make changes of `seen` (a row read before its
/// socket registered for wakes) differs from the live registry: opened,
/// closed or given another code since. A socket registered after such a
/// change missed its wake, so the caller wakes it itself.
pub(crate) fn change_request_moved(auth: &RemoteAuth, seen: &Device) -> bool {
    auth.device(&seen.id).is_some_and(|live| {
        live.changes_requested() != seen.changes_requested()
            || (live.changes_requested() && live.approval_code_hash != seen.approval_code_hash)
    })
}

/// What [`reject_device`] did, decided under the registry lock.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum RejectOutcome {
    /// A device waiting for enrollment approval is now rejected (or already was).
    Rejected,
    /// An approved view-only device's request to make changes was declined;
    /// it stays approved and view-only. Carries its new public row.
    ChangesDeclined(DevicePublic),
}

pub(crate) fn reject_device(
    auth: &RemoteAuth,
    device_id: &str,
) -> Result<RejectOutcome, ManagementError> {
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
        return Ok(RejectOutcome::Rejected);
    }
    if current.changes_requested() {
        // Declining a request to make changes keeps the device view-only and
        // starts the longer cooldown before it may ask again.
        registry.set_change_request(auth.dir(), device_id, None).map_err(|_| unavailable)?;
        auth.change_requests.lock().record_denied(device_id, super::change_requests::now_ms());
        let public = registry
            .devices
            .iter()
            .find(|device| device.id == device_id)
            .map(public_device)
            .ok_or(error(DEVICE_NOT_FOUND_CODE, DEVICE_NOT_FOUND_MESSAGE))?;
        drop(registry);
        // A view-only requester gets no device-list events, so wake its
        // sockets: they reconnect (1012) and learn the request is closed.
        auth.cancel_device_sockets_except(device_id, None);
        log::info!("Remote device request to make changes declined; it stays view-only");
        return Ok(RejectOutcome::ChangesDeclined(public));
    }
    if !matches!(current.approval, Approval::Pending) {
        return Err(error(DEVICE_NOT_PENDING_CODE, DEVICE_NOT_PENDING_MESSAGE));
    }
    registry.reject(auth.dir(), device_id).map_err(|_| unavailable)?;
    drop(registry);
    log::info!("Remote device rejected");
    Ok(RejectOutcome::Rejected)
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

pub(crate) use super::change_requests::request_device_changes;

pub(crate) fn revoke_device(
    auth: &RemoteAuth,
    device_id: &str,
) -> Result<(), ManagementError> {
    let Some(device) = auth.device(device_id) else {
        return Err(error(DEVICE_NOT_FOUND_CODE, DEVICE_NOT_FOUND_MESSAGE));
    };
    if device.revoked {
        log::info!("{}", revoke_log_line(&device, true));
        return Ok(());
    }
    auth.revoke(device_id).map_err(|_| {
        error(
            DEVICE_MANAGEMENT_UNAVAILABLE_CODE,
            DEVICE_MANAGEMENT_UNAVAILABLE_MESSAGE,
        )
    })?;
    log::info!("{}", revoke_log_line(&device, false));
    Ok(())
}

pub const DEVICE_NOT_REVOKED_CODE: &str = "DEVICE_NOT_REVOKED";
pub const DEVICE_NOT_REVOKED_MESSAGE: &str = "only a removed device can be restored";
pub const DEVICE_RESTORE_COMPAT_UNSUPPORTED_CODE: &str = "DEVICE_RESTORE_COMPAT_UNSUPPORTED";
pub const DEVICE_RESTORE_COMPAT_UNSUPPORTED_MESSAGE: &str =
    "an old access link cannot be restored; pair the device again";
pub const DEVICE_RESTORE_NOT_APPROVED_MESSAGE: &str =
    "only a removed device that was approved can be restored";
pub const DEVICE_NOT_REMOVED_CODE: &str = "DEVICE_NOT_REMOVED";
pub const DEVICE_NOT_REMOVED_MESSAGE: &str = "remove the device before deleting it";

/// Undo a revocation: the device may connect again with its own key, view-only
/// until the owner raises it. A legacy compatibility device cannot come back
/// this way; its bearer token is gone and it must pair again.
pub(crate) fn restore_device(auth: &RemoteAuth, device_id: &str) -> Result<DevicePublic, ManagementError> {
    let mut registry = auth.registry.write();
    let current = registry
        .devices
        .iter()
        .find(|device| device.id == device_id)
        .cloned()
        .ok_or(error(DEVICE_NOT_FOUND_CODE, DEVICE_NOT_FOUND_MESSAGE))?;
    if !current.revoked {
        return Err(error(DEVICE_NOT_REVOKED_CODE, DEVICE_NOT_REVOKED_MESSAGE));
    }
    if matches!(current.origin, DeviceOrigin::Compat) {
        return Err(error(
            DEVICE_RESTORE_COMPAT_UNSUPPORTED_CODE,
            DEVICE_RESTORE_COMPAT_UNSUPPORTED_MESSAGE,
        ));
    }
    // A pending device has no approval code left to approve with, and a
    // rejected one would come back still refused: neither has access to restore.
    if !matches!(current.approval, Approval::Approved) {
        return Err(error(DEVICE_NOT_APPROVED_CODE, DEVICE_RESTORE_NOT_APPROVED_MESSAGE));
    }
    registry.restore(auth.dir(), device_id).map_err(|_| {
        error(DEVICE_MANAGEMENT_UNAVAILABLE_CODE, DEVICE_MANAGEMENT_UNAVAILABLE_MESSAGE)
    })?;
    let public = registry
        .devices
        .iter()
        .find(|device| device.id == device_id)
        .map(public_device)
        .ok_or(error(DEVICE_NOT_FOUND_CODE, DEVICE_NOT_FOUND_MESSAGE))?;
    drop(registry);
    log::info!("Remote device restored (device_id={device_id}, view-only)");
    Ok(public)
}

/// Delete a removed (revoked) or rejected device's record. An active device
/// is removed first, so its sockets and sessions are torn down by revocation.
/// The registry keeps a tombstone of the key (or compat id), so the device
/// stays refused; only a new pairing code from the owner admits it again.
///
/// `by` is who asks; `None` is the host. A signed device that may not approve
/// cannot delete a record whose approving is off: that record is what keeps a
/// new Troupe Connect sign-in from approving.
pub(crate) fn forget_device_by(
    auth: &RemoteAuth,
    by: Option<&DevicePrincipal>,
    device_id: &str,
) -> Result<(), ManagementError> {
    let mut registry = auth.registry.write();
    let current = registry
        .devices
        .iter()
        .find(|device| device.id == device_id)
        .cloned()
        .ok_or(error(DEVICE_NOT_FOUND_CODE, DEVICE_NOT_FOUND_MESSAGE))?;
    if !current.revoked && !matches!(current.approval, Approval::Rejected) {
        return Err(error(DEVICE_NOT_REMOVED_CODE, DEVICE_NOT_REMOVED_MESSAGE));
    }
    let by = by.and_then(DevicePrincipal::signed_device).map(|(id, _, _)| id);
    if current.can_approve == Some(false) && withholds_approving(by, &registry) {
        return Err(error(APPROVE_NOT_ALLOWED_CODE, APPROVE_NOT_ALLOWED_MESSAGE));
    }
    registry.forget(auth.dir(), device_id).map_err(|_| {
        error(DEVICE_MANAGEMENT_UNAVAILABLE_CODE, DEVICE_MANAGEMENT_UNAVAILABLE_MESSAGE)
    })?;
    drop(registry);
    log::info!("Remote device deleted (device_id={device_id})");
    Ok(())
}

/// [`forget_device_by`] the host.
#[cfg(test)]
pub(crate) fn forget_device(auth: &RemoteAuth, device_id: &str) -> Result<(), ManagementError> {
    forget_device_by(auth, None, device_id)
}

/// The revocation log line names the device, so a burst of revocations reads as distinct
/// devices or as one device revoked again (#2983).
pub(crate) fn revoke_log_line(device: &Device, already: bool) -> String {
    let origin = match device.origin {
        DeviceOrigin::Paired => "paired",
        DeviceOrigin::LegacyEnrolled => "legacy-enrolled",
        DeviceOrigin::Connect => "connect",
        DeviceOrigin::Compat => "compat",
    };
    format!(
        "Remote device {} id={} origin={origin} platform={}",
        if already { "already revoked" } else { "revoked" },
        device.id,
        device.platform
    )
}

#[cfg(test)]
#[path = "devices_tests.rs"]
mod tests;
