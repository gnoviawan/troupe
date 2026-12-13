//! Remote access → Devices: "Require approval for new devices" and the new-device notice
//! (seamless Connect access, 2026-12-13; 1:1 with React's Devices section).
//!
//! The host's `requireApproval` comes from `GET /server/config` (`requireDeviceApproval`) and
//! changes live through `POST /server/device-approval`, which the host gates like
//! `/server/remote-writes`: only this desktop, or a Rune web tab with its host-local
//! credential, may change it. A `device.enrolled` event raises "New device signed in" with
//! Revoke (`devices.revoke`) and Dismiss, one notice per device that stays until pressed; the
//! host sends it only to managers' sockets, and this device's own enrollment raises none.
//!
//! Boundary logs name the step and the outcome only, never a device name or code.

use std::collections::BTreeMap;

use client::http::{HttpError, HttpRequest, Method};
use model::device_trust::RemotePolicy;
use model::remote_access::{anchor, copy, fill};
use rune::{El, icon, row};
use serde_json::{Value, json};
use theme::Tokens;
use troupe_protocol::ws::DeviceEnrolledEvent;
use ui::overlay::ToastKind;

use crate::State;
use crate::settings_remote_access_view::{glyph, muted, muted_with_code, row_with};
use crate::settings_troupe_connect::ConnectFetch;

/// Host route that changes "Require approval for new devices" while the server runs.
pub(crate) const DEVICE_APPROVAL_PATH: &str = "/server/device-approval";

#[derive(Default)]
pub struct DeviceApprovalUi {
    /// The host's setting; `None` until read or when the host did not say.
    pub required: Option<bool>,
    /// A change is on its way to the host.
    pub saving: bool,
    /// The host refused or failed the last change.
    pub error: Option<String>,
    /// Bumped by every confirmed change: a read sent before it answers for the old setting.
    pub(crate) generation: u64,
    /// New-device notices on screen, by toast id.
    pub(crate) notices: BTreeMap<u64, EnrolledDevice>,
    /// Devices revoked from their notice and not yet confirmed, by device id: a failure
    /// names them.
    pub(crate) revoking: BTreeMap<String, EnrolledDevice>,
}

/// The device a new-device notice is about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct EnrolledDevice {
    pub id: String,
    pub name: String,
}

impl State {
    /// Read the host's setting (`GET /server/config` `requireDeviceApproval`).
    pub(crate) fn device_approval_load(&mut self) {
        let generation = self.remote_access.approval.generation;
        self.troupe_connect_send(
            ConnectFetch::DeviceApproval { generation },
            HttpRequest::get("/server/config"),
        );
    }

    /// The switch: ask the host to change its setting. Refused here when this client is not
    /// the host, before the setting is known, or while a change is already out.
    pub(crate) fn set_device_approval(&mut self, required: bool) {
        let approval = &self.remote_access.approval;
        if !self.full_control_changeable() || approval.required.is_none() || approval.saving {
            return;
        }
        log::info!(
            "[remote-access] changing Require approval for new devices (required={required})"
        );
        self.remote_access.approval.saving = true;
        self.remote_access.approval.error = None;
        self.troupe_connect_send(
            ConnectFetch::SetDeviceApproval,
            HttpRequest {
                method: Method::Post,
                path: DEVICE_APPROVAL_PATH.into(),
                body: Some(json!({ "requireApproval": required })),
                command_id: None,
            },
        );
    }

    pub(crate) fn device_approval_fetched(
        &mut self,
        tag: ConnectFetch,
        result: Result<Value, HttpError>,
    ) {
        let approval = &mut self.remote_access.approval;
        match tag {
            ConnectFetch::DeviceApproval { generation } => {
                if generation != approval.generation || approval.saving {
                    return;
                }
                let required = result
                    .ok()
                    .and_then(|data| data["requireDeviceApproval"].as_bool());
                if required.is_none() {
                    log::warn!("[remote-access] host approval setting unreadable");
                }
                approval.required = required;
            }
            ConnectFetch::SetDeviceApproval => {
                approval.saving = false;
                match result {
                    Ok(data) => {
                        approval.generation += 1;
                        approval.required = data["requireApproval"].as_bool();
                        log::info!(
                            "[remote-access] Require approval for new devices changed (required={:?})",
                            approval.required
                        );
                    }
                    Err(error) => {
                        log::warn!(
                            "[remote-access] changing Require approval for new devices failed"
                        );
                        approval.error = Some(match error {
                            HttpError::Refused { message, .. } => message,
                            other => other.to_string(),
                        });
                    }
                }
            }
            _ => {}
        }
    }

