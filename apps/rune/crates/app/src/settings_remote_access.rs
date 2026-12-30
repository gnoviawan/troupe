//! Settings → App → Remote access (#2840, spec N1; React `RemoteAccessSettings.tsx`): the
//! page that replaced Troupe Connect and took Tunnel address, Pair a device and Paired devices
//! out of About. This module holds the page's own state (the Add a device sheet, the conflict
//! "Change" focus pulse, the 30 s refresh) and the actions its views call; the account, link,
//! tunnel and device-trust logic stay in `settings_troupe_connect`, `settings_tunnel` and
//! `device_trust`.
//!
//! Boundary logs record the action only, never tokens, codes or URLs with credentials.

use model::device_groups::{DeviceGroups, group_devices};
use model::remote_access::{self, StatusInput};
use rune::{TextEdit, Tx};
use serde_json::json;

use crate::State;

pub const PAGE: &str = remote_access::PAGE;
/// The Advanced disclosure (collapsed by default).
pub const ADVANCED: &str = remote_access::anchor::ADVANCED;
/// Overlay key of the Add a device sheet.
pub const ADD_DEVICE: &str = "remote-access-add-device-sheet";
/// Overlay key of the Add a computer dialog (Your computers' last row).
pub const ADD_COMPUTER: &str = "remote-access-add-computer";
/// Overlay key of Devices → stale row → Remove all's confirmation.
pub const STALE_CONFIRM: &str = "remote-access-stale-confirm";
/// The rows a "Change" link may point at that live in the collapsed Advanced disclosure.
const IN_ADVANCED: &[&str] = &[
    remote_access::anchor::SERVER_URL,
    remote_access::anchor::WORKSPACE_FOLDER,
    remote_access::anchor::DEVICE_WRITES,
    remote_access::anchor::E2EE_ONLY,
    remote_access::anchor::WEB_ADDRESS,
    remote_access::anchor::LAN,
];
/// The hosted Troupe web app (React `DEFAULT_APP_URL`).
const DEFAULT_APP_URL: &str = "https://app.usetroupe.dev";
/// Why Pair without GitHub waits on a web client whose server settings did not load; the sheet
/// offers Try again (React's `ServerQrPanel` cannot mount without them either).
pub(crate) const SERVER_CONFIG_FAILED: &str = "Could not load the server settings.";
/// The page reads its sources again this often while it is open (D13: no Refresh button).
pub const REFRESH_SECS: f64 = 30.0;
/// How long a "Change" link's neutral ring stays on the control it focused.
pub const PULSE_SECS: f64 = 1.5;

/// The Add a device sheet's two ways in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AddChoice {
    /// Sign in with GitHub on the device (recommended).
    Github,
    /// Pair without GitHub: the existing single-use pairing QR.
    Pair,
}

#[derive(Default)]
pub struct RemoteAccessUi {
    /// The Add a device sheet is open; `Some(choice)` once a way in is picked.
    pub sheet_open: bool,
    pub choice: Option<AddChoice>,
    /// The control a "Change" link focused and rings, until the given app clock time.
    pub pulse: Option<(&'static str, f64)>,
    /// A scroll and focus the next tick performs (`Change`, status card links).
    pub(crate) focus: Option<&'static str>,
    /// When the open page reads its sources again.
    pub next_refresh: f64,
    /// The device row whose `…` menu is open.
    pub device_menu: Option<String>,
    /// The computer row whose `…` menu is open.
    pub computer_menu: Option<String>,
    /// The sheet's Copy put the host link (`app.usetroupe.dev/c/{hostId}`) on the clipboard;
    /// the button reads as copied until then.
    pub copied_until: Option<f64>,
    /// The Sign in with GitHub QR: the link it encodes and its pixels, built once per link.
    pub github_qr: Option<(String, rune::Pixels)>,
    /// "Require approval for new devices" and the new-device notices.
    pub approval: crate::settings_remote_access_approval::DeviceApprovalUi,
    /// Devices → "{n} devices not seen in 30 days" was opened with Show, for this visit.
    pub stale_shown: bool,
    /// This computer's name is an input (Your computers → `…` → Rename).
    pub renaming: bool,
    /// The Add a computer dialog is open from this page and shows the shared steps.
    pub add_computer_open: bool,
    /// Devices → old access link → Rotate token.
    pub rotation: crate::settings_lan::TokenRotationUi,
}

impl State {
    /// Settings is open on Remote access.
    pub(crate) fn remote_access_open(&self) -> bool {
        self.overlays.is_open(crate::settings_view::APP) && self.settings_ui.page == Some(PAGE)
    }

