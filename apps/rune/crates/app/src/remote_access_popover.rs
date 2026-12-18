//! Remote (build contract 2026-12-18, slice A; React `RemoteAccessPopover.tsx` and
//! `remote-popover-model.ts`): one labelled button in the tool strip for both directions. Its
//! dot and label follow the status table. The popover's Share this computer says the one status
//! line and action, lets a device that asks in (Allow, full control · View only · Deny) and
//! connects a device; Open another computer lists your computers, renames, archives and removes
//! the saved ones from their `…` menu, and adds one; Remote access settings opens the page. It
//! replaces Switch host, Show server QR code and the connection dot.
//!
//! The status, the words and the actions are the Remote access page's: this module reads
//! `settings_remote_access`, the device list and the host picker's rows, and acts through their
//! actions. Boundary logs name the action only, never a URL, code or credential.

use model::device_trust::{DeviceDisplayState, RemotePolicy, device_display_state};
use model::remote_access::{Card, Lamp, anchor, copy, fill};
use troupe_protocol::ws::DeviceAccess;

use crate::State;
use crate::connection::Channel;
use crate::host_switcher::{DisplayHost, HostReachability};
use crate::remote_access_setup::Source;
use crate::settings_remote_access::PAGE;

/// The strip button's key; the popover anchors to it and hands focus back to it.
pub const BUTTON: &str = "remote-button";
/// The Add a computer sheet's overlay key.
pub const ADD_COMPUTER: &str = "add-computer-sheet";

#[derive(Default)]
pub struct RemoteAccessPopover {
    pub open: bool,
    /// The devices a live code already asked the list for, so one code reads it once.
    asked: std::collections::BTreeSet<String>,
}

/// This window's link to the computer it shows (`RemoteLink`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RemoteLink {
    Live,
    Connecting,
    Offline,
}

/// The worse of the control and terminal channels, as one link state (`remoteLink`).
pub(crate) fn remote_link(control: Channel, terminal: Channel) -> RemoteLink {
    match crate::connection::worst(control, terminal) {
        Channel::Connected => RemoteLink::Live,
        Channel::Connecting | Channel::Reconnecting => RemoteLink::Connecting,
        Channel::Disconnected | Channel::HostOffline => RemoteLink::Offline,
    }
}

/// The Share this computer section's state: one status-table row each (`ShareState`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Share {
    NotSetUp,
    Connecting,
    Shared,
    Offline,
    SignedOut,
    LinkLost,
    Limit,
    AdminOff,
}

/// `shareState`.
pub(crate) fn share_state(card: &Card, link: RemoteLink) -> Share {
    match (link, card) {
        (RemoteLink::Offline, _) => Share::Offline,
        (RemoteLink::Connecting, _) | (RemoteLink::Live, Card::Connecting) => Share::Connecting,
        (RemoteLink::Live, Card::NotSetUp) => Share::NotSetUp,
        (RemoteLink::Live, Card::Online | Card::OnlineViewOnly | Card::OnlineChanges | Card::OnlineWebOnly { .. }) => {
            Share::Shared
        }
        (RemoteLink::Live, Card::SignedOut) => Share::SignedOut,
        (RemoteLink::Live, Card::LinkLost) => Share::LinkLost,
        (RemoteLink::Live, Card::Limit { .. }) => Share::Limit,
        (RemoteLink::Live, Card::AdminOff) => Share::AdminOff,
    }
}

impl Share {
    const fn lamp(self) -> Lamp {
        match self {
            Share::NotSetUp | Share::Offline | Share::AdminOff => Lamp::Muted,
            Share::Connecting => Lamp::Spinner,
            Share::Shared => Lamp::Connection,
            Share::SignedOut | Share::LinkLost | Share::Limit => Lamp::Warning,
        }
    }
}

/// The Remote button's dot and label (`remoteButton`). A device asking turns it to warning.
pub(crate) fn remote_button(share: Share, asking: usize) -> (Lamp, String) {
    if asking > 0 {
        return (Lamp::Warning, fill("remote.button.asking", &[("n", &asking.to_string())]));
    }
    (share.lamp(), copy("remote.button").to_owned())
}

