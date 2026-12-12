//! Change an approved device's access from Paired devices (`devices.set_access`):
//! View only <-> Full control. Raising a device to full control is refused under an
//! administrator view-only policy, matching the host. Lowering THIS device to view-only
//! asks for confirmation first, like revoking it does. Legacy compatibility devices are not
//! offered the change: their legacy sockets bypass the host's registry-backed access guard.
//!
//! Boundary logs record the action and outcome only — never credentials.

use client::device_trust::{decode_devices_set_access_reply, devices_set_access_command};
use model::device_trust::{access_change_blocked, is_compat_device, toggled_device_access};
use serde_json::Value;
use troupe_protocol::ws::{DeviceAccess, DevicePublic, WsError};

use crate::State;
use crate::device_trust::DeviceTrustCall;

/// Overlay id of the "Change this device to View only?" confirmation.
pub const ACCESS_CONFIRM: &str = "device-trust-access-confirm";

impl State {
    /// The row's change-access action: toggles the device's access, but stages a
    /// confirmation first when THIS device would lower itself to view-only.
    pub(crate) fn request_device_access_change(&mut self, device: DevicePublic) {
        // Legacy token clients bypass the host's access guard; the host refuses them too.
        if is_compat_device(&device) {
            log::info!("[device-trust] access change not sent: legacy compatibility device");
            return;
        }
        let next = toggled_device_access(device.access);
        let is_current = self.device_trust.list.current_device_id.as_deref() == Some(device.id.as_str());
        if !(is_current && next == DeviceAccess::ViewOnly) {
            self.set_device_access(&device.id, next);
            return;
        }
        if !self.device_trust_policy().allows_device_trust() {
            return;
        }
        self.device_trust.list.action_error = None;
        self.device_trust.access_confirm_target = Some(device);
        self.overlays.open(ACCESS_CONFIRM);
    }

    /// Dismiss the self-downgrade confirmation without sending (ignored while in flight).
    pub(crate) fn cancel_device_access_change(&mut self) {
        if let Some(target) = &self.device_trust.access_confirm_target
            && self.device_trust.list.is_busy(&target.id)
        {
            return;
        }
        self.dismiss_device_access_confirm();
    }

    /// Confirm the self-downgrade and send `devices.set_access` with view-only.
    pub(crate) fn confirm_device_access_change(&mut self) {
        let Some(target) = self.device_trust.access_confirm_target.clone() else {
            self.close(ACCESS_CONFIRM);
            return;
        };
        if !self.device_trust_policy().allows_device_trust() {
            self.dismiss_device_access_confirm();
            return;
        }
        self.set_device_access(&target.id, DeviceAccess::ViewOnly);
    }

    /// Drop the self-downgrade confirmation (Settings closed, About left, policy off).
    pub(crate) fn dismiss_device_access_confirm(&mut self) {
        if self.device_trust.access_confirm_target.take().is_some() || self.overlays.is_open(ACCESS_CONFIRM) {
            self.close(ACCESS_CONFIRM);
        }
    }

    /// Send `devices.set_access` for an approved device. No-op while policy forbids device
    /// trust, or when a view-only policy blocks raising the device to full control.
    pub(crate) fn set_device_access(&mut self, device_id: &str, access: DeviceAccess) {
        let policy = self.device_trust_policy();
        if !policy.allows_device_trust() {
            log::info!("[device-trust] devices.set_access not sent: remote policy {policy:?}");
            return;
        }
        if access == DeviceAccess::FullControl
            && access_change_blocked(DeviceAccess::ViewOnly, policy)
        {
            log::info!("[device-trust] devices.set_access not sent: administrator view-only policy");
            return;
        }
        // Boundary log on send (#2840): a click that reached the host is visible in the log
        // even when no reply ever comes back.
        log::info!("[device-trust] devices.set_access sent (access={access:?})");
        self.device_trust.list.begin_action(device_id);
        let id = device_id.to_owned();
        self.send_device_trust(DeviceTrustCall::SetAccess(id.clone()), move |call| {
            devices_set_access_command(call, id, access)
        });
    }

    /// Apply the `devices.set_access` reply: refresh the list, or show the row error.
    pub(crate) fn device_access_replied(&mut self, id: &str, result: Result<Option<Value>, WsError>) {
        match decode_devices_set_access_reply(result) {
            Ok(device) => {
                log::info!("[device-trust] devices.set_access succeeded (access={:?})", device.access);
                // Flip the row's label and target now; the list refresh below reconciles.
                self.device_trust.list.apply_device_update(device);
                self.device_trust.list.apply_action_ok(id);
                if self.device_trust.access_confirm_target.as_ref().is_some_and(|target| target.id == id) {
                    self.dismiss_device_access_confirm();
                }
                self.refresh_devices();
            }
            Err(err) => {
                log::warn!("[device-trust] devices.set_access failed (code={})", err.code);
                self.device_trust.list.apply_action_err(id, Some(&err.code));
            }
        }
    }
}