    /// The page opened (or the window opened on it): read the account and link state, the
    /// tunnel, the server config the web pairing needs, and the device list.
    pub(crate) fn remote_access_opened(&mut self) {
        log::info!("[remote-access] page opened");
        self.troupe_connect_opened();
        self.load_tunnel();
        self.server_config_opened();
        self.device_approval_load();
        self.device_trust_about_opened();
        self.remote_access.next_refresh = self.now + REFRESH_SECS;
    }

    /// Settings moved off Remote access, or closed: the sheet and its pairing code go, and the
    /// rows Show and History opened fold again.
    pub(crate) fn remote_access_left(&mut self) {
        self.remote_access_close_sheet();
        self.remote_access_add_computer_close();
        self.remote_access_rename_cancel();
        self.remote_access.pulse = None;
        self.remote_access.focus = None;
        self.remote_access.device_menu = None;
        self.remote_access.computer_menu = None;
        self.remote_access.stale_shown = false;
        self.close(STALE_CONFIRM);
        self.device_trust.removed_open = false;
        self.device_trust_left_about();
    }

    /// Each poll: the 30 s refresh while open, a pending scroll and focus, the pulse's end.
    pub(crate) fn remote_access_tick(&mut self, now: f64, tx: &mut Tx) -> (bool, Option<f64>) {
        let mut changed = false;
        let mut next = Vec::new();
        if let Some(key) = self.remote_access.focus.take() {
            tx.scroll_into_view_in(crate::settings_search::PAGE_SCROLL, key);
            tx.focus(key, false);
            changed = true;
        }
        if let Some((_, until)) = self.remote_access.pulse {
            if until <= now {
                self.remote_access.pulse = None;
                changed = true;
            } else {
                next.push(until);
            }
        }
        if let Some(until) = self.remote_access.copied_until {
            if until <= now {
                self.remote_access.copied_until = None;
                changed = true;
            } else {
                next.push(until);
            }
        }
        // Escape or Back closed the Add a computer dialog without its own close: stop watching.
        if self.remote_access.add_computer_open && !self.overlays.is_open(ADD_COMPUTER) {
            self.remote_access_add_computer_close();
            changed = true;
        }
        let (setup_changed, setup_next) = self.remote_access_setup_tick(now);
        changed |= setup_changed;
        next.extend(setup_next);
        // The open host picker's 30 s fleet read (its words come from the same vocabulary).
        next.extend(self.host_switcher_fleet_tick(now));
        if self.remote_access_open() {
            if now >= self.remote_access.next_refresh {
                self.remote_access_refresh();
                changed = true;
            }
            next.push(self.remote_access.next_refresh);
        }
        (changed, next.into_iter().reduce(f64::min))
    }

    /// The 30 s refresh: account, link and fleet, and the device list (the tunnel polls on its
    /// own 3 s clock while the page is open).
    pub(crate) fn remote_access_refresh(&mut self) {
        self.remote_access.next_refresh = self.now + REFRESH_SECS;
        if self.troupe_connect.oauth_poll.is_none() {
            self.troupe_connect_refresh();
        }
        self.device_approval_load();
        let list = &self.device_trust.list;
        if self.device_trust_resolved().list_allowed && !list.loading && !list.refreshing {
            self.refresh_devices();
        }
    }

    /// A "Change" link or a status card link: scroll to `key`, focus it, and ring it for 1.5 s.
    pub(crate) fn remote_access_focus(&mut self, key: &'static str) {
        log::info!("[remote-access] focus {key}");
        if IN_ADVANCED.contains(&key) && !self.settings_ui.open.contains(&ADVANCED) {
            self.settings_ui.open.push(ADVANCED);
        }
        self.remote_access.pulse = Some((key, self.now + PULSE_SECS));
        self.remote_access.focus = Some(key);
    }

