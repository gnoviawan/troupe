//! App-level state and host wiring for device trust: pairing QR (`pairing.create`),
//! paired devices list (`devices.list`, `devices.approve`, `devices.reject`,
//! `devices.revoke`), live `device.*` events, and this device's full-screen
//! pending/rejected approval gate.
//!
//! Boundary logs record the action and outcome only — never pairing URLs,
//! secrets, or approval codes.

use std::collections::BTreeMap;

use client::device::{DeviceSecurityState, RefusalKind, device_refusal_kind};
use client::device_trust::{
    DeviceTrustEvent, decode_device_trust_event, decode_devices_approve_reply,
    decode_devices_list_reply, decode_devices_reject_reply, decode_devices_revoke_reply,
    decode_pairing_create_reply, devices_approve_command, devices_list_command,
    devices_reject_command, devices_revoke_command, pairing_create_command,
};
use client::ws::{AuthenticatedReply, Command};
use model::device_trust::{DeviceListModel, PairingModel, PairingStatus, ThisDeviceGate};
use model::setup::{AuthGate, Writes, share};
use rune::{TextEdit, Tx};
use serde_json::Value;
use troupe_protocol::ws::{DeviceAccess, DevicePublic, WsError, WsEvent};
use ui::overlay::ToastKind;

use crate::State;
use crate::first_run::Gate;
use crate::sync::Pending;

/// Overlay key for the destructive revoke confirmation dialog.
pub const REVOKE_CONFIRM: &str = "device-trust-revoke-confirm";

const QR_SCALE: usize = 8;

/// Which device-trust WS call a pending reply answers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum DeviceTrustCall {
    PairingCreate { generation: u64 },
    List,
    Approve(String),
    Reject(String),
    Revoke(String),
}

/// UI and model state for device trust in the Rune app.
#[derive(Default)]
pub struct DeviceTrustUi {
    pub pairing: PairingModel,
    pub pairing_open: bool,
    pub qr: Option<rune::Pixels>,
    pub copied_until: Option<f64>,
    copy_url: Option<String>,
    pub list: DeviceListModel,
    /// Per-device manual 6-digit approval code input when no live `device.paired`
    /// event delivered the short code.
    pub manual_codes: BTreeMap<String, TextEdit>,
    /// The approved device awaiting revoke confirmation before `devices.revoke` sends.
    pub revoke_target: Option<DevicePublic>,
    /// Full-screen gate for THIS device when pending approval or rejected.
    pub gate: ThisDeviceGate,
    /// Test hook: fixed wall-clock ms for deterministic countdown and last-seen tests.
    #[cfg(test)]
    pub(crate) now_ms_override: Option<u64>,
}

fn build_qr_pixels(url: &str) -> Option<rune::Pixels> {
    share::qr_modules(url).map(|(side, dark)| {
        let pixels = rune::Pixels::new();
        let px = (side * QR_SCALE) as u32;
        pixels.set(px, px, share::qr_rgba(side, &dark, QR_SCALE));
        pixels
    })
}

fn sanitize_digits(input: &str) -> String {
    input.chars().filter(char::is_ascii_digit).take(6).collect()
}

impl State {
    pub(crate) fn device_trust_now_ms(&self) -> u64 {
        #[cfg(test)]
        if let Some(now) = self.device_trust.now_ms_override {
            return now;
        }
        crate::ids::now_ms() as u64
    }

    pub(crate) fn device_trust_secure_context_required(&self) -> bool {
        self.device_security == DeviceSecurityState::SecureContextRequired
    }

    /// Effective administrator policy for device trust (`None` means unrestricted/unresolved).
    pub(crate) fn device_trust_policy(&self) -> Option<&str> {
        match self.first_run.remote_policy.as_deref() {
            Some("off") => Some("off"),
            Some("view-only") => Some("view-only"),
            _ => None,
        }
    }

    /// Whether the pairing panel may offer Full control.
    pub(crate) fn device_trust_can_full_control(&self) -> bool {
        if matches!(self.device_trust_policy(), Some("off" | "view-only")) {
            return false;
        }
        if !crate::settings_about::is_web(self) {
            return true;
        }
        self.about.allow_writes || self.first_run.writes == Writes::Admitted
    }

    fn send_device_trust(&mut self, call_tag: DeviceTrustCall, build: impl FnOnce(client::CallId) -> Command) {
        let call = self.next_ws_call_id(Pending::DeviceTrust(call_tag));
        self.send(build(call));
    }

    /// Settings → About opened: load the paired devices list when policy allows.
    pub(crate) fn device_trust_about_opened(&mut self) {
        if self.device_trust_policy() == Some("off") {
            self.device_trust.list.set_policy_off();
            return;
        }
        if self.device_trust.list.loading || self.device_trust.list.refreshing {
            return;
        }
        self.refresh_devices();
    }

