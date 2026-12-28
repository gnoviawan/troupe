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
use model::device_trust::{
    DeviceListModel, PairingModel, PairingStatus, RemotePolicy, ThisDeviceGate,
};
use model::setup::{AuthGate, Writes, share};
use rune::{TextEdit, Tx};
use serde_json::Value;
use troupe_protocol::ws::{DeviceAccess, DeviceApproval, DevicePublic, WsError, WsEvent};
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
    List { generation: u64 },
    Approve(String),
    Reject(String),
    Revoke(String),
    SetAccess(String),
    /// [`State::allow_device`]'s approve step, then its raise to full control.
    Allow { id: String, access: DeviceAccess },
    AllowFull(String),
    Restore(String),
    Forget(String),
    /// THIS device's `devices.request_changes`.
    RequestChanges,
}

/// UI and model state for device trust in the Rune app.
#[derive(Default)]
pub struct DeviceTrustUi {
    pub pairing: PairingModel,
    pub pairing_open: bool,
    /// The open panel belongs to a card that owns pairing (the web Connect another device card,
    /// the desktop Tunnel address card), not to Paired devices' own Pair a device toggle.
    pub(crate) pairing_from_card: bool,
    pub qr: Option<rune::Pixels>,
    pub copied_until: Option<f64>,
    pub list: DeviceListModel,
    /// Per-device manual 6-digit approval code input when no live `device.paired`
    /// event delivered the short code.
    pub manual_codes: BTreeMap<String, TextEdit>,
    /// The approved device awaiting revoke confirmation before `devices.revoke` sends.
    pub revoke_target: Option<DevicePublic>,
    /// The removed device awaiting delete confirmation before `devices.forget` sends.
    pub forget_target: Option<DevicePublic>,
    /// Remote access → Devices shows its Removed devices rows.
    pub removed_open: bool,
    /// THIS device awaiting confirmation before it lowers itself to view-only.
    pub access_confirm_target: Option<DevicePublic>,
    /// Full-screen gate for THIS device when pending approval or rejected.
    pub gate: ThisDeviceGate,
    /// THIS device's request to make changes (a view-only Troupe Connect device).
    pub this_changes: model::device_changes::ThisDeviceChanges,
    /// What [`State::device_trust_reconcile`] last resolved, so it acts on transitions.
    pub(crate) resolved: Option<DeviceTrustResolved>,
    /// What device trust resolved to when the server last refused `pairing.create` with
    /// `REMOTE_POLICY_OFF`. The refusal stands until a resolved input changes (React re-runs
    /// the pairing effect only when a dependency changes), so a poll that confirms the same
    /// permitted policy does not retry.
    pub(crate) pairing_refused_under: Option<DeviceTrustResolved>,
    /// Test hook: fixed wall-clock ms for deterministic countdown and last-seen tests.
    #[cfg(test)]
    pub(crate) now_ms_override: Option<u64>,
}

/// Every input that decides what device trust may show and do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct DeviceTrustInputs {
    /// Administrator policy from `/health` (`Unresolved` until it confirms a known value).
    pub policy: RemotePolicy,
    /// A web client (browser, or the desktop's own web gate) rather than the desktop host.
    pub web: bool,
    /// Desktop: the host's remote-writes setting as the latest tunnel poll read it.
    pub host_allows_writes: bool,
    /// Web: this client's write admission, narrowed by `/server/config` when it has loaded
    /// (React `shareLinkAllowsWrites`).
    pub web_link_allows_writes: bool,
    /// `/health` says this is a standalone server.
    pub standalone: bool,
    /// A card that owns pairing is shown: on the web, Connect another device (`/server/config`
    /// loaded); on the desktop, Tunnel address while remote access runs (React
    /// `RemoteAccessPopover` mounts `ServerQrPanel` while `isRunning`).
    pub connect_card: bool,
    /// The access level the pairing selector asks for.
    pub requested_access: DeviceAccess,
}