    /// Whether `key` carries the "Change" ring now.
    pub(crate) fn remote_access_pulsing(&self, key: &str) -> bool {
        self.remote_access.pulse.is_some_and(|(k, until)| k == key && until > self.now)
    }

    /// The device list in Devices' groups, as of now.
    pub(crate) fn remote_access_device_groups(&self) -> DeviceGroups {
        let list = &self.device_trust.list;
        group_devices(&list.sorted_devices(), self.device_trust_now_ms(), list.current_device_id.as_deref())
    }

    /// Devices → stale row → Show: the stale devices list under it for this visit.
    pub(crate) fn remote_access_show_stale(&mut self) {
        log::info!("[remote-access] showing devices not seen in 30 days");
        self.remote_access.stale_shown = true;
    }

    /// Devices → stale row → Remove all: ask first (React `ConfirmDialog`, danger).
    pub(crate) fn remote_access_remove_stale(&mut self) {
        if !self.remote_access_device_groups().stale.is_empty() {
            self.overlays.open(STALE_CONFIRM);
        }
    }

    /// The confirmation's Cancel (or Escape): nothing is removed.
    pub(crate) fn remote_access_cancel_remove_stale(&mut self) {
        self.close(STALE_CONFIRM);
    }

    /// The confirmation's Remove all: revoke each stale device. They land in History, where each
    /// can be restored as view only; devices waiting for you are never stale.
    pub(crate) fn remote_access_confirm_remove_stale(&mut self) {
        self.close(STALE_CONFIRM);
        let stale = self.remote_access_device_groups().stale;
        log::info!("[remote-access] removing {} devices not seen in 30 days", stale.len());
        for device in stale {
            if !self.device_trust.list.is_busy(&device.id) {
                self.revoke_device_now(device.id);
            }
        }
    }

    /// Devices → History: the removed devices list in the card for this visit.
    pub(crate) fn remote_access_show_history(&mut self) {
        log::info!("[remote-access] showing removed devices");
        self.device_trust.removed_open = true;
    }

    /// Your computers → this computer's `…` → Rename: the name becomes an input holding it.
    pub(crate) fn remote_access_rename_start(&mut self) {
        self.troupe_connect.name_edit = TextEdit::new(self.remote_access_name());
        self.remote_access.renaming = true;
    }

    /// The typed name, when it differs from the name shown and is not empty.
    pub(crate) fn remote_access_rename_ready(&self) -> Option<String> {
        let typed = self.troupe_connect.name_edit.text.trim();
        (!typed.is_empty() && typed != self.remote_access_name()).then(|| typed.to_owned())
    }

    /// Rename's Save (or Enter): send the new name; nothing when it is empty or unchanged.
    pub(crate) fn remote_access_rename_save(&mut self) {
        let Some(name) = self.remote_access_rename_ready() else { return };
        log::info!("[remote-access] renaming this computer");
        self.troupe_connect_update_settings(json!({ "displayName": name }));
        self.remote_access.renaming = false;
    }

    /// Rename's Cancel (or Escape): the input goes and holds the saved name again, which a link
    /// sends.
    pub(crate) fn remote_access_rename_cancel(&mut self) {
        if !self.remote_access.renaming {
            return;
        }
        self.remote_access.renaming = false;
        let saved = self.troupe_connect.model.host_status.as_ref().map(|h| h.display_name.trim().to_owned()).unwrap_or_default();
        self.troupe_connect.name_edit = TextEdit::new(saved);
    }

    /// Your computers → + Add a computer: the dialog with the shared steps, on It has a screen.
    pub(crate) fn remote_access_add_computer_open(&mut self) {
        log::info!("[remote-access] add a computer opened");
        self.remote_access.add_computer_open = true;
        self.overlays.open(ADD_COMPUTER);
        self.add_computer_show(crate::add_computer::Tab::Screen);
    }

