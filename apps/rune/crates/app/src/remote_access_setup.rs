//! "Set up remote access" (#2840 spec section 3; React `SetupRemoteAccessDialog.tsx`,
//! `setup-store.ts`): sign in (this computer links itself, D14), choose a name and what devices
//! can do, then open it on a phone. Esc or Not now cancels at any step; finished steps stay done
//! and cancelling never unlinks. Also the last first-run card's actions ("Open Troupe from your
//! phone", D15) and the `#setup=remote-access` landing that opens the flow after first run.
//!
//! Rune's host is always `troupe-server`, which runs the Troupe Connect relay with every serve,
//! so step 2 has no "start remote access" call as the Tauri desktop has; step 3 waits for the
//! relay as React does.
//!
//! Boundary logs record the action only, never tokens, codes or links.

use model::device_trust::{DeviceDisplayState, RemotePolicy, device_display_state};
use rune::{TextEdit, Tx};
use serde_json::json;
use troupe_protocol::ws::{DeviceAccess, DevicePublic};

use crate::State;
use crate::first_run::Gate;
use crate::settings_troupe_connect_oauth_route::OAuthSignInRoute;

/// Overlay key of the dialog.
pub const KEY: &str = "remote-access-setup";
/// How often step 3 re-reads the device list (and the link status until the relay is up).
pub const DEVICE_POLL_SECS: f64 = 3.0;
/// A device first seen this long before step 3 opened still counts as new (clock skew).
const NEW_DEVICE_SKEW_MS: u64 = 5_000;
/// The fragment parameter first run adds to the landing URL (`#setup=remote-access`).
pub const FRAGMENT: &str = "setup=remote-access";
/// Set while a web GitHub sign-in started from the flow leaves the page.
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub const RESUME_KEY: &str = "troupe.remoteAccessSetup.resume";

/// The three steps (spec section 3.2).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Step {
    #[default]
    SignIn,
    Access,
    Open,
}

impl Step {
    #[must_use]
    pub const fn number(self) -> u8 {
        match self {
            Step::SignIn => 1,
            Step::Access => 2,
            Step::Open => 3,
        }
    }

    const fn name(self) -> &'static str {
        match self {
            Step::SignIn => "sign-in",
            Step::Access => "access",
            Step::Open => "open",
        }
    }
}

/// Where the flow was started from, for the boundary log.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    StatusCard,
    /// The desktop tool strip's Remote access popover (React `openRemoteAccessSetup('popover')`).
    Popover,
    Resume,
}

impl Source {
    const fn name(self) -> &'static str {
        match self {
            Source::StatusCard => "status-card",
            Source::Popover => "popover",
            Source::Resume => "resume",
        }
    }
}

/// Step 2's two option cards.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Choice {
    #[default]
    Changes,
    View,
}

/// What step 1 shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SignInPhase {
    Idle,
    SigningIn,
    Linking,
    Limit,
    Error,
    LinkError,
}

/// Step 2's save waiting on the host.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Saving {
    Rename,
    Writes,
}

#[derive(Default)]
pub struct SetupUi {
    pub open: bool,
    pub step: Step,
    pub sign_in_attempted: bool,
    pub link_attempted: bool,
    pub link_failed: bool,
    /// Step 2's Computer name.
    pub name: TextEdit,
    pub choice: Choice,
    pub saving: Option<Saving>,
    pub save_error: Option<String>,
    /// The device whose approval row was answered Not now.
    pub dismissed_approval: Option<String>,
    /// Wall-clock ms step 3 opened at: devices first seen after it count as joined.
    pub opened_at_ms: u64,
    /// When step 3 polls next (app clock).
    pub next_poll: f64,
    /// "I run my own Troupe Connect server" is expanded.
    pub own_server: bool,
    /// Copy put the host link on the clipboard; the button reads as copied until then.
    pub copied_until: Option<f64>,
    /// The host link and its QR pixels, built once per link.
    pub qr: Option<(String, rune::Pixels)>,
    joined_logged: Option<String>,
    /// A Disconnect at the computer limit is out; linking retries once it lands.
    pending_disconnect: Option<String>,
    /// This page load asked for the flow; it opens once the app is live.
    pub(crate) boot_intent: bool,
}

/// `#setup=remote-access` taken out of a launch hash: whether it was there, and the rest
/// (`""` or `#…`).
#[must_use]
pub fn take_setup_fragment(hash: &str) -> (bool, String) {
    let body = hash.strip_prefix('#').unwrap_or(hash);
    if body.is_empty() {
        return (false, hash.to_owned());
    }
    let mut found = false;
    let rest: Vec<&str> = body
        .split('&')
        .filter(|part| {
            let ours = *part == FRAGMENT;
            found |= ours;
            !ours
        })
        .collect();
    if !found {
        return (false, hash.to_owned());
    }
    let rest = rest.join("&");
    (true, if rest.is_empty() { String::new() } else { format!("#{rest}") })
}