/// The one action a share state offers, when it has a button (`ShareAction`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ShareAction {
    SetUp,
    SignIn,
    LinkAgain,
    Limit,
}

/// Title, line and action of the share section (`ShareLine`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ShareLine {
    pub lamp: Lamp,
    pub title: String,
    pub body: Option<String>,
    pub action: Option<(ShareAction, &'static str)>,
}

/// What the share line fills in (`ShareVars`).
pub(crate) struct ShareVars<'a> {
    /// This computer's one name.
    pub name: &'a str,
    /// The computer this window shows, for the offline line.
    pub window_name: &'a str,
    /// The running web address while only it shares the computer.
    pub web_url: Option<&'a str>,
    pub limit: Option<(u32, u32)>,
}

/// `shareLine`: the status table's words for `share`.
pub(crate) fn share_line(share: Share, vars: &ShareVars) -> ShareLine {
    let name = [("name", vars.name)];
    let line = |title: String, body: Option<String>, action: Option<(ShareAction, &'static str)>| ShareLine {
        lamp: share.lamp(),
        title,
        body,
        action,
    };
    match share {
        Share::NotSetUp => line(
            copy("status.notSetUp.title").to_owned(),
            Some(fill("popover.share.off.body", &name)),
            Some((ShareAction::SetUp, copy("popover.share.off.action"))),
        ),
        Share::Connecting => {
            line(fill("status.connecting.title", &name), Some(copy("status.connecting.body").to_owned()), None)
        }
        Share::Shared => line(
            fill("popover.share.online.title", &name),
            vars.web_url.map(|url| fill("status.onlineWebOnly.body", &[("url", url)])),
            None,
        ),
        Share::Offline => {
            let window = [("name", vars.window_name)];
            line(fill("status.offline.title", &window), Some(fill("status.offline.body", &window)), None)
        }
        Share::SignedOut => line(
            copy("status.signedOut.title").to_owned(),
            None,
            Some((ShareAction::SignIn, copy("status.signedOut.action"))),
        ),
        Share::LinkLost => line(
            fill("status.linkLost.title", &name),
            Some(copy("status.linkLost.body").to_owned()),
            Some((ShareAction::LinkAgain, copy("status.linkLost.action"))),
        ),
        Share::Limit => {
            let (n, max) = vars.limit.unwrap_or((0, 0));
            line(
                fill("status.limit.title", &[("n", &n.to_string()), ("max", &max.to_string())]),
                None,
                Some((ShareAction::Limit, copy("status.limit.action"))),
            )
        }
        Share::AdminOff => {
            line(copy("status.adminOff.title").to_owned(), Some(copy("status.adminOff.action").to_owned()), None)
        }
    }
}

/// A device waiting to join that this computer holds a live code for (`JoinRequest`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct JoinRequest {
    pub device_id: String,
    pub name: String,
    pub code: String,
}

/// What a computer row says after its name (`openRowNote`): This window, why it is offline, or
/// its status.
pub(crate) fn open_row_note(status: HostReachability, this_window: bool, last_seen_at: Option<u64>, now_ms: u64) -> (Lamp, Option<String>) {
    let lamp = status.lamp();
    if this_window {
        return (lamp, Some(copy("popover.open.thisWindow").to_owned()));
    }
    match status {
        HostReachability::Offline => (lamp, Some(copy("popover.open.offline").to_owned())),
        HostReachability::Online => (lamp, None),
        _ => (lamp, Some(status.status_label(last_seen_at, now_ms))),
    }
}

/// What the popover draws, from what the page, the device list and the picker have read.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct PopoverModel {
    pub share: Share,
    pub line: ShareLine,
    /// "@login" in the header while signed in.
    pub account: Option<String>,
    /// The Share switch: shown while this desktop shares itself through the account.
    pub share_switch: Option<bool>,
    pub action_disabled: bool,
    pub requests: Vec<JoinRequest>,
    pub full_control_allowed: bool,
    pub connect_device: bool,
    /// Your computers, this window's first; empty while there is nothing to open.
    pub rows: Vec<DisplayHost>,
    /// Archived saved computers, after the others.
    pub archived: Vec<DisplayHost>,
}