    /// The dialog closed (Close, Escape, the backdrop, or the page left): the steps stop
    /// watching the account.
    pub(crate) fn remote_access_add_computer_close(&mut self) {
        if !self.remote_access.add_computer_open {
            return;
        }
        self.remote_access.add_computer_open = false;
        self.close(ADD_COMPUTER);
        self.add_computer_hide();
    }

    /// The status card's "Set up remote access" opens the guided flow (spec 3.1).
    pub(crate) fn remote_access_set_up(&mut self) {
        self.remote_access_setup_open(crate::remote_access_setup::Source::StatusCard, None);
    }

    /// Account's Cancel while the browser sign-in is out.
    pub(crate) fn remote_access_cancel_sign_in(&mut self) {
        log::info!("[remote-access] sign-in cancelled");
        self.troupe_connect.oauth_poll = None;
        self.troupe_connect.oauth_continue_url = None;
        self.troupe_connect.model.bump_sign_in_generation();
        self.troupe_connect.model.loading = false;
    }

    /// Open the Add a device sheet, with no way in picked yet.
    pub(crate) fn remote_access_open_sheet(&mut self) {
        log::info!("[remote-access] add a device opened");
        self.remote_access.sheet_open = true;
        self.remote_access.choice = None;
        self.overlays.open(ADD_DEVICE);
        // React's sheet opens on the recommended way, Sign in with GitHub.
        self.remote_access_choose(AddChoice::Github);
    }

    /// Pick a way in. Pairing mints its code through device trust, which owns the panel; a
    /// blocked Pair choice shows its reason and mints once a route appears.
    pub(crate) fn remote_access_choose(&mut self, choice: AddChoice) {
        log::info!("[remote-access] add a device: {choice:?}");
        if self.remote_access.choice == Some(AddChoice::Pair) && choice != AddChoice::Pair {
            self.device_trust_unmount_pairing();
        }
        self.remote_access.choice = Some(choice);
        self.remote_access_sync_github_qr();
        self.device_trust_reconcile();
    }

    /// Build the sign-in QR for the host link while the sheet shows Sign in with GitHub, also
    /// when the link arrives (or changes) after the choice was made.
    pub(crate) fn remote_access_sync_github_qr(&mut self) {
        if !self.remote_access.sheet_open || self.remote_access.choice != Some(AddChoice::Github) {
            return;
        }
        if let Some(url) = self.remote_access_host_link()
            && self.remote_access.github_qr.as_ref().is_none_or(|(built, _)| *built != url)
        {
            self.remote_access.github_qr = crate::device_trust::build_qr_pixels(&url).map(|pixels| (url, pixels));
        }
    }

    /// The link a signed-in device opens to reach this computer (`app.usetroupe.dev/c/{hostId}`),
    /// once this computer is linked.
    pub(crate) fn remote_access_host_link(&self) -> Option<String> {
        let status = self.troupe_connect.model.host_status.as_ref().filter(|s| s.linked)?;
        Some(format!("{}/c/{}", self.remote_access_app_url(), status.host_id))
    }

    /// The Connect server's advertised web app origin, else the hosted one (React `appUrl`).
    pub(crate) fn remote_access_app_url(&self) -> &str {
        self.troupe_connect
            .model
            .meta
            .as_ref()
            .map(|meta| meta.app_public_url.trim_end_matches('/'))
            .filter(|url| !url.is_empty())
            .unwrap_or(DEFAULT_APP_URL)
    }

    /// The hero's line while this computer is shared: where devices open it (the app address
    /// without its scheme) and, while "Ask before a new device joins" is on, that new devices
    /// ask first. Off, only the first sentence.
    pub(crate) fn remote_access_shared_body(&self) -> String {
        let url = self.remote_access_app_url();
        let app = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://")).unwrap_or(url);
        let line = remote_access::copy("hero.shared.body");
        let line = if self.remote_access.approval.required == Some(true) {
            line
        } else {
            line.find(". ").map_or(line, |at| &line[..=at])
        };
        remote_access::fill_text(line.trim(), &[("app", app)])
    }