/// First run's landing URL, with `#setup=remote-access` when its last card said Set up
/// (`restartLandingUrl`).
#[must_use]
pub fn landing_url(url: String, open_setup: bool) -> String {
    if !open_setup {
        return url;
    }
    if url.contains('#') { format!("{url}&{FRAGMENT}") } else { format!("{url}#{FRAGMENT}") }
}

/// A device waiting for this computer: a pending pairing, or a request to make changes.
#[must_use]
pub fn asks_for_approval(device: &DevicePublic) -> bool {
    let state = device_display_state(device);
    state == DeviceDisplayState::Pending || (state == DeviceDisplayState::Approved && device.changes_requested)
}

/// The device step 3 shows, other than the one in use: one that waits for approval, whenever it
/// enrolled (an earlier phone can ask to make changes while setup is open), else the first one
/// that joined after `since_ms` (`newestJoinedDevice`).
#[must_use]
pub fn newest_joined_device<'a>(devices: &'a [DevicePublic], since_ms: u64, current: Option<&str>) -> Option<&'a DevicePublic> {
    let eligible: Vec<&DevicePublic> = devices
        .iter()
        .filter(|d| !d.revoked && device_display_state(d) != DeviceDisplayState::Rejected && Some(d.id.as_str()) != current)
        .collect();
    let asking: Vec<&DevicePublic> = eligible.iter().copied().filter(|d| asks_for_approval(d)).collect();
    let pool = if asking.is_empty() {
        eligible.into_iter().filter(|d| d.first_seen + NEW_DEVICE_SKEW_MS >= since_ms).collect()
    } else {
        asking
    };
    pool.into_iter().min_by_key(|d| d.first_seen)
}

#[cfg(target_arch = "wasm32")]
fn session_storage() -> Option<web_sys::Storage> {
    web_sys::window()?.session_storage().ok().flatten()
}

/// Whether a sign-in started from the flow leaves this page (a web redirect), so the flow is
/// remembered to reopen on return. A dev login and the poll flow stay on the page.
pub(crate) fn sign_in_leaves_page(is_web: bool, dev_auth: bool, route: OAuthSignInRoute) -> bool {
    is_web && !dev_auth && route == OAuthSignInRoute::Redirect
}

fn remember_resume() {
    #[cfg(target_arch = "wasm32")]
    if let Some(storage) = session_storage() {
        // Storage blocked: the user opens the flow again by hand.
        let _ = storage.set_item(RESUME_KEY, "1");
    }
}

fn forget_resume() {
    #[cfg(target_arch = "wasm32")]
    if let Some(storage) = session_storage() {
        let _ = storage.remove_item(RESUME_KEY);
    }
}

fn take_resume() -> bool {
    #[cfg(target_arch = "wasm32")]
    if let Some(storage) = session_storage()
        && storage.get_item(RESUME_KEY).ok().flatten().as_deref() == Some("1")
    {
        let _ = storage.remove_item(RESUME_KEY);
        return true;
    }
    false
}

#[cfg(target_arch = "wasm32")]
fn strip_browser_hash(cleaned: &str) {
    let Some(window) = web_sys::window() else { return };
    let Ok(history) = window.history() else { return };
    let path = window.location().pathname().unwrap_or_else(|_| "/".into());
    let search = window.location().search().unwrap_or_default();
    let _ = history.replace_state_with_url(&wasm_bindgen::JsValue::NULL, "", Some(&format!("{path}{search}{cleaned}")));
}

impl State {
    /// The launch hash asked for the flow (first run's landing), or a web sign-in left from it:
    /// open it once the app is live. Returns the hash without `setup=remote-access`, so the
    /// router still reads a `#token=` landing.
    pub(crate) fn remote_access_setup_boot(&mut self, hash: &str) -> String {
        let (wanted, cleaned) = take_setup_fragment(hash);
        #[cfg(target_arch = "wasm32")]
        if wanted {
            strip_browser_hash(&cleaned);
        }
        if take_resume() || wanted {
            log::info!("[remote-access-setup] this page load asked for the setup flow");
            self.remote_access_setup.boot_intent = true;
        }
        cleaned
    }

