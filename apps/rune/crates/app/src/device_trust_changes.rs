//! Requests to make changes from Troupe Connect devices.
//!
//! Host side: the Remote access page shows the request with the code to check
//! (`settings_remote_access_devices_view`); Approve sends `devices.approve` with
//! full control, Deny sends `devices.reject` (the device stays view only). This
//! module is the device side: THIS view-only
//! device shows its code (asking `devices.request_changes` only when it holds
//! none for this host), offers **Make changes** when it has no open request,
//! shows why the host said no for now, and toasts once the owner approved.
//!
//! Boundary logs record the action and outcome only, never the code.

use client::device_trust::{decode_devices_request_changes_reply, devices_request_changes_command};
use client::ws::AuthenticatedReply;
use model::device_changes::{ChangesAuth, ChangesOutcome, changes_approved_toast};
use serde_json::Value;
use troupe_protocol::ws::WsError;
use ui::overlay::ToastKind;

use crate::State;
use crate::device_trust::DeviceTrustCall;

impl State {
    /// Device side: read the request from a signed `authenticate` reply. An
    /// open request without a code in the reply reuses the code this device
    /// holds for the same host; it asks the host only when it holds none.
    pub(crate) fn device_changes_authenticated(&mut self, reply: &AuthenticatedReply) {
        let access = reply.device.as_ref().map(|device| device.access);
        let host_name = reply
            .host
            .as_ref()
            .map(|host| host.display_name.clone())
            .filter(|name| !name.is_empty());
        let key = match (&reply.host, &reply.device) {
            (Some(host), Some(device)) => Some(format!("{}:{}", host.id, device.id)),
            _ => None,
        };
        let outcome = self.device_trust.this_changes.note_authenticated(ChangesAuth {
            key,
            access,
            changes_requested: reply.changes_requested,
            can_request_changes: reply.can_request_changes,
            code: reply.changes_code.clone(),
            host_name,
        });
        match outcome {
            ChangesOutcome::Nothing => {}
            ChangesOutcome::FetchCode => {
                log::info!("[device-trust] request to make changes open without a code here; asking for it");
                self.send_device_trust(DeviceTrustCall::RequestChanges, devices_request_changes_command);
            }
            ChangesOutcome::RefreshCode => {
                log::info!("[device-trust] request to make changes open; checking the shown code with the host");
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

    /// Device side: **Make changes** asks the host to let THIS device make changes.
    pub(crate) fn ask_to_make_changes(&mut self) {
        if self.device_trust.this_changes.begin_ask() {
            log::info!("[device-trust] asking to make changes");
            self.send_device_trust(DeviceTrustCall::RequestChanges, devices_request_changes_command);
        }
    }

    /// Device side: apply the `devices.request_changes` reply.
    pub(crate) fn device_changes_replied(&mut self, result: Result<Option<Value>, WsError>) {
        match decode_devices_request_changes_reply(result) {
            Ok(reply) => {
                log::info!("[device-trust] devices.request_changes succeeded");
                self.device_trust.this_changes.apply_code(reply.approval_code);
            }
            Err(err) => {
                log::warn!("[device-trust] devices.request_changes refused (code={})", err.code);
                self.device_trust.this_changes.apply_refusal(&err.code);
            }
        }
    }
}