    /// Settings closed: stop background pairing regeneration and close revoke confirm.
    pub(crate) fn device_trust_close_settings(&mut self) {
        self.device_trust.pairing_open = false;
        self.device_trust.pairing.reset();
        self.device_trust.qr = None;
        self.device_trust.copied_until = None;
        self.device_trust.copy_url = None;
        self.device_trust.revoke_target = None;
        self.close(REVOKE_CONFIRM);
    }

    /// Toggle the inline pairing QR panel in Settings → About → Paired devices.
    pub(crate) fn toggle_device_pairing(&mut self) {
        if self.device_trust.pairing_open {
            self.device_trust.pairing_open = false;
            self.device_trust.pairing.reset();
            self.device_trust.qr = None;
            self.device_trust.copied_until = None;
        } else {
            self.device_trust.pairing_open = true;
            self.start_device_pairing();
        }
    }

    /// Switch the pairing panel between View only and Full control and mint a fresh code.
    pub(crate) fn set_device_pairing_access(&mut self, access: DeviceAccess) {
        let changed = self.device_trust.pairing.requested_access != access;
        self.device_trust.pairing.requested_access = access;
        if changed {
            self.device_trust.qr = None;
            self.device_trust.copy_url = None;
            self.device_trust.copied_until = None;
        }
        if self.device_trust.pairing_open {
            self.start_device_pairing();
        }
    }

    /// Mint a fresh single-use pairing URL via `pairing.create`.
    pub(crate) fn start_device_pairing(&mut self) {
        if self.device_trust_secure_context_required() {
            self.device_trust.pairing.reset();
            self.device_trust.qr = None;
            self.device_trust.copy_url = None;
            self.device_trust.copied_until = None;
            log::info!("[device-trust] pairing blocked: secure context required");
            return;
        }
        let policy = self.device_trust_policy().map(str::to_owned);
        if policy.as_deref() == Some("off") {
            self.device_trust.pairing.set_policy_off();
            self.device_trust.qr = None;
            self.device_trust.copy_url = None;
            self.device_trust.copied_until = None;
            return;
        }
        let can_full = self.device_trust_can_full_control();
        let access = self
            .device_trust
            .pairing
            .resolve_access(can_full, policy.as_deref());
        let generation = self.device_trust.pairing.begin_create(access);
        if self.device_trust.pairing.url.is_none() {
            self.device_trust.qr = None;
            self.device_trust.copy_url = None;
            self.device_trust.copied_until = None;
        }
        self.send_device_trust(DeviceTrustCall::PairingCreate { generation }, move |call| {
            pairing_create_command(call, access)
        });
    }

    /// Queue the active pairing URL for clipboard copy on the next tick.
    pub(crate) fn copy_pairing_link(&mut self) {
        if self.device_trust.pairing.status != PairingStatus::Ready
            || self.device_trust.pairing.url_access != Some(self.device_trust.pairing.effective_access)
        {
            return;
        }
        let Some(url) = self.device_trust.pairing.url.clone() else {
            return;
        };
        self.device_trust.copy_url = Some(url);
        log::info!(
            "[device-trust] queued pairing link copy (access={:?})",
            self.device_trust.pairing.effective_access
        );
    }

    /// Fetch the paired devices list via `devices.list`.
    pub(crate) fn refresh_devices(&mut self) {
        if self.device_trust_policy() == Some("off") {
            self.device_trust.list.set_policy_off();
            return;
        }
        self.device_trust.list.begin_load();
        self.send_device_trust(DeviceTrustCall::List, devices_list_command);
    }

    /// Read the effective 6-digit approval code for a pending device (live event
    /// code first, else manual text input).
    pub(crate) fn effective_approval_code(&self, device_id: &str) -> String {
        if let Some(live) = self.device_trust.list.pending_approval_codes.get(device_id) {
            return live.trim().to_owned();
        }
        self.device_trust
            .manual_codes
            .get(device_id)
            .map(|edit| sanitize_digits(&edit.text))
            .unwrap_or_default()
    }

    /// Ensure a manual 6-digit input buffer exists for `device_id` and return it.
    pub(crate) fn manual_code_edit(&mut self, device_id: &str) -> &mut TextEdit {
        self.device_trust
            .manual_codes
            .entry(device_id.to_owned())
            .or_insert_with(|| TextEdit::new(""))
    }

    /// Keep a manual approval code input constrained to digits and at most 6 characters.
    pub(crate) fn sanitize_manual_code(&mut self, device_id: &str) {
        if let Some(edit) = self.device_trust.manual_codes.get_mut(device_id) {
            let cleaned = sanitize_digits(&edit.text);
            if edit.text != cleaned {
                *edit = TextEdit::new(cleaned);
            }
        }
    }

