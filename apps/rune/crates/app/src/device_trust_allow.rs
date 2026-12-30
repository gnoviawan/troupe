//! Let a pending device in with one choice (build contract 2026-12-18, data shape 2; React
//! `useDeviceList().allowDevice`): `devices.approve` as View only, then `devices.set_access` to
//! Full control when that was the choice. When the second step fails the device stays approved
//! as View only and its row shows the error. Deny stays [`State::reject_device`].
//!
//! Boundary logs record the step and its outcome, never the approval code.

use client::device_trust::{decode_devices_approve_reply, devices_approve_command, devices_set_access_command};
use serde_json::Value;
use troupe_protocol::ws::{DeviceAccess, WsError};

use crate::State;
use crate::device_trust::DeviceTrustCall;

impl State {
    /// Allow a pending device with `access`. Checks the device's 6-digit code: the live
    /// `device.paired` one, else the one typed in its row. Sends nothing without one.
    pub(crate) fn allow_device(&mut self, device_id: &str, access: DeviceAccess) {
        if !self.device_trust_policy().allows_device_trust() {
            return;
        }
        let code = self.effective_approval_code(device_id);
        if code.len() != 6 || !code.bytes().all(|b| b.is_ascii_digit()) {
            log::info!("[device-trust] devices.allow not sent: no 6-digit code yet");
            return;
        }
        log::info!("[device-trust] devices.allow sent (access={access:?})");
        self.device_trust.list.begin_action(device_id);
        let id = device_id.to_owned();
        self.send_device_trust(DeviceTrustCall::Allow { id: id.clone(), access }, move |call| {
            devices_approve_command(call, id, code, DeviceAccess::ViewOnly)
        });
    }

    /// The approve step's reply: the device is in as View only; raise it when Full control was
    /// the choice. A refused approval shows the row error and leaves the device pending.
    pub(crate) fn device_allow_replied(&mut self, id: &str, access: DeviceAccess, result: Result<Option<Value>, WsError>) {
        match decode_devices_approve_reply(result) {
            Ok(_) => {
                log::info!("[device-trust] devices.allow approved the device as view-only");
                self.device_trust.list.apply_action_ok(id);
                self.device_trust.manual_codes.remove(id);
                self.remote_access_setup_approved(id);
                self.refresh_devices();
                if access == DeviceAccess::FullControl {
                    self.device_trust.list.begin_action(id);
                    let owned = id.to_owned();
                    self.send_device_trust(DeviceTrustCall::AllowFull(owned.clone()), move |call| {
                        devices_set_access_command(call, owned, DeviceAccess::FullControl)
                    });
                }
            }
            Err(err) => {
                log::warn!("[device-trust] devices.allow could not approve the device (code={})", err.code);
                self.device_trust.list.apply_action_err(id, Some(&err.code));
            }
        }
    }

    /// The raise step's reply, handled like any access change; a refusal leaves the device
    /// approved as View only. A lost reply (the socket closed) leaves its access unknown: the
    /// server may have applied Full control.
    pub(crate) fn device_allow_raised(&mut self, id: &str, result: Result<Option<Value>, WsError>) {
        match &result {
            Err(err) if err.code == crate::sync::CLOSED => {
                log::warn!("[device-trust] devices.allow lost its reply; the device's access is unknown (code={})", err.code);
            }
            Err(err) => log::warn!("[device-trust] devices.allow left the device approved as view-only (code={})", err.code),
            Ok(_) => {}
        }
        self.device_access_replied(id, result);
    }
}