impl State {
    /// This window's link: live on this desktop's own computer (React talks to it over IPC),
    /// else the worse of its two channels.
    pub(crate) fn remote_window_link(&self) -> RemoteLink {
        if self.host_is_local() {
            return RemoteLink::Live;
        }
        let (control, terminal) = self.session.connection.shown(self.now);
        remote_link(control, terminal)
    }

    /// Whether this client may read and answer the host's device list: the desktop always, a
    /// browser once the host admits its changes.
    fn remote_manages_devices(&self) -> bool {
        let resolved = self.device_trust_resolved();
        resolved.list_allowed && (!resolved.web || self.first_run.writes == model::setup::Writes::Admitted)
    }

    /// Devices asking to join: pending, with the code the device shows (`joinRequests`).
    pub(crate) fn remote_join_requests(&self) -> Vec<JoinRequest> {
        if !self.remote_manages_devices() {
            return Vec::new();
        }
        let list = &self.device_trust.list;
        list.devices
            .iter()
            .filter(|d| device_display_state(d) == DeviceDisplayState::Pending)
            .filter_map(|d| {
                let code = list.pending_approval_codes.get(&d.id)?;
                Some(JoinRequest { device_id: d.id.clone(), name: d.name.clone(), code: code.clone() })
            })
            .collect()
    }

    /// The Remote button's dot and label, and how many devices ask.
    pub(crate) fn remote_button_state(&self) -> (Lamp, String, usize) {
        let share = share_state(&self.remote_access_card(), self.remote_window_link());
        let asking = self.remote_join_requests().len();
        let (lamp, label) = remote_button(share, asking);
        (lamp, label, asking)
    }

    pub(crate) fn remote_popover_model(&self) -> PopoverModel {
        let card = self.remote_access_card();
        let share = share_state(&card, self.remote_window_link());
        let name = self.remote_access_name();
        let window_name = self.active_host_label();
        let linked = self.troupe_connect.model.host_status.as_ref().is_some_and(|h| h.linked);
        let web_url = match &card {
            Card::OnlineWebOnly { url } => Some(url.as_str()),
            _ => None,
        };
        let line = share_line(share, &ShareVars { name: &name, window_name: &window_name, web_url, limit: self.remote_access_limit() });
        let requests = self.remote_join_requests();
        let tc = &self.troupe_connect.model;
        let busy = tc.loading || tc.linking_host;
        let signed_in = tc.session.is_some();
        let (visible, archived) = self.host_switcher_display_hosts();
        let active = self.host_switcher.active_host_id.as_str();
        let saved = visible.iter().any(|h| h.id != active) || !archived.is_empty();
        PopoverModel {
            account: self.remote_access_login().map(|login| fill("account.login", &[("login", &login)])),
            share_switch: (self.host_is_local() && share == Share::Shared && linked).then_some(true),
            action_disabled: busy && !matches!(line.action, Some((ShareAction::SetUp, _))),
            full_control_allowed: self.device_trust_policy() != RemotePolicy::ViewOnly,
            connect_device: share == Share::Shared,
            rows: if signed_in || saved { visible } else { Vec::new() },
            archived,
            requests,
            share,
            line,
        }
    }

    /// The strip button's press: open the popover and read what it shows (`initialize()`), or
    /// close it.
    pub(crate) fn toggle_remote_popover(&mut self) {
        if self.remote_popover.open {
            self.close_remote_popover();
            return;
        }
        log::info!("[remote-access-popover] opened");
        self.remote_popover.open = true;
        // The account and link state, the running web address, the device list and the fleet.
        self.troupe_connect_opened();
        self.load_tunnel();
        if self.remote_manages_devices() {
            self.refresh_devices();
        }
        self.host_switcher_opened();
    }

    /// Closing drops a rename in progress and the last action's error, as the picker does.
    pub(crate) fn close_remote_popover(&mut self) {
        self.remote_popover.open = false;
        self.cancel_rename_host();
        self.host_switcher.action_error = None;
    }