    /// Open the flow, at `start` or where setup stands (`openRemoteAccessSetup`).
    pub(crate) fn remote_access_setup_open(&mut self, source: Source, start: Option<Step>) {
        let at = start.map(|step| format!(" at {}", step.name())).unwrap_or_default();
        log::info!("[remote-access-setup] setup flow opened from {}{at}", source.name());
        let m = &self.troupe_connect.model;
        let ready = m.session.is_some() && m.host_status.as_ref().is_some_and(|h| h.linked);
        let step = start.unwrap_or(if ready { Step::Access } else { Step::SignIn });
        self.remote_access_setup = SetupUi {
            open: true,
            step,
            name: TextEdit::new(&self.remote_access_name()),
            choice: if self.device_trust_policy() == RemotePolicy::ViewOnly { Choice::View } else { Choice::Changes },
            ..SetupUi::default()
        };
        self.overlays.open(KEY);
        self.troupe_connect_refresh();
        if step == Step::Open {
            self.remote_access_setup_enter_open();
        }
    }

    /// Esc, Not now, the ✕, I'll do this later or Done. A sign-in still out is cancelled; what
    /// setup finished stays.
    pub(crate) fn remote_access_setup_close(&mut self) {
        if !self.remote_access_setup.open {
            return;
        }
        log::info!("[remote-access-setup] setup flow closed at step {}", self.remote_access_setup.step.number());
        if self.remote_access_setup_sign_in_phase() == SignInPhase::SigningIn {
            self.remote_access_cancel_sign_in();
        }
        forget_resume();
        self.remote_access_setup = SetupUi::default();
        self.close(KEY);
    }

    /// The account is at its computer limit and this computer isn't linked.
    pub(crate) fn remote_access_setup_sign_in_phase(&self) -> SignInPhase {
        let m = &self.troupe_connect.model;
        let ui = &self.remote_access_setup;
        let signed_in = m.session.is_some();
        if m.linking_host {
            SignInPhase::Linking
        } else if self.remote_access_limit().is_some() || ui.pending_disconnect.is_some() {
            // A Disconnect clears the quota error as it goes out; the list stays until it lands.
            SignInPhase::Limit
        } else if ui.link_failed {
            SignInPhase::LinkError
        } else if ui.sign_in_attempted && !signed_in && (m.loading || self.troupe_connect.oauth_poll.is_some()) {
            SignInPhase::SigningIn
        } else if ui.sign_in_attempted && !signed_in && m.error.is_some() {
            SignInPhase::Error
        } else {
            SignInPhase::Idle
        }
    }

    /// Step 1's Sign in with GitHub. A web redirect comes back to the flow; the poll flow (native,
    /// and web pages Connect does not redirect to) keeps the flow open on "Signing in…".
    pub(crate) fn remote_access_setup_sign_in(&mut self) {
        self.remote_access_setup.sign_in_attempted = true;
        log::info!("[remote-access] sign-in started from the setup flow");
        if sign_in_leaves_page(
            cfg!(target_arch = "wasm32"),
            self.troupe_connect.model.meta.as_ref().is_some_and(|m| m.dev_auth_enabled),
            self.troupe_connect_oauth_route(),
        ) {
            remember_resume();
        }
        self.troupe_connect_sign_in_oauth();
    }

    pub(crate) fn remote_access_setup_cancel_sign_in(&mut self) {
        self.remote_access_setup.sign_in_attempted = false;
        self.remote_access_cancel_sign_in();
    }

    /// Couldn't link: Try again links once more.
    pub(crate) fn remote_access_setup_retry_link(&mut self) {
        self.remote_access_setup.link_failed = false;
        self.remote_access_setup.link_attempted = false;
    }

    /// At the computer limit: disconnect one of the account's other computers, then link.
    pub(crate) fn remote_access_setup_disconnect(&mut self, host_id: &str) {
        log::info!("[remote-access-setup] disconnecting a computer to make room for this one");
        self.troupe_connect_remove_fleet_host(host_id);
        self.remote_access_setup.pending_disconnect = Some(host_id.to_owned());
    }

    /// Step 2's Continue: rename if the name changed, then set Let my devices make changes when
    /// the host's value differs, then step 3.
    pub(crate) fn remote_access_setup_continue(&mut self) {
        if self.remote_access_setup.saving.is_some() {
            return;
        }
        let next = self.remote_access_setup.name.text.trim().to_owned();
        if next.is_empty() {
            return;
        }
        self.remote_access_setup.save_error = None;
        self.troupe_connect.full_control_error = None;
        if next != self.remote_access_name() {
            log::info!("[remote-access-setup] renaming this computer from the setup flow");
            self.remote_access_setup.saving = Some(Saving::Rename);
            self.troupe_connect_update_settings(json!({ "displayName": next }));
            return;
        }
        self.remote_access_setup_after_rename();
    }

