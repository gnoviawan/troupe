//! Requests to make changes from Troupe Connect devices.
//!
//! Host side: Paired devices shows "{device} wants to make changes" with the code
//! to check; Approve sends `devices.approve` with full control, Deny sends
//! `devices.reject` (the device stays view only). Device side: THIS view-only
//! device shows its code, fetches a fresh one with `devices.request_changes`
//! after a sign-in that carried none, and toasts once the owner approved.
//!
//! Boundary logs record the action and outcome only, never the code.

use client::device_trust::{decode_devices_request_changes_reply, devices_request_changes_command};
use client::ws::AuthenticatedReply;
use model::device_changes::{ChangesOutcome, changes_approved_toast};
use serde_json::Value;
use troupe_protocol::ws::{DeviceAccess, WsError};
use ui::overlay::ToastKind;

use crate::State;
use crate::device_trust::DeviceTrustCall;

impl State {
    /// Host side: approve a device's request to make changes with full control.
    pub(crate) fn approve_device_changes(&mut self, device_id: &str) {
        self.approve_device(device_id, DeviceAccess::FullControl);
    }

    /// Host side: decline a device's request; it stays approved and view only.
    pub(crate) fn deny_device_changes(&mut self, device_id: &str) {
        self.reject_device(device_id);
    }

    /// Device side: read the request from a signed `authenticate` reply.
    pub(crate) fn device_changes_authenticated(&mut self, reply: &AuthenticatedReply) {
        let access = reply.device.as_ref().map(|device| device.access);
        let host_name = reply
            .host
            .as_ref()
            .map(|host| host.display_name.clone())
            .filter(|name| !name.is_empty());
        let outcome = self.device_trust.this_changes.note_authenticated(
            access,
            reply.changes_requested,
            reply.changes_code.clone(),
            host_name,
        );
        match outcome {
            ChangesOutcome::Nothing => {}
            ChangesOutcome::FetchCode => {
                log::info!("[device-trust] request to make changes open; fetching a fresh code");
                self.send_device_trust(DeviceTrustCall::RequestChanges, devices_request_changes_command);
            }
            ChangesOutcome::Approved(host) => {
                log::info!("[device-trust] request to make changes approved; this device can make changes");
                self.toasts.push(self.now, ToastKind::Success, changes_approved_toast(&host), None);
            }
            ChangesOutcome::Closed => {
                log::info!("[device-trust] request to make changes closed; this device stays view only");
            }
        }
    }

    /// Device side: apply the `devices.request_changes` reply.
    pub(crate) fn device_changes_replied(&mut self, result: Result<Option<Value>, WsError>) {
        match decode_devices_request_changes_reply(result) {
            Ok(reply) => {
                log::info!("[device-trust] devices.request_changes succeeded");
                self.device_trust.this_changes.apply_code(reply.approval_code);
            }
            Err(err) => log::warn!("[device-trust] devices.request_changes failed (code={})", err.code),
        }
    }
}