    /// The share line's action (`onAction`).
    pub(crate) fn remote_popover_act(&mut self, action: ShareAction) {
        match action {
            ShareAction::SetUp | ShareAction::SignIn => {
                self.close_remote_popover();
                log::info!("[remote-access-popover] {}", if action == ShareAction::SetUp { "Set up" } else { "Sign in again" });
                self.remote_access_setup_open(Source::Popover, None);
            }
            ShareAction::LinkAgain => {
                log::info!("[remote-access-popover] Link again");
                self.troupe_connect_link();
            }
            ShareAction::Limit => {
                self.remote_popover_open_page("focus");
                self.remote_access_focus(anchor::COMPUTERS);
            }
        }
    }

    /// The Share switch, off: this computer leaves the account.
    pub(crate) fn remote_popover_set_shared(&mut self, on: bool) {
        log::info!("[remote-access-popover] Share this computer -> {on}");
        if on { self.troupe_connect_link() } else { self.troupe_connect_unlink() }
    }

    /// Allow, full control or View only on a device asking to join.
    pub(crate) fn remote_popover_allow(&mut self, device_id: &str, access: DeviceAccess) {
        log::info!("[remote-access-popover] allows a device ({access:?})");
        self.allow_device(device_id, access);
    }

    pub(crate) fn remote_popover_deny(&mut self, device_id: &str) {
        log::info!("[remote-access-popover] denies a device");
        self.reject_device(device_id);
    }

    /// Connect a device: the page's Add a device sheet.
    pub(crate) fn remote_popover_connect_device(&mut self) {
        self.remote_popover_open_page("add-device");
        self.remote_access_open_sheet();
    }

    /// Open another computer: this window switches to it.
    pub(crate) fn remote_popover_open_host(&mut self, host_id: &str) {
        log::info!("[remote-access-popover] opens another computer");
        self.close_remote_popover();
        self.switch_host(host_id);
    }

    /// Rename from a saved computer's `…` menu: its name becomes a field in its row.
    pub(crate) fn remote_popover_rename_host(&mut self, host_id: &str) {
        log::info!("[remote-access-popover] renames a computer");
        self.start_rename_host(host_id);
    }

    /// Archive or Unarchive from a saved computer's `…` menu: it moves under Archived or back.
    pub(crate) fn remote_popover_archive_host(&mut self, host_id: &str) {
        log::info!("[remote-access-popover] archives or unarchives a computer");
        self.toggle_archive_host(host_id);
    }

    /// Remove from a saved computer's `…` menu: the popover closes and Remove host asks first.
    pub(crate) fn remote_popover_remove_host(&mut self, host_id: &str) {
        self.close_remote_popover();
        log::info!("[remote-access-popover] asks to remove a computer");
        self.request_remove_host(host_id);
    }

    /// Add a computer: its sheet, over the strip.
    pub(crate) fn remote_popover_add_computer(&mut self) {
        self.close_remote_popover();
        log::info!("[remote-access-popover] opens Add a computer");
        self.overlays.open(ADD_COMPUTER);
        self.add_computer_show(crate::add_computer::Tab::Screen);
    }

    /// The Remote access page, with `intent` named for the log: `add-device` opens the sheet and
    /// `focus` scrolls to a section once the page mounts.
    pub(crate) fn remote_popover_open_page(&mut self, intent: &str) {
        self.close_remote_popover();
        log::info!("[remote-access-popover] opens Remote access settings ({intent})");
        self.open_settings(Some(PAGE));
    }

    /// A live code for a device the list does not hold yet reads the list once (React reloads it
    /// on every device event), so the button counts the device and the popover shows its row.
    pub(crate) fn remote_popover_tick(&mut self) -> bool {
        if !self.remote_manages_devices() || self.device_trust.list.loading || self.device_trust.list.refreshing {
            return false;
        }
        let list = &self.device_trust.list;
        let unseen = list
            .pending_approval_codes
            .keys()
            .find(|id| !self.remote_popover.asked.contains(*id) && !list.devices.iter().any(|d| &d.id == *id))
            .cloned();
        let Some(id) = unseen else { return false };
        self.remote_popover.asked.insert(id);
        self.refresh_devices();
        true
    }
}