    /// The sheet's Copy: the host link on the clipboard.
    pub(crate) fn remote_access_copy_host_link(&mut self, tx: &mut Tx) {
        let Some(url) = self.remote_access_host_link() else { return };
        tx.copy(url);
        self.remote_access.copied_until = Some(self.now + PULSE_SECS);
        log::info!("[remote-access] copied the host link");
    }

    /// Close the sheet; a pairing code it held unmounts.
    pub(crate) fn remote_access_close_sheet(&mut self) {
        let had_pair = self.remote_access.choice == Some(AddChoice::Pair);
        self.remote_access.sheet_open = false;
        self.remote_access.choice = None;
        self.close(ADD_DEVICE);
        if had_pair {
            self.device_trust_unmount_pairing();
            self.device_trust_reconcile();
        }
    }

    /// The sheet's Pair without GitHub is showing its pairing panel.
    pub(crate) fn remote_access_pairing_shown(&self) -> bool {
        self.remote_access.sheet_open
            && self.remote_access.choice == Some(AddChoice::Pair)
            && self.remote_access_pair_blocked().is_none()
    }

    /// Why Pair without GitHub cannot run now, and the control on this page that would fix it
    /// (spec section 4, React `pairBlock`). A web client that is itself a view-only device cannot
    /// create pairing codes; one off a standalone server pairs only as an approved full-control
    /// device (React `canPair`), with no Change link. A linked host with its relay up pairs
    /// through Troupe Connect (H3, #2844), even under end-to-end encrypted only; without the
    /// relay, end-to-end encrypted only leaves no route, and a desktop without a running web
    /// address has none. `None` when pairing has a route.
    pub(crate) fn remote_access_pair_blocked(&self) -> Option<(&'static str, Option<&'static str>)> {
        let web = crate::settings_about::is_web(self);
        if web {
            // A server whose `/server/config` this client reads (or is reading) pairs as the old
            // Connect another device card did; a shared-live client needs full control.
            let config = self.about.config.is_some() || matches!(self.about.load, crate::settings_server::Load::Loading);
            if self.first_run.standalone_server && matches!(self.about.load, crate::settings_server::Load::Failed) {
                return Some((SERVER_CONFIG_FAILED, None));
            }
            let view_only = self.device_trust.list.current_device_access == Some(troupe_protocol::ws::DeviceAccess::ViewOnly);
            let can_pair = !view_only && (self.first_run.standalone_server || config || self.remote_access_web_device_may_pair());
            if !can_pair {
                return Some((model::device_trust::copy::PAIRING_NOT_ALLOWED, None));
            }
        }
        let status = self.troupe_connect.model.host_status.as_ref();
        let relay_pairing = status.is_some_and(|h| h.linked && h.relay_connected);
        let e2ee_only = status.is_some_and(|h| h.e2ee_only) || self.about.tunnel.relay_only;
        if e2ee_only && !relay_pairing {
            return Some((remote_access::copy("conflict.e2eePair"), Some(remote_access::anchor::E2EE_ONLY)));
        }
        if !web && !relay_pairing && !self.about.tunnel.running {
            return Some((remote_access::copy("conflict.noRoutePair"), Some(remote_access::anchor::WEB_ADDRESS)));
        }
        None
    }

    /// A shared-live web client is an approved, unrevoked full-control device.
    pub(crate) fn remote_access_web_device_may_pair(&self) -> bool {
        use troupe_protocol::ws::{DeviceAccess, DeviceApproval};
        let list = &self.device_trust.list;
        let current = list.current_device_id.as_deref().and_then(|id| list.devices.iter().find(|d| d.id == id));
        // Full control is on offer here too (React `canPairFromSection`); read directly, as the
        // resolved inputs depend on this check.
        let unrestricted = self.device_trust_policy() == model::device_trust::RemotePolicy::Unrestricted;
        let admitted = self.first_run.writes == model::setup::Writes::Admitted;
        let full = match current {
            Some(d) => d.approval == DeviceApproval::Approved && !d.revoked && d.access == DeviceAccess::FullControl,
            None => list.current_device_access == Some(DeviceAccess::FullControl),
        };
        unrestricted && admitted && full
    }

