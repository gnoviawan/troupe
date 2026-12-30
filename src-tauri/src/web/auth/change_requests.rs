//! Requests to make changes from approved view-only Troupe Connect devices.
//!
//! The registry stores only the hash of an open request's six-digit code. This
//! module keeps, in memory and per device, the plain code that was last issued
//! and when, plus when the owner last declined. That lets the host:
//!
//! - hand the same code back when a device asks again (a reconnect or a reload)
//!   while the owner may still be comparing it, without a registry write or a
//!   new `device.paired` event ([`CHANGE_CODE_REUSE_MS`]);
//! - rate-limit new codes per device ([`CHANGE_REQUEST_COOLDOWN_MS`]) and wait
//!   longer after the owner says no ([`CHANGE_DENIED_COOLDOWN_MS`]).
//!
//! A host restart forgets this state: the next request issues a fresh code.

use std::collections::HashMap;

use troupe_protocol::ws::DevicePublic;

use super::devices::{
    approval_code_hash, public_device, ManagementError, DEVICE_CHANGES_NOT_ALLOWED_CODE,
    DEVICE_CHANGES_NOT_ALLOWED_MESSAGE, DEVICE_MANAGEMENT_UNAVAILABLE_CODE,
    DEVICE_MANAGEMENT_UNAVAILABLE_MESSAGE, DEVICE_NOT_FOUND_CODE, DEVICE_NOT_FOUND_MESSAGE,
    DEVICE_PENDING_LIMIT_CODE, DEVICE_PENDING_LIMIT_MESSAGE, REMOTE_POLICY_VIEW_ONLY_CODE,
};
use super::principal::RemoteAuth;
use super::registry::{Access, Approval, DeviceOrigin};

/// How long an open request keeps handing back the code it was issued with.
pub const CHANGE_CODE_REUSE_MS: u64 = 10 * 60_000;
/// The shortest gap between two new codes for one device.
pub const CHANGE_REQUEST_COOLDOWN_MS: u64 = 60_000;
/// How long a device waits to ask again after the owner declined.
pub const CHANGE_DENIED_COOLDOWN_MS: u64 = 10 * 60_000;

/// Refusal while the host-wide "Let my devices make changes" switch is off:
/// the clients explain "{computer} lets devices view only".
pub const DEVICE_CHANGES_HOST_VIEW_ONLY_CODE: &str = "DEVICE_CHANGES_HOST_VIEW_ONLY";
pub const DEVICE_CHANGES_HOST_VIEW_ONLY_MESSAGE: &str = "this computer lets devices view only";
/// Refusal for a new code asked for within [`CHANGE_REQUEST_COOLDOWN_MS`].
pub const DEVICE_CHANGES_TOO_SOON_CODE: &str = "DEVICE_CHANGES_TOO_SOON";
pub const DEVICE_CHANGES_TOO_SOON_MESSAGE: &str = "wait a minute before asking to make changes again";
/// Refusal within [`CHANGE_DENIED_COOLDOWN_MS`] of the owner declining.
pub const DEVICE_CHANGES_DENIED_CODE: &str = "DEVICE_CHANGES_DENIED";
pub const DEVICE_CHANGES_DENIED_MESSAGE: &str =
    "this computer declined the request to make changes; ask again later";

fn error(code: &'static str, message: &'static str) -> ManagementError {
    ManagementError { code, message }
}

pub(crate) fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
        .min(u64::MAX as u128) as u64
}

#[derive(Clone, Default)]
struct Memo {
    /// The plain code last issued, with its time. Cleared on deny.
    issued: Option<(String, u64)>,
    /// When the last code was issued, kept after a deny for the rate limit.
    last_issued_at: Option<u64>,
    denied_at: Option<u64>,
}

/// Per-device request memory, held by [`RemoteAuth`]. Lock order: the
/// registry lock first, then this one.
#[derive(Default)]
pub(crate) struct ChangeRequests {
    by_device: HashMap<String, Memo>,
}

impl std::fmt::Debug for ChangeRequests {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ChangeRequests([REDACTED])")
    }
}

impl ChangeRequests {
    /// Remember a code issued to `device_id` at `now`.
    pub(crate) fn record_issued(&mut self, device_id: &str, code: &str, now: u64) {
        let memo = self.by_device.entry(device_id.to_string()).or_default();
        memo.issued = Some((code.to_string(), now));
        memo.last_issued_at = Some(now);
    }

    /// The owner declined: forget the code and start the longer cooldown.
    pub(crate) fn record_denied(&mut self, device_id: &str, now: u64) {
        let memo = self.by_device.entry(device_id.to_string()).or_default();
        memo.issued = None;
        memo.denied_at = Some(now);
    }