    /// Approve a pending device once a 6-digit comparison code is present.
    pub(crate) fn approve_device(&mut self, device_id: &str, access: DeviceAccess) {
        let code = self.effective_approval_code(device_id);
        if code.len() != 6 || !code.bytes().all(|b| b.is_ascii_digit()) {
            return;
        }
        self.device_trust.list.begin_action(device_id);
        let id = device_id.to_owned();
        self.send_device_trust(DeviceTrustCall::Approve(id.clone()), move |call| {
            devices_approve_command(call, id, code, access)
        });
    }

    /// Reject a pending device immediately via `devices.reject`.
    pub(crate) fn reject_device(&mut self, device_id: &str) {
        self.device_trust.list.begin_action(device_id);
        let id = device_id.to_owned();
        self.send_device_trust(DeviceTrustCall::Reject(id.clone()), move |call| {
            devices_reject_command(call, id)
        });
    }

    /// Stage an approved device for revoke confirmation — never sends `devices.revoke` directly.
    pub(crate) fn request_revoke_device(&mut self, device: DevicePublic) {
        self.device_trust.list.action_error = None;
        self.device_trust.revoke_target = Some(device);
        self.overlays.open(REVOKE_CONFIRM);
    }

    /// Dismiss the revoke confirmation dialog without revoking (ignored while in flight).
    pub(crate) fn cancel_revoke_device(&mut self) {
        if let Some(target) = &self.device_trust.revoke_target
            && self.device_trust.list.busy_device_id.as_deref() == Some(target.id.as_str())
        {
            return;
        }
        self.device_trust.revoke_target = None;
        self.close(REVOKE_CONFIRM);
    }

    /// Confirm revocation from the dialog and send `devices.revoke`.
    pub(crate) fn confirm_revoke_device(&mut self) {
        let Some(target) = self.device_trust.revoke_target.clone() else {
            self.close(REVOKE_CONFIRM);
            return;
        };
        let id = target.id;
        self.device_trust.list.begin_action(&id);
        self.send_device_trust(DeviceTrustCall::Revoke(id.clone()), move |call| {
            devices_revoke_command(call, id)
        });
    }

    /// Apply a reply to any of the five device-trust WS methods.
    pub(crate) fn device_trust_replied(
        &mut self,
        call: DeviceTrustCall,
        result: Result<Option<Value>, WsError>,
    ) {
        match call {
            DeviceTrustCall::PairingCreate { generation } => {
                match decode_pairing_create_reply(result) {
                    Ok(reply) => {
                        let now_ms = self.device_trust_now_ms();
                        let url = reply.url.clone();
                        if self.device_trust.pairing.apply_reply(generation, reply, now_ms) {
                            self.device_trust.qr = build_qr_pixels(&url);
                            log::info!(
                                "[device-trust] pairing.create succeeded (access={:?})",
                                self.device_trust.pairing.effective_access
                            );
                        }
                    }
                    Err(err) => {
                        if self.device_trust.pairing.apply_error(generation, Some(&err.code)) {
                            self.device_trust.qr = None;
                            log::warn!(
                                "[device-trust] pairing.create failed (code={})",
                                err.code
                            );
                        }
                    }
                }
            }
            DeviceTrustCall::List => match decode_devices_list_reply(result) {
                Ok(devices) => {
                    self.device_trust.list.apply_list_ok(devices);
                }
                Err(err) => {
                    log::warn!("[device-trust] devices.list failed (code={})", err.code);
                    self.device_trust.list.apply_list_err(Some(&err.code));
                }
            },
            DeviceTrustCall::Approve(id) => match decode_devices_approve_reply(result) {
                Ok(_) => {
                    log::info!("[device-trust] devices.approve succeeded");
                    self.device_trust.list.apply_action_ok(&id);
                    self.device_trust.manual_codes.remove(&id);
                    self.refresh_devices();
                }
                Err(err) => {
                    log::warn!("[device-trust] devices.approve failed (code={})", err.code);
                    self.device_trust.list.apply_action_err(&id, Some(&err.code));
                }
            },
            DeviceTrustCall::Reject(id) => match decode_devices_reject_reply(result) {
                Ok(_) => {
                    log::info!("[device-trust] devices.reject succeeded");
                    self.device_trust.list.apply_action_ok(&id);
                    self.device_trust.manual_codes.remove(&id);
                    self.refresh_devices();
                }
                Err(err) => {
                    log::warn!("[device-trust] devices.reject failed (code={})", err.code);
                    self.device_trust.list.apply_action_err(&id, Some(&err.code));
                }
            },
            DeviceTrustCall::Revoke(id) => match decode_devices_revoke_reply(result) {
                Ok(_) => {
                    log::info!("[device-trust] devices.revoke succeeded");
                    self.device_trust.list.apply_action_ok(&id);
                    self.device_trust.revoke_target = None;
                    self.close(REVOKE_CONFIRM);
                    self.refresh_devices();
                }
                Err(err) => {
                    log::warn!("[device-trust] devices.revoke failed (code={})", err.code);
                    self.device_trust.list.apply_action_err(&id, Some(&err.code));
                }
            },
        }
    }