    fn remote_access_setup_after_rename(&mut self) {
        let want = self.remote_access_setup.choice == Choice::Changes;
        if self.device_trust_policy() == RemotePolicy::Unrestricted
            && self.full_control_changeable()
            && self.troupe_connect.notice_host_writes != Some(want)
        {
            log::info!("[remote-access-setup] setup sets Let my devices make changes -> {want}");
            self.troupe_connect_set_full_control(want);
            if self.troupe_connect.full_control_saving {
                self.remote_access_setup.saving = Some(Saving::Writes);
            }
            // A change already out keeps this step; Continue again once it lands.
            return;
        }
        self.remote_access_setup_enter_open();
    }

    /// `/connect/settings` answered. A failed rename keeps step 2 with the store's error.
    pub(crate) fn remote_access_setup_renamed(&mut self, ok: bool) {
        if self.remote_access_setup.saving != Some(Saving::Rename) {
            return;
        }
        self.remote_access_setup.saving = None;
        if !ok {
            log::warn!("[remote-access-setup] renaming this computer from the setup flow failed");
            self.remote_access_setup.save_error = self.troupe_connect.model.error.clone();
            return;
        }
        self.remote_access_setup_after_rename();
    }

    /// `/server/remote-writes` answered. A failure keeps step 2 with the error under the cards.
    pub(crate) fn remote_access_setup_writes_saved(&mut self, ok: bool) {
        if self.remote_access_setup.saving != Some(Saving::Writes) {
            return;
        }
        self.remote_access_setup.saving = None;
        if ok {
            self.remote_access_setup_enter_open();
        }
    }

    fn remote_access_setup_enter_open(&mut self) {
        let now_ms = self.device_trust_now_ms();
        let ui = &mut self.remote_access_setup;
        ui.step = Step::Open;
        ui.opened_at_ms = now_ms;
        ui.next_poll = self.now;
        ui.joined_logged = None;
    }

    /// The relay is up: a phone can reach this computer, so step 3 shows the code.
    pub(crate) fn remote_access_setup_reachable(&self) -> bool {
        self.troupe_connect.model.host_status.as_ref().is_some_and(|h| h.linked && h.relay_connected)
    }

    /// The device step 3 shows.
    pub(crate) fn remote_access_setup_joined(&self) -> Option<&DevicePublic> {
        let ui = &self.remote_access_setup;
        if !ui.open || ui.step != Step::Open {
            return None;
        }
        let list = &self.device_trust.list;
        newest_joined_device(&list.devices, ui.opened_at_ms, list.current_device_id.as_deref())
    }

    /// The approval row follows the joined line: a paired device waits, or (with Make changes)
    /// the device asks to make changes.
    pub(crate) fn remote_access_setup_needs_approval(&self, device: &DevicePublic) -> bool {
        let ui = &self.remote_access_setup;
        ui.dismissed_approval.as_deref() != Some(device.id.as_str())
            && (device_display_state(device) == DeviceDisplayState::Pending
                || (ui.choice == Choice::Changes && asks_for_approval(device)))
    }

    /// Approve: full control for a change request, else the access the device paired with.
    pub(crate) fn remote_access_setup_approve(&mut self) {
        let Some(joined) = self.remote_access_setup_joined().cloned() else { return };
        let access = if device_display_state(&joined) == DeviceDisplayState::Approved { DeviceAccess::FullControl } else { joined.access };
        log::info!("[remote-access-setup] approving the device that joined during setup (access={access:?})");
        self.approve_device(&joined.id, access);
    }

    pub(crate) fn remote_access_setup_dismiss_approval(&mut self) {
        self.remote_access_setup.dismissed_approval = self.remote_access_setup_joined().map(|d| d.id.clone());
    }

    /// Step 3's Copy: the host link on the clipboard.
    pub(crate) fn remote_access_setup_copy_link(&mut self, tx: &mut Tx) {
        let Some(url) = self.remote_access_host_link() else { return };
        tx.copy(url);
        self.remote_access_setup.copied_until = Some(self.now + crate::settings_remote_access::PULSE_SECS);
        log::info!("[remote-access-setup] copied the host link");
    }

    /// The last first-run card's Set up or Not now: apply, devices making changes only after
    /// Set up (each new device is still approved once), and land on the flow after Set up.
    pub(crate) fn first_run_finish(&mut self, set_up: bool) {
        if self.first_run.wizard.answers.is_none() || self.first_run.wizard.submitting {
            return;
        }
        log::info!("[first-run] first run: Open Troupe from your phone -> {}", if set_up { "Set up" } else { "Not now" });
        self.first_run.wizard.open_remote_setup = set_up;
        self.first_run_apply(set_up);
    }