    /// A device signed in and got a new registry row: tell the manager, with Revoke. A repeat
    /// for the same device replaces its notice.
    pub(crate) fn device_enrolled(&mut self, event: &DeviceEnrolledEvent) {
        if self.device_trust.list.current_device_id.as_deref() == Some(event.device_id.as_str()) {
            return;
        }
        self.dismiss_notice_for(&event.device_id);
        log::info!("[remote-access] new-device notice shown");
        let body = fill(
            "notice.enrolled.body",
            &[("device", &event.name), ("platform", &event.platform)],
        );
        let id = self.toasts.push(
            self.now,
            ToastKind::Message,
            copy("notice.enrolled.title"),
            Some(&body),
        );
        self.toasts.action(id, copy("notice.enrolled.revoke"));
        self.toasts.cancel(id, copy("notice.enrolled.dismiss"));
        self.toasts.stick(id);
        let device = EnrolledDevice {
            id: event.device_id.clone(),
            name: event.name.clone(),
        };
        self.remote_access.approval.notices.insert(id, device);
    }

    /// Close the notice already shown for `device_id`, if any.
    fn dismiss_notice_for(&mut self, device_id: &str) {
        let shown: Vec<u64> = self
            .remote_access
            .approval
            .notices
            .iter()
            .filter(|(_, d)| d.id == device_id)
            .map(|(toast, _)| *toast)
            .collect();
        for toast in shown {
            self.dismiss_device_enrolled(toast);
        }
    }

    /// A new-device notice's Revoke: `devices.revoke` for that device, no confirmation.
    pub(crate) fn run_device_enrolled_revoke(&mut self, toast: u64) {
        let Some(device) = self.remote_access.approval.notices.remove(&toast) else {
            return;
        };
        self.toasts.dismiss(toast);
        log::info!("[remote-access] devices.revoke from the new-device notice");
        let id = device.id.clone();
        self.remote_access
            .approval
            .revoking
            .insert(id.clone(), device);
        if !self.revoke_device_now(id.clone()) {
            self.device_enrolled_revoke_replied(&id, false);
        }
    }

    /// `devices.revoke` answered for `device_id`. A failed revoke from a notice says so.
    pub(crate) fn device_enrolled_revoke_replied(&mut self, device_id: &str, ok: bool) {
        let Some(device) = self.remote_access.approval.revoking.remove(device_id) else {
            return;
        };
        if ok {
            return;
        }
        log::warn!("[remote-access] devices.revoke from the new-device notice failed");
        self.toast_error(
            &fill("notice.enrolled.revokeFailed", &[("device", &device.name)]),
            "",
        );
    }

    /// Another computer replaces this connection. The last host's setting, its change in
    /// flight and its notices go with it. Its replies never arrive, and a notice's Revoke
    /// would reach the new host.
    pub(crate) fn device_approval_reset_for_host_switch(&mut self) {
        let approval = std::mem::take(&mut self.remote_access.approval);
        for toast in approval.notices.into_keys() {
            self.toasts.dismiss(toast);
        }
    }

    /// A new-device notice's Dismiss or close.
    pub(crate) fn dismiss_device_enrolled(&mut self, toast: u64) {
        if self.remote_access.approval.notices.remove(&toast).is_some() {
            self.toasts.dismiss(toast);
        }
    }
}

/// The Devices card's "Require approval for new devices" row, under "Let my devices make
/// changes" and disabled where that switch is: a client without host proof (with the same
/// reason), an administrator view-only policy, an unknown setting, or a change in flight.
pub(crate) fn approval_row(s: &State, t: &'static Tokens) -> El {
    let c = &t.colors;
    let approval = &s.remote_access.approval;
    let checked = approval.required == Some(true);
    let changeable = s.full_control_changeable();
    let admin_view_only = s.device_trust_policy() == RemotePolicy::ViewOnly;
    let disabled = admin_view_only || !changeable || approval.required.is_none() || approval.saving;
    let mut lines = vec![muted_with_code(t, copy("devices.approval.description"))];
    if !changeable && !admin_view_only {
        lines.push(
            row()
                .key("remote-access-device-approval-host-only")
                .pt(4.0)
                .gap(6.0)
                .items_center()
                .child(
                    icon(glyph("Info"), 12.0)
                        .color(c.muted_foreground)
                        .a11y_hidden(),
                )
                .child(muted(
                    t,
                    crate::settings_troupe_connect::FULL_CONTROL_HOST_ONLY,
                )),
        );
    }
    let toggle = ui::Switch::new(checked)
        .label(copy("devices.approval"))
        .disabled(disabled)
        .build(t)
        .key("remote-access-device-approval-switch");
    let toggle = if disabled {
        toggle
    } else {
        toggle.on_press(move |s: &mut State| s.set_device_approval(!checked))
    };
    row_with(
        s,
        t,
        anchor::DEVICE_APPROVAL,
        copy("devices.approval"),
        None,
        lines,
        Some(toggle),
    )
}

/// The host refused or failed the last change: a danger notice under the Devices card.
pub(crate) fn approval_error(s: &State, t: &'static Tokens) -> Option<El> {
    let error = s.remote_access.approval.error.as_deref()?;
    Some(ui::settings::toned_notice(
        t,
        "remote-access-device-approval-error",
        ui::settings::Tone::Danger,
        error,
    ))
}