    /// Record this device's registry id and clear the waiting screen once a fresh
    /// authenticated socket succeeds.
    pub(crate) fn device_trust_authenticated(&mut self, reply: &AuthenticatedReply) {
        if let Some(device) = &reply.device {
            self.device_trust.list.current_device_id = Some(device.id.clone());
        }
        self.device_trust.gate.clear_on_authenticated();
    }

    /// Enter the full-screen "Waiting for approval" gate with the optional short code.
    pub(crate) fn device_trust_waiting(&mut self, approval_code: Option<String>) {
        log::info!(
            "[device-trust] device pending approval (hasCode={})",
            approval_code.as_deref().is_some_and(|c| !c.is_empty())
        );
        self.device_trust.gate.enter_waiting(approval_code);
    }

    /// Enter the full-screen "This device was not approved" gate on rejection.
    pub(crate) fn device_trust_rejected(&mut self) {
        log::warn!("[device-trust] device pairing rejected by operator");
        self.device_trust.gate.enter_rejected();
    }

    /// Inspect a `Status::Halted` refusal code for terminal device rejection.
    pub(crate) fn device_trust_status_halted(&mut self, code: &str) {
        if device_refusal_kind(code) == Some(RefusalKind::Rejected) {
            self.device_trust_rejected();
        }
    }

    /// Cancel pending approval: forget stored device trust and leave the waiting screen.
    pub(crate) fn cancel_pending_device(&mut self) {
        if let ThisDeviceGate::Waiting { cancelling, .. } = &mut self.device_trust.gate {
            *cancelling = true;
        }
        log::info!("[device-trust] pending device pairing cancelled; forgetting credential");
        self.send(Command::CancelPendingDevice);
        self.device_trust.gate = ThisDeviceGate::None;
        if self.first_run.gate != Gate::Off {
            self.first_run.auth = AuthGate::Unauthorized;
        }
    }

    /// Leave the rejected screen and clear the rejected credential so the user can pair again.
    pub(crate) fn pair_again_device(&mut self) {
        log::info!("[device-trust] leaving rejected screen to pair again");
        self.send(Command::CancelPendingDevice);
        self.device_trust.gate = ThisDeviceGate::None;
        if self.first_run.gate != Gate::Off {
            self.first_run.auth = AuthGate::Unauthorized;
        }
    }

    /// Apply live `device.paired`, `device.approved`, and `device.revoked` events.
    pub(crate) fn device_trust_event(&mut self, event: &WsEvent) {
        let Some(trust_event) = decode_device_trust_event(event) else {
            return;
        };
        match &trust_event {
            DeviceTrustEvent::Paired(ev) => self.device_trust.list.on_device_paired(ev),
            DeviceTrustEvent::Approved(ev) => self.device_trust.list.on_device_approved(ev),
            DeviceTrustEvent::Revoked(ev) => self.device_trust.list.on_device_revoked(ev),
        }
        let about_open = self.overlays.is_open(crate::settings_view::APP)
            && self.settings_ui.page == Some("about");
        if about_open {
            self.refresh_devices();
        }
    }

    /// Advance the pairing expiry countdown, auto-regenerate on expiry, and flush clipboard copies.
    pub(crate) fn device_trust_tick(&mut self, now: f64, tx: &mut Tx) -> Option<f64> {
        if let Some(url) = self.device_trust.copy_url.take() {
            tx.copy(url);
            self.device_trust.copied_until = Some(now + 1.5);
            self.toasts.push(now, ToastKind::Success, "Link copied", None);
        }
        if self.device_trust.copied_until.is_some_and(|until| now >= until) {
            self.device_trust.copied_until = None;
        }
        let mut next_wake = self.device_trust.copied_until;
        if self.device_trust.pairing_open
            && self.device_trust.pairing.status == PairingStatus::Ready
            && !self.device_trust.pairing.regenerating
        {
            let now_ms = self.device_trust_now_ms();
            if self.device_trust.pairing.tick(now_ms) {
                log::info!("[device-trust] pairing code expired; regenerating");
                self.start_device_pairing();
            } else {
                let tick_due = now + 1.0;
                next_wake = Some(next_wake.map_or(tick_due, |w| w.min(tick_due)));
            }
        }
        next_wake
    }
}
