//! "Set up remote access" in two steps (React `SetupRemoteAccessDialog.tsx`, `setup-store.ts`):
//! sign in, where this computer's name is edited and it links itself under it (D14), then connect
//! your phone. A device that asks to join while the dialog is open is allowed there with Full
//! control or View only ([`State::allow_device`]), or denied. Esc or Not now cancels at any step;
//! finished steps stay done and cancelling never unlinks. Also the last first-run card's actions
//! ("Open Troupe from your phone", D15) and the `#setup=remote-access` landing that opens the flow
//! after first run.
//!
//! Rune's host is always `troupe-server`, which runs the Troupe Connect relay with every serve,
//! so step 2 has no "start remote access" call as the Tauri desktop has; it waits for the relay as
//! React does.
//!
//! Boundary logs record the action only, never tokens, codes or links.

use std::collections::BTreeSet;

use model::device_trust::{DeviceDisplayState, RemotePolicy, device_display_state};
use rune::{TextEdit, Tx};
use troupe_protocol::ws::{DeviceAccess, DevicePublic};

use crate::State;
use crate::first_run::Gate;
use crate::settings_troupe_connect_oauth_route::OAuthSignInRoute;

/// Overlay key of the dialog.
pub const KEY: &str = "remote-access-setup";
/// How often step 2 re-reads the device list (and the link status until the relay is up).
pub const DEVICE_POLL_SECS: f64 = 3.0;
/// A device first seen this long before step 2 opened still counts as new (clock skew).
const NEW_DEVICE_SKEW_MS: u64 = 5_000;
/// The fragment parameter first run adds to the landing URL (`#setup=remote-access`).
pub const FRAGMENT: &str = "setup=remote-access";
/// Set while a web GitHub sign-in started from the flow leaves the page.
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub const RESUME_KEY: &str = "troupe.remoteAccessSetup.resume";
/// The computer name typed in step 1 before that sign-in left, so the link uses it on return.
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub const RESUME_NAME_KEY: &str = "troupe.remoteAccessSetup.name";

/// The two steps: sign in, then connect your phone.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Step {
    #[default]
    SignIn,
    Open,
}

impl Step {
    #[must_use]
    pub const fn number(self) -> u8 {
        match self {
            Step::SignIn => 1,
            Step::Open => 2,
        }
    }

