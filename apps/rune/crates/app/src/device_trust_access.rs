//! Change an approved device's access from Paired devices (`devices.set_access`):
//! View only <-> Full control. Raising a device to full control is refused under an
//! administrator view-only policy, matching the host.
//!
//! Boundary logs record the action and outcome only — never credentials.

use client::device_trust::{decode_devices_set_access_reply, devices_set_access_command};
use model::device_trust::access_change_blocked;
use serde_json::Value;
use troupe_protocol::ws::{DeviceAccess, WsError};

use crate::State;
use crate::device_trust::DeviceTrustCall;

impl State {
    /// Send `devices.set_access` for an approved device. No-op while policy forbids device
    /// trust, or when a view-only policy blocks raising the device to full control.
    pub(crate) fn set_device_access(&mut self, device_id: &str, access: DeviceAccess) {
        let policy = self.device_trust_policy();
        if !policy.allows_device_trust() {
            return;
        }
        if access == DeviceAccess::FullControl
            && access_change_blocked(DeviceAccess::ViewOnly, policy)
        {
            return;
        }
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
                self.device_trust.list.apply_action_ok(id);
                self.refresh_devices();
            }
            Err(err) => {
                log::warn!("[device-trust] devices.set_access failed (code={})", err.code);
                self.device_trust.list.apply_action_err(id, Some(&err.code));
            }
        }
    }
}