/// What device trust may do for a set of [`DeviceTrustInputs`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct DeviceTrustResolved {
    pub policy: RemotePolicy,
    pub web: bool,
    /// `devices.list` and the row actions may run.
    pub list_allowed: bool,
    /// `pairing.create` may run.
    pub pairing_allowed: bool,
    /// The selector may offer Full control (React `canFullControl`).
    pub can_full_control: bool,
    /// The access a pairing code may carry now (React `effectiveAccess`).
    pub access: DeviceAccess,
    /// The Connect another device (web) or Tunnel address (desktop) card is shown and owns
    /// pairing.
    pub connect_card: bool,
    /// Web: Paired devices may offer its own Pair a device toggle, before the check on this
    /// device's own row (React `canPairFromSection`).
    pub section_may_pair: bool,
}

/// Resolve device trust from its inputs. Pure, and fails closed: anything but a confirmed
/// `view-only` or `unrestricted` policy allows nothing, and Full control needs `unrestricted`
/// plus the host's (desktop) or the share link's (web) write admission.
pub(crate) fn resolve_device_trust(inputs: &DeviceTrustInputs) -> DeviceTrustResolved {
    let allowed = inputs.policy.allows_device_trust();
    let writes = if inputs.web { inputs.web_link_allows_writes } else { inputs.host_allows_writes };
    let can_full_control = inputs.policy == RemotePolicy::Unrestricted && writes;
    let access = if can_full_control { inputs.requested_access } else { DeviceAccess::ViewOnly };
    DeviceTrustResolved {
        policy: inputs.policy,
        web: inputs.web,
        list_allowed: allowed,
        pairing_allowed: allowed,
        can_full_control,
        access,
        connect_card: allowed && inputs.connect_card,
        section_may_pair: allowed && inputs.web && !inputs.standalone && !inputs.connect_card && can_full_control,
    }
}