    /// Each poll: open a flow this page load asked for, follow sign-in and linking, and poll the
    /// device list and the relay on step 3.
    pub(crate) fn remote_access_setup_tick(&mut self, now: f64) -> (bool, Option<f64>) {
        let mut changed = false;
        if self.remote_access_setup.boot_intent
            && self.session.status == client::link::Status::Live
            && matches!(self.first_run.gate, Gate::Off | Gate::Ok)
        {
            self.remote_access_setup.boot_intent = false;
            self.remote_access_setup_open(Source::Resume, None);
            changed = true;
        }
        if !self.remote_access_setup.open {
            return (changed, None);
        }
        if !self.overlays.is_open(KEY) {
            // The overlay stack closed it (Escape, a back press).
            self.remote_access_setup_close();
            return (true, None);
        }
        let mut next: Option<f64> = None;
        if let Some(until) = self.remote_access_setup.copied_until {
            if until <= now {
                self.remote_access_setup.copied_until = None;
                changed = true;
            } else {
                next = Some(until);
            }
        }
        match self.remote_access_setup.step {
            Step::SignIn => changed |= self.remote_access_setup_sign_in_tick(),
            Step::Access => {}
            Step::Open => {
                changed |= self.remote_access_setup_open_tick(now);
                let poll = self.remote_access_setup.next_poll;
                next = Some(next.map_or(poll, |n| n.min(poll)));
            }
        }
        (changed, next)
    }

    /// Step 1 is done once this computer is linked; once signed in, it links itself (D14).
    fn remote_access_setup_sign_in_tick(&mut self) -> bool {
        let m = &self.troupe_connect.model;
        let signed_in = m.session.is_some();
        let linked = m.host_status.as_ref().is_some_and(|h| h.linked);
        let has_status = m.host_status.is_some();
        let linking = m.linking_host;
        let limit = self.remote_access_limit().is_some();
        if let Some(id) = self.remote_access_setup.pending_disconnect.clone()
            && !self.troupe_connect.removing_hosts.contains(&id)
        {
            self.remote_access_setup.pending_disconnect = None;
            self.troupe_connect.model.clear_error();
            self.remote_access_setup.link_attempted = false;
            return true;
        }
        if self.remote_access_setup.pending_disconnect.is_some() {
            // The removal is still out: link once it lands.
            return false;
        }
        if signed_in && linked {
            log::info!("[remote-access-setup] this computer is linked; moving to name and access");
            let name = TextEdit::new(&self.remote_access_name());
            self.remote_access_setup.step = Step::Access;
            self.remote_access_setup.name = name;
            return true;
        }
        let ui = &mut self.remote_access_setup;
        if !signed_in || !has_status || linking || limit {
            return false;
        }
        if !ui.link_attempted {
            ui.link_attempted = true;
            ui.link_failed = false;
            log::info!("[remote-access-setup] signed in; linking this computer automatically");
            self.troupe_connect_link();
            return true;
        }
        if !ui.link_failed {
            // The link reply came back without linking, and not at the limit.
            log::warn!("[remote-access-setup] linking this computer failed");
            ui.link_failed = true;
            return true;
        }
        false
    }

    /// Step 3: build the code for the host link once the relay is up, poll every 3 s.
    fn remote_access_setup_open_tick(&mut self, now: f64) -> bool {
        let mut changed = false;
        let reachable = self.remote_access_setup_reachable();
        if let Some(url) = self.remote_access_host_link().filter(|_| reachable)
            && self.remote_access_setup.qr.as_ref().is_none_or(|(built, _)| *built != url)
        {
            self.remote_access_setup.qr = crate::device_trust::build_qr_pixels(&url).map(|pixels| (url, pixels));
            changed = true;
        }
        if now >= self.remote_access_setup.next_poll {
            self.remote_access_setup.next_poll = now + DEVICE_POLL_SECS;
            let list = &self.device_trust.list;
            if self.device_trust_resolved().list_allowed && !list.loading && !list.refreshing {
                self.refresh_devices();
            }
            if !reachable && self.troupe_connect.oauth_poll.is_none() {
                self.troupe_connect_refresh();
            }
            changed = true;
        }
        if let Some((id, access)) = self.remote_access_setup_joined().map(|d| (d.id.clone(), d.access))
            && self.remote_access_setup.joined_logged.as_deref() != Some(id.as_str())
        {
            log::info!("[remote-access-setup] a device joined during setup (access={access:?})");
            self.remote_access_setup.joined_logged = Some(id);
            changed = true;
        }
        changed
    }
}
