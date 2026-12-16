//! Removed devices in Remote access → Devices (#2983): a revoked or denied device stays listed
//! so the owner can see why it is refused. A revoked device can be restored (`devices.restore`,
//! back as view only); either kind can be deleted for good (`devices.forget`) after a
//! confirmation. Boundary logs record the action and outcome only.

use client::device_trust::{
    decode_devices_forget_reply, decode_devices_restore_reply, devices_forget_command,
    devices_restore_command,
};
use model::device_trust::{DeviceDisplayState, device_display_state, is_compat_device};
use model::remote_access::{copy, fill};
use rune::{El, col, icon, row, text};
use serde_json::Value;
use theme::Tokens;
use troupe_protocol::ws::{DeviceApproval, DevicePublic, WsError};
use ui::overlay::{ConfirmDialog, ConfirmVariant};
use ui::settings::card;
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant};

use crate::State;
use crate::device_trust::DeviceTrustCall;
use crate::settings_remote_access_devices_view::{device_meta, platform_glyph};
use crate::settings_remote_access_view::{glyph, icon_tile, muted, tag};

/// Overlay id of the "Delete {device}?" confirmation.
pub const FORGET_CONFIRM: &str = "device-trust-forget-confirm";

/// A device the page lists under Removed devices: revoked, or denied at approval.
#[must_use]
pub(crate) fn is_removed(device: &DevicePublic) -> bool {
    matches!(device_display_state(device), DeviceDisplayState::Revoked | DeviceDisplayState::Rejected)
}

/// Whether a removed device's row offers Restore, mirroring the host's `devices.restore` rule
/// (React `canRestoreDevice`): revoked, approved, and not an old access link. A pending device
/// has no approval code left, a denied one would stay refused, and an old access link's bearer
/// token is gone; those pair again instead.
#[must_use]
pub(crate) fn can_restore(device: &DevicePublic) -> bool {
    device.revoked && device.approval == DeviceApproval::Approved && !is_compat_device(device)
}

impl State {
    pub(crate) fn toggle_removed_devices(&mut self) {
        self.device_trust.removed_open = !self.device_trust.removed_open;
    }

    /// Send `devices.restore` for a removed device.
    pub(crate) fn restore_device(&mut self, device: &DevicePublic) {
        if !self.device_trust_policy().allows_device_trust() || !can_restore(device) {
            return;
        }
        let id = device.id.clone();
        self.device_trust.list.begin_action(&id);
        self.send_device_trust(DeviceTrustCall::Restore(id.clone()), move |call| devices_restore_command(call, id));
    }

    /// Stage a removed device for delete confirmation; never sends `devices.forget` directly.
    pub(crate) fn request_forget_device(&mut self, device: DevicePublic) {
        if !self.device_trust_policy().allows_device_trust() {
            return;
        }
        self.device_trust.list.action_error = None;
        self.device_trust.forget_target = Some(device);
        self.overlays.open(FORGET_CONFIRM);
    }

    /// Dismiss the delete confirmation (ignored while the delete is in flight).
    pub(crate) fn cancel_forget_device(&mut self) {
        if let Some(target) = &self.device_trust.forget_target
            && self.device_trust.list.is_busy(&target.id)
        {
            return;
        }
        self.device_trust.forget_target = None;
        self.close(FORGET_CONFIRM);
    }

    /// Confirm the delete and send `devices.forget`.
    pub(crate) fn confirm_forget_device(&mut self) {
        let Some(target) = self.device_trust.forget_target.clone() else {
            self.close(FORGET_CONFIRM);
            return;
        };
        if !self.device_trust_policy().allows_device_trust() {
            self.device_trust.forget_target = None;
            self.close(FORGET_CONFIRM);
            return;
        }
        let id = target.id;
        self.device_trust.list.begin_action(&id);
        self.send_device_trust(DeviceTrustCall::Forget(id.clone()), move |call| devices_forget_command(call, id));
    }

    pub(crate) fn device_restore_replied(&mut self, id: &str, result: Result<Option<Value>, WsError>) {
        match decode_devices_restore_reply(result) {
            Ok(_) => {
                log::info!("[device-trust] devices.restore succeeded");
                self.device_trust.list.apply_action_ok(id);
                self.refresh_devices();
            }
            Err(err) => {
                log::warn!("[device-trust] devices.restore failed (code={})", err.code);
                self.device_trust.list.apply_action_err(id, Some(&err.code));
            }
        }
    }

    pub(crate) fn device_forget_replied(&mut self, id: &str, result: Result<Option<Value>, WsError>) {
        match decode_devices_forget_reply(result) {
            Ok(_) => {
                log::info!("[device-trust] devices.forget succeeded");
                self.device_trust.list.apply_action_ok(id);
                if self.device_trust.forget_target.as_ref().is_some_and(|target| target.id == id) {
                    self.device_trust.forget_target = None;
                    self.close(FORGET_CONFIRM);
                }
                self.refresh_devices();
            }
            Err(err) => {
                log::warn!("[device-trust] devices.forget failed (code={})", err.code);
                self.device_trust.list.apply_action_err(id, Some(&err.code));
            }
        }
    }
}