pub(crate) fn build_qr_pixels(url: &str) -> Option<rune::Pixels> {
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

    /// Effective administrator policy for device trust.
    /// Returns `RemotePolicy::Unresolved` until `/health` confirms a known value.
    pub(crate) fn device_trust_policy(&self) -> RemotePolicy {
        RemotePolicy::from_wire(self.first_run.remote_policy.as_deref())
    }

    /// The raw device-trust inputs as they stand now, for [`resolve_device_trust`].
    pub(crate) fn device_trust_inputs(&self) -> DeviceTrustInputs {
        let web = crate::settings_about::is_web(self);
        let admits = self.first_run.writes == Writes::Admitted;
        let web_link_allows_writes = match &self.about.config {
            Some(config) => {
                let (origin, hostname) = crate::settings_server::page_location();
                share::link_allows_writes(&origin, &hostname, admits, config.allow_remote_writes)
            }
            None => admits,
        };
        DeviceTrustInputs {
            policy: self.device_trust_policy(),
            web,
            host_allows_writes: self.about.host_allows_writes,
            web_link_allows_writes,
            standalone: self.first_run.standalone_server,
            // Remote access's Add a device sheet shows Pair without GitHub (#2840): the only
            // panel that mints a code. A standalone server's web client also waits for
            // `/server/config` (React `ServerSection` mounted `ServerQrPanel` once it loaded).
            // The desktop also waits for a poll to read the host's remote-writes setting, so the
            // code mints at the access the host permits instead of View only first.
            connect_card: self.remote_access_pairing_shown()
                && if web {
                    self.about.config.is_some()
                        || (!self.first_run.standalone_server && self.remote_access_web_device_may_pair())
                } else {
                    self.about.tunnel.host_writes_read || !self.tunnel_allowed()
                },
            requested_access: self.device_trust.pairing.requested_access,
        }
    }

    pub(crate) fn device_trust_resolved(&self) -> DeviceTrustResolved {
        resolve_device_trust(&self.device_trust_inputs())
    }

    /// Whether the pairing panel may offer Full control (React `ServerQrPanel` `canFullControl`).
    pub(crate) fn device_trust_can_full_control(&self) -> bool {
        self.device_trust_resolved().can_full_control
    }

    /// The host's remote-writes setting as the latest tunnel poll read it (`/server/tunnel/share`
    /// `remoteWrites`, React `remoteStatus.allowWrites`); `false` whenever a poll could not read
    /// it. Not `/health` `allowRemoteWrites`, which is this peer's own write admission and is
    /// always true over loopback.
    pub(crate) fn device_trust_host_writes_updated(&mut self, allows: bool) {
        self.about.host_allows_writes = allows;
        self.device_trust_reconcile();
    }

    /// The one place device trust reacts to its inputs (policy, host writes, write admission,
    /// standalone, server config, About opening). Callers change an input, then call this;
    /// it is idempotent, so calling it when nothing changed does nothing.
    ///
    /// - List not allowed: rows, `has_loaded` and any revoke confirmation clear. List allowed
    ///   again while About is open: it reloads.
    /// - Pairing not allowed: the code clears (`PolicyOff` under off, `Idle` while unresolved).
    ///   Allowed while About is open, with the panel or Connect another device card open: an
    ///   `Idle` panel mints, a server `REMOTE_POLICY_OFF` refusal retries only once a resolved
    ///   input changed since it, and a code whose access differs from the permitted access
    ///   re-mints (React re-derives `effectiveAccess`, which re-runs `pairing.create`). Nothing
    ///   opens or mints while About is closed: React's unmount cancels a late `/server/config`.
    pub(crate) fn device_trust_reconcile(&mut self) {
        let open = self.remote_access_open();
        self.device_trust_reconcile_with(open);
    }

    /// [`Self::device_trust_reconcile`] with About's visibility given: About opening counts as
    /// open before the Settings overlay itself has opened.
    fn device_trust_reconcile_with(&mut self, about_open: bool) {
        let resolved = self.device_trust_resolved();
        let previous = self.device_trust.resolved.replace(resolved);

        if resolved.list_allowed {
            let list = &self.device_trust.list;
            let became_allowed = previous.is_none_or(|p| !p.list_allowed);
            if about_open && became_allowed && !list.loading && !list.refreshing {
                self.refresh_devices();
            }
        } else {
            match resolved.policy {
                RemotePolicy::Off => self.device_trust.list.set_policy_off(),
                _ => self.device_trust.list.clear(),
            }
            if self.device_trust.revoke_target.take().is_some() || self.overlays.is_open(REVOKE_CONFIRM) {
                self.close(REVOKE_CONFIRM);
            }
            self.dismiss_device_access_confirm();
        }

        if !resolved.pairing_allowed {
            let pairing = &mut self.device_trust.pairing;
            match resolved.policy {
                RemotePolicy::Off if pairing.status != PairingStatus::PolicyOff => pairing.set_policy_off(),
                RemotePolicy::Off => {}
                _ if pairing.status != PairingStatus::Idle || pairing.url.is_some() => pairing.reset(),
                _ => {}
            }
            self.device_trust.qr = None;
            self.device_trust.copied_until = None;
            self.device_trust.pairing_refused_under = None;
            return;
        }
        if !about_open {
            return;
        }
        if resolved.connect_card && !self.device_trust.pairing_from_card {
            // The card takes over pairing. In React it is a newly mounted `ServerQrPanel`, so a
            // panel Paired devices held unmounts: the card starts at the default access (Full
            // control when permitted, else View only) and mints its own code.
            if self.device_trust.pairing_open {
                log::info!("[device-trust] tunnel card takes over pairing; remounting the panel");
                self.device_trust_unmount_pairing();
            }
            self.device_trust.pairing_open = true;
            self.device_trust.pairing_from_card = true;
        }
        if !self.device_trust.pairing_open {
            return;
        }
        // A panel its owner no longer shows unmounts (React unmounts `ServerQrPanel`), so a
        // hidden panel never mints: the card went away, or Paired devices stopped offering
        // pairing (a policy downgrade to view-only on a web client).
        let shown = if self.device_trust.pairing_from_card {
            resolved.connect_card
        } else {
            self.device_trust_can_pair_from_section()
        };
        if !shown {
            log::info!("[device-trust] pairing panel hidden; unmounting it");
            self.device_trust_unmount_pairing();
            return;
        }
        let pairing = &self.device_trust.pairing;
        let unminted = match pairing.status {
            PairingStatus::Idle => true,
            PairingStatus::PolicyOff => self.device_trust.pairing_refused_under != Some(resolved),
            _ => false,
        };
        if unminted || pairing.effective_access != resolved.access {
            self.start_device_pairing();
        }
    }

    /// Whether Paired devices offers its own `Pair a device` toggle (React `canPairFromSection`).
    /// The desktop host always may once policy allows; a web client only when it is not a
    /// standalone server (whose Connect another device card pairs) and this device is an
    /// approved full-control device under an unrestricted policy.
    pub(crate) fn device_trust_can_pair_from_section(&self) -> bool {
        let resolved = self.device_trust_resolved();
        if !resolved.web {
            // The Tunnel address card pairs while remote access runs: one panel, one code.
            return resolved.pairing_allowed && !resolved.connect_card;
        }
        if !resolved.section_may_pair {
            return false;
        }
        let list = &self.device_trust.list;
        let current = list
            .current_device_id
            .as_deref()
            .and_then(|id| list.devices.iter().find(|d| d.id == id));
        match current {
            Some(d) => {
                d.approval == DeviceApproval::Approved
                    && !d.revoked
                    && d.access == DeviceAccess::FullControl
            }
            None => list.current_device_access == Some(DeviceAccess::FullControl),
        }
    }

    pub(crate) fn send_device_trust(&mut self, call_tag: DeviceTrustCall, build: impl FnOnce(client::CallId) -> Command) {
        let call = self.next_ws_call_id(Pending::DeviceTrust(call_tag));
        self.send(build(call));
    }

    /// Settings → Remote access opened: load the devices list once policy is resolved and
    /// permits it (never while unresolved), and open the Connect another device card.
    /// About mounts afresh (as React remounts it): a pairing left over from an earlier visit,
    /// failed or not, is dropped so the card mints a fresh code at the default access.
    pub(crate) fn device_trust_about_opened(&mut self) {
        self.device_trust_unmount_pairing();
        let list = &self.device_trust.list;
        if self.device_trust_resolved().list_allowed && !list.loading && !list.refreshing {
            self.refresh_devices();
        } else if self.device_trust_policy() == RemotePolicy::Unresolved {
            log::info!("[device-trust] deferring devices.list until remote policy resolves");
        }
        self.device_trust_reconcile_with(true);
    }

    /// Settings moved from About to another page: About's sections unmount (React hides them),
    /// so the pairing panel stops its expiry re-mint; returning to About mints afresh.
    pub(crate) fn device_trust_left_about(&mut self) {
        self.about.config_for_this_visit = false;
        self.device_trust_unmount_pairing();
        self.device_trust.revoke_target = None;
        self.close(REVOKE_CONFIRM);
        self.device_trust.forget_target = None;
        self.close(crate::device_trust_removed::FORGET_CONFIRM);
        self.dismiss_device_access_confirm();
    }

    /// Settings closed: stop background pairing regeneration and close revoke confirm.
    pub(crate) fn device_trust_close_settings(&mut self) {
        self.about.config_for_this_visit = false;
        self.device_trust_unmount_pairing();
        self.device_trust.revoke_target = None;
        self.close(REVOKE_CONFIRM);
        self.device_trust.forget_target = None;
        self.close(crate::device_trust_removed::FORGET_CONFIRM);
        self.dismiss_device_access_confirm();
    }

    /// The pairing panel unmounts (hidden, About reopened, Settings closed): its code, any
    /// refusal, and its access choice go, so the next panel starts at the default selection
    /// (React remounts `ServerQrPanel`: Full control when permitted, else View only).
    pub(crate) fn device_trust_unmount_pairing(&mut self) {
        self.device_trust.pairing_open = false;
        self.device_trust.pairing_from_card = false;
        self.device_trust.pairing.unmount();
        self.device_trust.pairing_refused_under = None;
        self.device_trust.qr = None;
        self.device_trust.copied_until = None;
    }

    /// Switch the pairing panel between View only and Full control. A fresh code mints only
    /// when the effective access changes: React re-runs `pairing.create` on an
    /// `effectiveAccess` change, so picking the option already in effect keeps the code and
    /// its expiry.
    pub(crate) fn set_device_pairing_access(&mut self, access: DeviceAccess) {
        let can_full = self.device_trust_can_full_control();
        let policy = self.device_trust_policy();
        let before = self.device_trust.pairing.resolve_access(can_full, policy);
        self.device_trust.pairing.requested_access = access;
        // React's access selector clears the "Copied" indicator on every pick, even the one
        // already in effect (`ServerQrPanel`'s `onValueChange`).
        self.device_trust.copied_until = None;
        let changed = self.device_trust.pairing.resolve_access(can_full, policy) != before;
        if !changed {
            return;
        }
        self.device_trust.qr = None;
        if self.device_trust.pairing_open {
            self.start_device_pairing();
        }
    }

    /// Mint a fresh single-use pairing URL via `pairing.create`.
    pub(crate) fn start_device_pairing(&mut self) {
        if self.device_trust_secure_context_required() {
            self.device_trust.pairing.reset();
            self.device_trust.qr = None;
            self.device_trust.copied_until = None;
            log::info!("[device-trust] pairing blocked: secure context required");
            return;
        }
        let policy = self.device_trust_policy();
        match policy {
            RemotePolicy::Off => {
                self.device_trust.pairing.set_policy_off();
                self.device_trust.qr = None;
                self.device_trust.copied_until = None;
                return;
            }
            RemotePolicy::Unresolved => {
                self.device_trust.pairing.reset();
                self.device_trust.qr = None;
                self.device_trust.copied_until = None;
                log::info!("[device-trust] pairing blocked: remote policy unresolved");
                return;
            }
            RemotePolicy::ViewOnly | RemotePolicy::Unrestricted => {}
        }
        let can_full = self.device_trust_can_full_control();
        let access = self
            .device_trust
            .pairing
            .resolve_access(can_full, policy);
        let generation = self.device_trust.pairing.begin_create(access);
        if self.device_trust.pairing.url.is_none() {
            self.device_trust.qr = None;
            self.device_trust.copied_until = None;
        }
        self.send_device_trust(DeviceTrustCall::PairingCreate { generation }, move |call| {
            pairing_create_command(call, access)
        });
    }

    /// Copy the active pairing URL to the clipboard directly inside the click gesture.
    pub(crate) fn copy_pairing_link(&mut self, tx: &mut Tx) {
        if !self.device_trust_policy().allows_device_trust()
            || self.device_trust.pairing.status != PairingStatus::Ready
            || self.device_trust.pairing.url_access != Some(self.device_trust.pairing.effective_access)
        {
            return;
        }
        let Some(url) = self.device_trust.pairing.url.clone() else {
            return;
        };
        tx.copy(url);
        self.device_trust.copied_until = Some(self.now + 1.5);
        self.toasts.push(self.now, ToastKind::Success, "Link copied", None);
        log::info!(
            "[device-trust] copied pairing link (access={:?})",
            self.device_trust.pairing.effective_access
        );
    }

    /// Fetch the paired devices list via `devices.list`.
    pub(crate) fn refresh_devices(&mut self) {
        match self.device_trust_policy() {
            RemotePolicy::Off => {
                self.device_trust.list.set_policy_off();
                return;
            }
            RemotePolicy::Unresolved => {
                return;
            }
            RemotePolicy::ViewOnly | RemotePolicy::Unrestricted => {}
        }
        let generation = self.device_trust.list.begin_load();
        self.send_device_trust(DeviceTrustCall::List { generation }, devices_list_command);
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
                edit.amend_text(cleaned);
            }
        }
    }

    /// Approve a pending device once a 6-digit comparison code is present.
    pub(crate) fn approve_device(&mut self, device_id: &str, access: DeviceAccess) {
        if !self.device_trust_policy().allows_device_trust() {
            return;
        }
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
        if !self.device_trust_policy().allows_device_trust() {
            return;
        }
        self.device_trust.list.begin_action(device_id);
        let id = device_id.to_owned();
        self.send_device_trust(DeviceTrustCall::Reject(id.clone()), move |call| {
            devices_reject_command(call, id)
        });
    }

    /// Stage an approved device for revoke confirmation — never sends `devices.revoke` directly.
    pub(crate) fn request_revoke_device(&mut self, device: DevicePublic) {
        if !self.device_trust_policy().allows_device_trust() {
            return;
        }
        self.device_trust.list.action_error = None;
        self.device_trust.revoke_target = Some(device);
        self.overlays.open(REVOKE_CONFIRM);
    }

    /// Dismiss the revoke confirmation dialog without revoking (ignored while in flight).
    pub(crate) fn cancel_revoke_device(&mut self) {
        if let Some(target) = &self.device_trust.revoke_target
            && self.device_trust.list.is_busy(&target.id)
        {
            return;
        }
        self.device_trust.revoke_target = None;
        self.close(REVOKE_CONFIRM);
    }

    /// Confirm revocation from the dialog and send `devices.revoke`.
    pub(crate) fn confirm_revoke_device(&mut self) {
        if !self.device_trust_policy().allows_device_trust() {
            self.device_trust.revoke_target = None;
            self.close(REVOKE_CONFIRM);
            return;
        }
        let Some(target) = self.device_trust.revoke_target.clone() else {
            self.close(REVOKE_CONFIRM);
            return;
        };
        self.revoke_device_now(target.id);
    }

    /// Send `devices.revoke` for `id` (the confirmed Remove, or a new-device notice's Revoke).
    /// False when the administrator policy refuses device management, so nothing went out.
    pub(crate) fn revoke_device_now(&mut self, id: String) -> bool {
        if !self.device_trust_policy().allows_device_trust() {
            return false;
        }
        self.device_trust.list.begin_action(&id);
        self.send_device_trust(DeviceTrustCall::Revoke(id.clone()), move |call| {
            devices_revoke_command(call, id)
        });
        true
    }

    /// Apply a reply to any of the six device-trust WS methods.
    pub(crate) fn device_trust_replied(
        &mut self,
        call: DeviceTrustCall,
        result: Result<Option<Value>, WsError>,
    ) {
        match call {
            DeviceTrustCall::PairingCreate { generation } => {
                match decode_pairing_create_reply(result) {
                    Ok(reply) => {
                        let wall_ms = self.device_trust_now_ms();
                        let url = reply.url.clone();
                        if self.device_trust.pairing.apply_reply(generation, reply, wall_ms, mono_ms(self.now)) {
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
                            self.device_trust.pairing_refused_under =
                                (self.device_trust.pairing.status == PairingStatus::PolicyOff)
                                    .then(|| self.device_trust_resolved());
                            log::warn!(
                                "[device-trust] pairing.create failed (code={})",
                                err.code
                            );
                        }
                    }
                }
            }
            DeviceTrustCall::List { generation } => {
                let approvers = result.as_ref().ok().and_then(Option::as_ref).map(model::crew_rules::approvers).unwrap_or_default();
                match decode_devices_list_reply(result) {
                    Ok(devices) => {
                        if self.device_trust.list.apply_list_ok(generation, devices) {
                            self.crew_approvers_listed(approvers);
                        }
                    }
                    Err(err) => {
                        if self.device_trust.list.apply_list_err(generation, Some(&err.code)) {
                            log::warn!("[device-trust] devices.list failed (code={})", err.code);
                        }
                    }
                }
            }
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
            DeviceTrustCall::SetAccess(id) => self.device_access_replied(&id, result),
            DeviceTrustCall::Allow { id, access } => self.device_allow_replied(&id, access, result),
            DeviceTrustCall::AllowFull(id) => self.device_allow_raised(&id, result),
            DeviceTrustCall::Restore(id) => self.device_restore_replied(&id, result),
            DeviceTrustCall::Forget(id) => self.device_forget_replied(&id, result),
            DeviceTrustCall::RequestChanges => self.device_changes_replied(result),
            DeviceTrustCall::Revoke(id) => match decode_devices_revoke_reply(result) {
                Ok(_) => {
                    log::info!("[device-trust] devices.revoke succeeded");
                    self.device_enrolled_revoke_replied(&id, true);
                    self.device_trust.list.apply_action_ok(&id);
                    if self
                        .device_trust
                        .revoke_target
                        .as_ref()
                        .is_some_and(|target| target.id == id)
                    {
                        self.device_trust.revoke_target = None;
                        self.close(REVOKE_CONFIRM);
                    }
                    self.refresh_devices();
                }
                Err(err) => {
                    log::warn!("[device-trust] devices.revoke failed (code={})", err.code);
                    self.device_enrolled_revoke_replied(&id, false);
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
            self.device_trust.list.current_device_access = Some(device.access);
        }
        self.device_trust.gate.clear_on_authenticated();
        self.device_changes_authenticated(reply);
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

    /// Inspect a `Status::Halted` refusal code for terminal device failures.
    ///
    /// - `HOST_KEY_CHANGED` -> explicit host-key-changed recovery gate.
    /// - `DEVICE_AUTH_UNAVAILABLE` -> explicit device-auth-unavailable recovery gate.
    /// - `Rejected` -> explicit rejected gate.
    /// - Any other terminal halt clears a stale `Waiting` gate so the underlying
    ///   token / re-pair recovery screen is never obscured.
    pub(crate) fn device_trust_status_halted(&mut self, code: &str) {
        if code == "HOST_KEY_CHANGED" {
            log::warn!("[device-trust] host key changed; showing recovery screen");
            self.device_trust.gate.enter_host_key_changed();
            if self.first_run.gate != Gate::Off {
                self.first_run.auth = AuthGate::Unauthorized;
            }
            return;
        }
        // A saved computer whose refused key is already gone: its offline screen offers Pair
        // again, which the unavailable screen's access token cannot do (#2983 review).
        let key_gone = code == crate::host_switcher::DEVICE_AUTH_UNAVAILABLE
            && self.host_switcher.active_host_id != model::remote_cache::LOCAL_HOST_ID
            && self.device_lacks_key(&self.host_switcher.active_host_id);
        if code == "DEVICE_AUTH_UNAVAILABLE" && !key_gone {
            log::warn!("[device-trust] device authentication unavailable; showing recovery screen");
            self.device_trust.gate.enter_auth_unavailable();
            if self.first_run.gate != Gate::Off {
                self.first_run.auth = AuthGate::Unauthorized;
            }
            return;
        }
        match device_refusal_kind(code) {
            Some(RefusalKind::Rejected) => {
                self.device_trust_rejected();
            }
            Some(RefusalKind::Revoked | RefusalKind::RePair) => {
                log::warn!("[device-trust] terminal device halt ({code}); clearing stale waiting gate");
                self.device_trust.gate.clear_waiting();
                if self.first_run.gate != Gate::Off
                    && matches!(self.first_run.auth, AuthGate::Ok | AuthGate::NetworkError)
                {
                    self.first_run.auth = AuthGate::Unauthorized;
                }
            }
            _ => {
                self.device_trust.gate.clear_waiting();
                if code.eq_ignore_ascii_case("unauthorized")
                    && self.first_run.gate != Gate::Off
                    && matches!(self.first_run.auth, AuthGate::Ok | AuthGate::NetworkError)
                {
                    self.first_run.auth = AuthGate::Unauthorized;
                }
            }
        }
    }

    /// Clear ONLY the mismatched host's saved trust record after a `HOST_KEY_CHANGED`
    /// halt and move to the access-token / re-pair gate.
    pub(crate) fn recover_from_host_key_changed(&mut self) {
        log::info!("[device-trust] clearing mismatched host trust and opening token/re-pair screen");
        self.send(Command::CancelPendingDevice);
        self.device_trust.gate = ThisDeviceGate::None;
        self.first_run.token_error = None;
        self.first_run.auth = AuthGate::Unauthorized;
    }

    /// Leave the `DEVICE_AUTH_UNAVAILABLE` recovery screen and open the access-token
    /// screen without touching credentials stored for other hosts.
    pub(crate) fn recover_from_auth_unavailable(&mut self) {
        log::info!("[device-trust] leaving auth-unavailable screen for token/re-pair entry");
        self.device_trust.gate = ThisDeviceGate::None;
        self.first_run.token_error = None;
        self.first_run.auth = AuthGate::Unauthorized;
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
        self.leave_unapproved();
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

    /// Apply live `device.paired`, `device.approved`, `device.revoked`, and `device.enrolled`
    /// events, and read the list again wherever it shows (React reloads it on every device
    /// event), so the Remote button, popover and setup see a device that asks at once.
    pub(crate) fn device_trust_event(&mut self, event: &WsEvent) {
        let Some(trust_event) = decode_device_trust_event(event) else {
            return;
        };
        match &trust_event {
            DeviceTrustEvent::Paired(ev) => self.device_trust.list.on_device_paired(ev),
            DeviceTrustEvent::Approved(ev) => self.device_trust.list.on_device_approved(ev),
            DeviceTrustEvent::Revoked(ev) => self.device_trust.list.on_device_revoked(ev),
            DeviceTrustEvent::Enrolled(ev) => self.device_enrolled(ev),
        }
        if self.remote_access_open() || self.remote_manages_devices() || self.crew_approval_settings_open() {
            self.refresh_devices();
        }
    }

    /// Advance the pairing expiry countdown and auto-regenerate on expiry, on the frame's
    /// monotonic clock `now` (seconds). Returns whether the view changed (the shown countdown
    /// second turned over, the Copied mark cleared, or an expired code started regenerating)
    /// and when to wake next: the next countdown turnover or the Copied mark's end.
    pub(crate) fn device_trust_tick(&mut self, now: f64, _tx: &mut Tx) -> (bool, Option<f64>) {
        let mut changed = false;
        if self.device_trust.copied_until.is_some_and(|until| now >= until) {
            self.device_trust.copied_until = None;
            changed = true;
        }
        let mut next_wake = self.device_trust.copied_until;
        // A New code request in flight does not pause the countdown (React's interval keeps
        // running): at expiry the old QR and link go and a fresh code is requested.
        if self.device_trust.pairing_open && self.device_trust.pairing.status == PairingStatus::Ready {
            let shown = self.device_trust.pairing.remaining_ms.div_ceil(1_000);
            if self.device_trust.pairing.tick(mono_ms(now)) {
                if self.remote_access_pairing_shown() {
                    log::info!("[device-trust] pairing code expired; regenerating");
                    self.start_device_pairing();
                } else {
                    // The sheet no longer shows the panel (e.g. the relay dropped under End-to-end
                    // encrypted only): an expired code is not replaced behind the conflict.
                    log::info!("[device-trust] pairing code expired while hidden; unmounting");
                    self.device_trust_unmount_pairing();
                    self.device_trust_reconcile();
                }
                changed = true;
            } else {
                let remaining = self.device_trust.pairing.remaining_ms;
                changed |= remaining.div_ceil(1_000) != shown;
                // Wake when the shown second next turns over (remaining crosses a whole second).
                let to_turnover = match remaining % 1_000 {
                    0 => 1_000,
                    part => part,
                };
                let tick_due = now + to_turnover as f64 / 1_000.0;
                next_wake = Some(next_wake.map_or(tick_due, |w| w.min(tick_due)));
            }
        }
        (changed, next_wake)
    }
}

/// The frame clock `now` (seconds, monotonic) in whole milliseconds.
fn mono_ms(now: f64) -> u64 {
    (now.max(0.0) * 1_000.0).round() as u64
}