    /// The code still on file for an open request whose stored hash is
    /// `stored_hash`, when it was issued within [`CHANGE_CODE_REUSE_MS`].
    pub(crate) fn reusable_code(&self, device_id: &str, stored_hash: Option<&str>, now: u64) -> Option<String> {
        let (code, issued_at) = self.by_device.get(device_id)?.issued.as_ref()?;
        let fresh = now >= *issued_at && now - issued_at < CHANGE_CODE_REUSE_MS;
        (fresh && stored_hash == Some(approval_code_hash(code).as_str())).then(|| code.clone())
    }

    /// Why a new code may not be issued to `device_id` at `now`, if it may not.
    pub(crate) fn cooldown(&self, device_id: &str, now: u64) -> Option<ManagementError> {
        let memo = self.by_device.get(device_id)?;
        if memo.denied_at.is_some_and(|at| now.saturating_sub(at) < CHANGE_DENIED_COOLDOWN_MS) {
            return Some(error(DEVICE_CHANGES_DENIED_CODE, DEVICE_CHANGES_DENIED_MESSAGE));
        }
        if memo.last_issued_at.is_some_and(|at| now.saturating_sub(at) < CHANGE_REQUEST_COOLDOWN_MS) {
            return Some(error(DEVICE_CHANGES_TOO_SOON_CODE, DEVICE_CHANGES_TOO_SOON_MESSAGE));
        }
        None
    }
}

/// The result of [`request_device_changes`].
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ChangeRequestIssued {
    pub(crate) device: DevicePublic,
    pub(crate) approval_code: String,
    /// `true` when a new code was issued (registry written; tell managers),
    /// `false` when the open request's current code was handed back.
    pub(crate) fresh: bool,
}

/// `devices.request_changes`: an approved view-only Troupe Connect device
/// asks the owner to let it make changes. `ceiling` is the access a new
/// Troupe Connect device would get on this connection (the host-wide write
/// switch, the same input as enrollment). An open request asked again within
/// [`CHANGE_CODE_REUSE_MS`] gets its current code back with no write; a new
/// code is rate-limited per device. The request takes one of the shared
/// approval slots ([`super::pairing::MAX_PENDING_DEVICES`]).
pub(crate) fn request_device_changes(
    auth: &RemoteAuth,
    device_id: &str,
    policy: crate::web::host_policy::RemotePolicy,
    ceiling: Access,
    now: u64,
) -> Result<ChangeRequestIssued, ManagementError> {
    if policy.forces_view_only() {
        log::warn!("Remote device request to make changes refused by administrator policy");
        return Err(error(
            REMOTE_POLICY_VIEW_ONLY_CODE,
            crate::web::host_policy::ADMIN_VIEW_ONLY_MESSAGE,
        ));
    }
    let unavailable = error(DEVICE_MANAGEMENT_UNAVAILABLE_CODE, DEVICE_MANAGEMENT_UNAVAILABLE_MESSAGE);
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
        return Err(error(DEVICE_CHANGES_NOT_ALLOWED_CODE, DEVICE_CHANGES_NOT_ALLOWED_MESSAGE));
    }
    if !matches!(ceiling, Access::FullControl) {
        log::info!("Remote device request to make changes refused: this computer lets devices view only");
        return Err(error(DEVICE_CHANGES_HOST_VIEW_ONLY_CODE, DEVICE_CHANGES_HOST_VIEW_ONLY_MESSAGE));
    }
    let mut memos = auth.change_requests.lock();
    if current.changes_requested() {
        if let Some(code) = memos.reusable_code(device_id, current.approval_code_hash.as_deref(), now) {
            log::info!("Remote device asked to make changes again; its open request keeps its code");
            return Ok(ChangeRequestIssued { device: public_device(&current), approval_code: code, fresh: false });
        }
    }
    if let Some(refusal) = memos.cooldown(device_id, now) {
        log::info!("Remote device request to make changes refused: {}", refusal.code);
        return Err(refusal);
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
    let code = super::connect_grant::random_approval_code().map_err(|_| unavailable)?;
    registry
        .set_change_request(auth.dir(), device_id, Some(approval_code_hash(&code)))
        .map_err(|_| unavailable)?;
    memos.record_issued(device_id, &code, now);
    drop(memos);
    let device = registry
        .devices
        .iter()
        .find(|device| device.id == device_id)
        .map(public_device)
        .ok_or(error(DEVICE_NOT_FOUND_CODE, DEVICE_NOT_FOUND_MESSAGE))?;
    drop(registry);
    log::info!("Remote device asked to make changes");
    Ok(ChangeRequestIssued { device, approval_code: code, fresh: true })
}

#[cfg(test)]
#[path = "change_requests_tests.rs"]
mod tests;