    /// This computer's one name: the saved Connect name, else what the host reports.
    pub(crate) fn remote_access_name(&self) -> String {
        self.troupe_connect
            .model
            .host_status
            .as_ref()
            .map(|status| status.display_name.trim().to_owned())
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| "This computer".to_owned())
    }

    /// The signed-in GitHub login, if any.
    pub(crate) fn remote_access_login(&self) -> Option<String> {
        let m = &self.troupe_connect.model;
        m.session
            .as_ref()
            .and_then(|s| s.user.as_ref().map(|u| u.github_login.clone()))
            .or_else(|| m.host_status.as_ref().and_then(|h| h.github_login.clone()))
    }

    /// The status card's state from what the page has read.
    pub(crate) fn remote_access_card(&self) -> remote_access::Card {
        let m = &self.troupe_connect.model;
        let status = m.host_status.as_ref();
        let tunnel = &self.about.tunnel;
        let web_url = tunnel
            .running
            .then(|| tunnel.status.as_ref().and_then(|s| s["tunnel"].as_str().map(str::to_owned)))
            .flatten();
        remote_access::status_card(&remote_access::CardInput {
            admin_off: self.device_trust_policy() == model::device_trust::RemotePolicy::Off,
            signed_in: m.session.is_some(),
            linked: status.is_some_and(|s| s.linked),
            relay_connected: status.is_some_and(|s| s.relay_connected),
            link_lost: status.is_some_and(|s| s.link_lost),
            limit: self.remote_access_limit(),
            writes: self.remote_access_writes(),
            web_url,
        })
    }

    /// Whether devices may make changes, the one value the status card, the switch and the
    /// device rows show: the host's setting capped by administrator policy.
    pub(crate) fn remote_access_writes(&self) -> Option<bool> {
        model::remote_access::effective_writes(self.device_trust_policy(), self.troupe_connect.notice_host_writes)
    }

    /// The account is at its computer limit and this computer isn't linked: a quota error,
    /// else (React) a signed-in, unlinked account already at its limit. `(n, max)`.
    pub(crate) fn remote_access_limit(&self) -> Option<(u32, u32)> {
        let m = &self.troupe_connect.model;
        m.quota_exceeded.as_ref().map(|q| (q.active_hosts, q.max_hosts)).or_else(|| {
            let linked = m.host_status.as_ref().is_some_and(|s| s.linked);
            m.entitlement
                .as_ref()
                .filter(|e| m.session.is_some() && !linked && e.active_hosts >= e.max_hosts)
                .map(|e| (e.active_hosts, e.max_hosts))
        })
    }

    /// This computer's status word in Your computers: linked and reached through the relay, or
    /// through its own web address or Same Wi-Fi.
    pub(crate) fn remote_access_this_status(&self) -> remote_access::Status {
        let status = self.troupe_connect.model.host_status.as_ref();
        let linked = status.is_some_and(|h| h.linked);
        let tunnel = &self.about.tunnel;
        let direct_route = tunnel.running || tunnel.lan.on();
        remote_access::remote_access_status(StatusInput {
            is_this_computer: true,
            admin_off: self.device_trust_policy() == model::device_trust::RemotePolicy::Off,
            linked,
            online: (linked && status.is_some_and(|h| h.relay_connected)) || direct_route,
            direct_route,
            needs_you: false,
            link_lost: linked && status.is_some_and(|h| h.link_lost),
        })
    }

    /// A fleet computer's status word (spec 5.2), never the route.
    pub(crate) fn remote_access_host_status(&self, host: &model::connect::FleetHostRecord) -> remote_access::Status {
        let this_id = self.troupe_connect.model.host_status.as_ref().map(|h| h.host_id.as_str());
        remote_access::remote_access_status(StatusInput {
            is_this_computer: this_id == Some(host.host_id.as_str()),
            admin_off: false,
            linked: true,
            online: host.online,
            direct_route: host.managed_hostname.is_some(),
            needs_you: false,
            link_lost: false,
        })
    }
}