/// "Delete {device}? It disappears from this list and stays blocked. …" (React `devices.removed.deleteConfirm`).
pub(crate) fn forget_confirm(s: &State, t: &'static Tokens, layer: &mut Vec<El>) {
    let Some(target) = s.device_trust.forget_target.as_ref() else {
        return;
    };
    let template = model::remote_access::copy("devices.removed.deleteConfirm");
    let vars = [("device", target.name.as_str())];
    let (title, message) = match template.split_once("? ") {
        Some((question, rest)) => (
            model::remote_access::fill_text(&format!("{question}?"), &vars),
            model::remote_access::fill_text(rest, &vars),
        ),
        None => (model::remote_access::fill_text(template, &vars), String::new()),
    };
    let dialog_error =
        s.device_trust.list.action_error.as_ref().and_then(|(id, msg)| (id == &target.id).then_some(*msg));
    let mut dialog = ConfirmDialog::new(FORGET_CONFIRM, title, message)
        .variant(ConfirmVariant::Danger)
        .confirm_label(model::remote_access::copy("devices.removed.delete"))
        .cancel_label("Cancel")
        .loading(s.device_trust.list.is_busy(&target.id))
        .open(s.overlays.is_open(FORGET_CONFIRM))
        .on_cancel(|s: &mut State| s.cancel_forget_device())
        .on_confirm(|s: &mut State| s.confirm_forget_device());
    if let Some(err_msg) = dialog_error {
        dialog = dialog.extra(
            text(err_msg)
                .key("device-forget-dialog-error")
                .role("alert")
                .font(sans(12.0, 400.0, 16.0))
                .color(t.colors.destructive)
                .wrap(),
        );
    }
    dialog.build(t, layer);
}

/// The collapsed "Removed devices (n)" card under the active devices; `None` when there are none.
pub(crate) fn removed_card(s: &State, t: &'static Tokens, devices: &[DevicePublic]) -> Option<El> {
    let removed: Vec<&DevicePublic> = devices.iter().filter(|d| is_removed(d)).collect();
    if removed.is_empty() {
        return None;
    }
    let c = &t.colors;
    let open = s.device_trust.removed_open;
    let header = row()
        .key("remote-access-removed-toggle")
        .role("button")
        .expanded(open)
        .w_full()
        .px(16.0)
        .py(12.0)
        .gap(8.0)
        .items_center()
        .child(icon(glyph(if open { "ChevronDown" } else { "ChevronRight" }), 12.0).color(c.foreground).a11y_hidden())
        .child(
            text(fill("devices.removed.title", &[("n", &removed.len().to_string())]))
                .font(sans(12.0, 500.0, 16.0))
                .color(c.foreground),
        )
        .on_press(|s: &mut State| s.toggle_removed_devices());
    let mut rows = vec![header];
    if open {
        rows.push(col().px(16.0).pb(8.0).child(muted(t, copy("devices.removed.body"))));
        let now_ms = s.device_trust_now_ms();
        rows.extend(removed.into_iter().map(|device| removed_row(s, t, device, now_ms)));
    }
    Some(card(t, "remote-access-removed-devices", rows))
}

fn removed_row(s: &State, t: &'static Tokens, device: &DevicePublic, now_ms: u64) -> El {
    let c = &t.colors;
    let id = device.id.clone();
    let busy = s.device_trust.list.is_busy(&id);
    let word = if device.revoked { copy("devices.removed.tag") } else { copy("devices.removed.deniedTag") };
    let title = row()
        .gap(8.0)
        .items_center()
        .child(text(device.name.clone()).font(sans(12.0, 500.0, 16.0)).color(c.foreground).single_line().truncate())
        .child(tag(t, format!("removed-device-tag-{id}"), word));
    let mut words = col().grow(1.0).min_w(0.0).gap(2.0).child(title).child(muted(t, device_meta(s, device, now_ms)));
    if let Some((_, message)) = s
        .device_trust
        .list
        .action_error
        .as_ref()
        .filter(|(err_id, _)| *err_id == id && s.device_trust.forget_target.is_none())
    {
        words = words.child(text(*message).role("alert").font(sans(12.0, 400.0, 16.0)).color(c.destructive).wrap());
    }
    let mut actions = row().gap(6.0).items_center();
    if can_restore(device) {
        let target = device.clone();
        actions = actions.child(
            Button::new(copy("devices.removed.restore"))
                .variant(ButtonVariant::Secondary)
                .size(ButtonSize::Xs)
                .disabled(busy)
                .build(t)
                .key(format!("removed-device-restore-{id}"))
                .on_press(move |s: &mut State| s.restore_device(&target)),
        );
    }
    let target = device.clone();
    actions = actions.child(
        Button::new(copy("devices.removed.delete"))
            .variant(ButtonVariant::Ghost)
            .size(ButtonSize::Xs)
            .disabled(busy)
            .build(t)
            .key(format!("removed-device-delete-{id}"))
            .on_press(move |s: &mut State| s.request_forget_device(target.clone())),
    );
    row()
        .key(format!("removed-device-row-{id}"))
        .w_full()
        .px(16.0)
        .py(12.0)
        .gap(12.0)
        .flex_wrap()
        .items_center()
        .child(icon_tile(t, platform_glyph(&device.platform)))
        .child(words)
        .child(actions)
}