    const fn name(self) -> &'static str {
        match self {
            Step::SignIn => "sign-in",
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

/// What step 2 shows: the code while it waits, a device asking to join, or one that is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PhoneState<'a> {
    Waiting,
    Asking(&'a DevicePublic),
    Done(&'a DevicePublic),
}

/// The devices step 2 has already dealt with.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PhoneWatch {
    /// Wall-clock ms step 2 opened.
    pub since_ms: u64,
    /// Devices the host approved from this dialog: they show as done whenever they enrolled.
    pub allowed: Vec<String>,
    /// Devices Connect another device moved past.
    pub settled: Vec<String>,
}

#[derive(Default)]
pub struct SetupUi {
    pub open: bool,
    pub step: Step,
    pub sign_in_attempted: bool,
    pub link_attempted: bool,
    pub link_failed: bool,
    /// Step 1's "This computer's name"; linking saves it.
    pub name: TextEdit,
    /// The name last copied into [`SetupUi::name`] from the host, so a later one replaces it
    /// until the user types.
    name_synced: String,
    pub watch: PhoneWatch,
    /// The asking device and the access picked for it; another device starts on Full control.
    pub picked: Option<(String, DeviceAccess)>,
    /// When step 2 polls next (app clock).
    pub next_poll: f64,
    /// "I run my own server" is expanded.
    pub own_server: bool,
    /// Copy put the host link on the clipboard; the button reads as copied until then.
    pub copied_until: Option<f64>,
    /// The host link and its QR pixels, built once per link.
    pub qr: Option<(String, rune::Pixels)>,
    /// The device step 2 last logged, and whether it was asking.
    logged: Option<(String, bool)>,
    /// A Disconnect at the computer limit is out; linking retries once it lands.
    pending_disconnect: Option<String>,
    /// A first setup still has to let devices make changes, once no change to that is out.
    writes_pending: bool,
    /// This page load asked for the flow; it opens once the app is live.
    pub(crate) boot_intent: bool,
    /// The name typed before the web sign-in this page load resumes from.
    pub(crate) resume_name: Option<String>,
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

/// Step 2's state from the device list, never counting the device in use (`setupPhoneState`):
/// the first device asking to join, else the first one allowed here or that joined since step 2
/// opened, else waiting. A device whose Allow or Deny is still out stays asking, so Done waits
/// for its access. A denied device drops out.
#[must_use]
pub fn phone_state<'a>(devices: &'a [DevicePublic], watch: &PhoneWatch, current: Option<&str>, busy: &BTreeSet<String>) -> PhoneState<'a> {
    let mut eligible: Vec<&DevicePublic> =
        devices.iter().filter(|d| Some(d.id.as_str()) != current && !watch.settled.contains(&d.id)).collect();
    eligible.sort_by_key(|d| d.first_seen);
    if let Some(asking) = eligible.iter().find(|d| match device_display_state(d) {
        DeviceDisplayState::Pending => true,
        DeviceDisplayState::Approved => busy.contains(&d.id),
        _ => false,
    }) {
        return PhoneState::Asking(asking);
    }
    eligible
        .into_iter()
        .find(|d| {
            device_display_state(d) == DeviceDisplayState::Approved
                && (watch.allowed.contains(&d.id) || d.first_seen + NEW_DEVICE_SKEW_MS >= watch.since_ms)
        })
        .map_or(PhoneState::Waiting, PhoneState::Done)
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

/// Before a web sign-in leaves from the flow: reopen it on return, with the name typed, if any.
#[cfg_attr(not(target_arch = "wasm32"), allow(unused_variables))]
fn remember_resume(typed_name: Option<&str>) {
    #[cfg(target_arch = "wasm32")]
    if let Some(storage) = session_storage() {
        // Storage blocked: the user opens the flow again by hand.
        let _ = storage.set_item(RESUME_KEY, "1");
        if let Some(name) = typed_name {
            let _ = storage.set_item(RESUME_NAME_KEY, name);
        }
    }
}

fn forget_resume() {
    #[cfg(target_arch = "wasm32")]
    if let Some(storage) = session_storage() {
        let _ = storage.remove_item(RESUME_KEY);
        let _ = storage.remove_item(RESUME_NAME_KEY);
    }
}

/// A web sign-in that left from the flow: `Some`, with the name typed before it left, if any.
fn take_resume() -> Option<Option<String>> {
    #[cfg(target_arch = "wasm32")]
    if let Some(storage) = session_storage()
        && storage.get_item(RESUME_KEY).ok().flatten().as_deref() == Some("1")
    {
        let name = storage.get_item(RESUME_NAME_KEY).ok().flatten();
        let _ = storage.remove_item(RESUME_KEY);
        let _ = storage.remove_item(RESUME_NAME_KEY);
        return Some(name);
    }
    None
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
        let resumed = take_resume();
        if resumed.is_some() || wanted {
            log::info!("[remote-access-setup] this page load asked for the setup flow");
            self.remote_access_setup.boot_intent = true;
            self.remote_access_setup.resume_name = resumed.flatten();
        }
        cleaned
    }

    /// Open the flow, at `start` or where setup stands (`openRemoteAccessSetup`).
    pub(crate) fn remote_access_setup_open(&mut self, source: Source, start: Option<Step>) {
        let at = start.map(|step| format!(" at {}", step.name())).unwrap_or_default();
        log::info!("[remote-access-setup] setup flow opened from {}{at}", source.name());
        let m = &self.troupe_connect.model;
        let ready = m.session.is_some() && m.host_status.as_ref().is_some_and(|h| h.linked);
        let step = start.unwrap_or(if ready { Step::Open } else { Step::SignIn });
        let name = self.remote_access_name();
        // A name typed before a web sign-in left comes back with the flow.
        let typed = self.remote_access_setup.resume_name.take();
        let edit = TextEdit::new(typed.as_deref().unwrap_or(&name));
        self.remote_access_setup = SetupUi { open: true, step, name: edit, name_synced: name, ..SetupUi::default() };
        self.overlays.open(KEY);
        self.troupe_connect_refresh();
        if step == Step::Open {
            self.remote_access_setup_enter_open(false);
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

    /// Step 1's Sign in with GitHub (or Return in the name field). A web redirect comes back to the
    /// flow; the poll flow (native,
    /// and web pages Connect does not redirect to) keeps the flow open on "Signing in…".
    pub(crate) fn remote_access_setup_sign_in(&mut self) {
        self.remote_access_setup.sign_in_attempted = true;
        log::info!("[remote-access] sign-in started from the setup flow");
        if sign_in_leaves_page(
            cfg!(target_arch = "wasm32"),
            self.troupe_connect.model.meta.as_ref().is_some_and(|m| m.dev_auth_enabled),
            self.troupe_connect_oauth_route(),
        ) {
            let ui = &self.remote_access_setup;
            let typed = Some(ui.name.text.trim()).filter(|name| !name.is_empty() && ui.name.text != ui.name_synced);
            remember_resume(typed);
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

    /// Step 2 opens: devices that join from now count as new. A first setup (step 1 linked this
    /// computer) also lets devices make changes; reopened later, setup leaves that setting as the
    /// user left it.
    fn remote_access_setup_enter_open(&mut self, first_setup: bool) {
        let now_ms = self.device_trust_now_ms();
        let ui = &mut self.remote_access_setup;
        ui.step = Step::Open;
        ui.watch = PhoneWatch { since_ms: now_ms, ..PhoneWatch::default() };
        ui.next_poll = self.now;
        ui.logged = None;
        self.troupe_connect.full_control_error = None;
        if first_setup {
            self.remote_access_setup_prepare();
        }
    }

    /// A first setup lets devices make changes (each still asks and gets Full control or View
    /// only), so a device allowed with Full control has it. Also step 2's Try again after the
    /// host refused.
    pub(crate) fn remote_access_setup_prepare(&mut self) {
        self.troupe_connect.full_control_error = None;
        self.remote_access_setup.writes_pending = true;
        self.remote_access_setup_settle_writes();
    }

    /// Sends setup's change once no change to the setting is out, so one already on its way lands
    /// first and the setting read is the host's.
    fn remote_access_setup_settle_writes(&mut self) -> bool {
        if !self.remote_access_setup.writes_pending || self.troupe_connect.full_control_saving {
            return false;
        }
        self.remote_access_setup.writes_pending = false;
        if self.device_trust_policy() != RemotePolicy::Unrestricted
            || !self.full_control_changeable()
            || self.troupe_connect.notice_host_writes == Some(true)
        {
            return false;
        }
        log::info!("[remote-access-setup] setup lets devices make changes; each device gets its own access");
        self.troupe_connect_set_full_control(true);
        true
    }

    /// The relay is up: a phone can reach this computer, so step 2 shows the code.
    pub(crate) fn remote_access_setup_reachable(&self) -> bool {
        self.troupe_connect.model.host_status.as_ref().is_some_and(|h| h.linked && h.relay_connected)
    }

    /// What step 2 shows.
    pub(crate) fn remote_access_setup_phone(&self) -> PhoneState<'_> {
        let ui = &self.remote_access_setup;
        if !ui.open || ui.step != Step::Open {
            return PhoneState::Waiting;
        }
        let list = &self.device_trust.list;
        phone_state(&list.devices, &ui.watch, list.current_device_id.as_deref(), &list.busy_device_ids)
    }

    /// The access picked for the asking device: Full control until the user picks, View only
    /// under an administrator view-only policy.
    pub(crate) fn remote_access_setup_access(&self, device_id: &str) -> DeviceAccess {
        if self.device_trust_policy() == RemotePolicy::ViewOnly {
            return DeviceAccess::ViewOnly;
        }
        match &self.remote_access_setup.picked {
            Some((id, access)) if id == device_id => *access,
            _ => DeviceAccess::FullControl,
        }
    }

    pub(crate) fn remote_access_setup_pick(&mut self, device_id: &str, access: DeviceAccess) {
        self.remote_access_setup.picked = Some((device_id.to_owned(), access));
    }

    /// Allow (or Return in the code field): let the asking device in with the access picked.
    pub(crate) fn remote_access_setup_allow(&mut self) {
        let PhoneState::Asking(device) = self.remote_access_setup_phone() else { return };
        let id = device.id.clone();
        let access = self.remote_access_setup_access(&id);
        log::info!("[remote-access-setup] allowing the device that asked during setup (access={access:?})");
        self.allow_device(&id, access);
    }

    /// The host approved a device this client allowed: on step 2 it shows as done whenever it
    /// enrolled, even when raising it to Full control fails after.
    pub(crate) fn remote_access_setup_approved(&mut self, device_id: &str) {
        let ui = &mut self.remote_access_setup;
        if ui.open && ui.step == Step::Open && !ui.watch.allowed.iter().any(|id| id == device_id) {
            ui.watch.allowed.push(device_id.to_owned());
        }
    }

    /// Deny: the asking device is rejected, and step 2 waits for a phone again.
    pub(crate) fn remote_access_setup_deny(&mut self) {
        let PhoneState::Asking(device) = self.remote_access_setup_phone() else { return };
        let id = device.id.clone();
        log::info!("[remote-access-setup] denying the device that asked during setup");
        self.reject_device(&id);
    }

    /// Connect another device: back to the code, waiting for a device after this one. The cutoff
    /// stays: a phone that joined while this one showed is the next one.
    pub(crate) fn remote_access_setup_another(&mut self) {
        let PhoneState::Done(device) = self.remote_access_setup_phone() else { return };
        let id = device.id.clone();
        log::info!("[remote-access-setup] connecting another device from setup");
        self.remote_access_setup.watch.settled.push(id);
    }

    /// Step 2's Copy link: the host link on the clipboard.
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
    /// device list and the relay on step 2.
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
            Step::Open => {
                changed |= self.remote_access_setup_open_tick(now);
                let poll = self.remote_access_setup.next_poll;
                next = Some(next.map_or(poll, |n| n.min(poll)));
            }
        }
        (changed, next)
    }

    /// Step 1 is done once this computer is linked; once signed in, it links itself under the name
    /// typed there (D14). Until the user types, the name follows the host's.
    fn remote_access_setup_sign_in_tick(&mut self) -> bool {
        let host_name = self.remote_access_name();
        let ui = &mut self.remote_access_setup;
        let mut changed = false;
        if ui.name.text == ui.name_synced && host_name != ui.name_synced {
            ui.name = TextEdit::new(&host_name);
            ui.name_synced = host_name;
            changed = true;
        }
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
            return changed;
        }
        if signed_in && linked {
            log::info!("[remote-access-setup] this computer is linked; moving to Connect your phone");
            let first_setup = self.remote_access_setup.link_attempted;
            self.remote_access_setup_enter_open(first_setup);
            return true;
        }
        let ui = &mut self.remote_access_setup;
        if !signed_in || !has_status || linking || limit {
            return changed;
        }
        if !ui.link_attempted {
            ui.link_attempted = true;
            ui.link_failed = false;
            let typed = ui.name.text.trim();
            let name = if typed.is_empty() { self.remote_access_name() } else { typed.to_owned() };
            log::info!("[remote-access-setup] signed in; linking this computer automatically");
            // The link carries the computer's name, as the Remote access page's name field does.
            self.troupe_connect.name_edit = TextEdit::new(&name);
            self.troupe_connect_link();
            return true;
        }
        if !ui.link_failed {
            // The link reply came back without linking, and not at the limit.
            log::warn!("[remote-access-setup] linking this computer failed");
            ui.link_failed = true;
            return true;
        }
        changed
    }

    /// Step 2: build the code for the host link once the relay is up, poll every 3 s.
    fn remote_access_setup_open_tick(&mut self, now: f64) -> bool {
        let mut changed = self.remote_access_setup_settle_writes();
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
        let shown = match self.remote_access_setup_phone() {
            PhoneState::Waiting => None,
            PhoneState::Asking(d) => Some((d.id.clone(), true, d.access)),
            PhoneState::Done(d) => Some((d.id.clone(), false, d.access)),
        };
        let mark = shown.as_ref().map(|(id, asking, _)| (id.clone(), *asking));
        if mark != self.remote_access_setup.logged {
            match &shown {
                Some((_, true, _)) => log::info!("[remote-access-setup] a device asks to join during setup"),
                Some((_, false, access)) => log::info!("[remote-access-setup] a device is in during setup (access={access:?})"),
                None => {}
            }
            self.remote_access_setup.logged = mark;
            changed = true;
        }
        changed
    }
}
