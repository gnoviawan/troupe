//! The desktop tool strip's Remote access popover (React `RemoteAccessPopover.tsx`, #2840 spec
//! section 7): the status line, the one share action, "Let my devices make changes" and the way
//! to the Remote access page. While remote access is off it starts the guided setup flow. The
//! web address form lives on the page only.
//!
//! React mounts it in the desktop app only; the web client shows the server QR and the
//! connection lamp in that slot (`strip_qr`, `connection`). The status, the state words and the
//! write switch are the page's: this module reads `settings_remote_access` and acts through its
//! actions. Boundary logs name the action only, never a URL or credential.

use model::device_trust::RemotePolicy;
use model::remote_access::{Card, Lamp, anchor, copy};

use crate::State;
use crate::remote_access_setup::{Source, Step};
use crate::settings_remote_access::PAGE;

/// The strip button's key; the popover anchors to it and hands focus back to it.
pub const BUTTON: &str = "tool-strip-remote-access";

#[derive(Default)]
pub struct RemoteAccessPopover {
    pub open: bool,
}

/// What the popover draws, from what the page has read (`RemoteAccessPopover`'s derived state).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct PopoverModel {
    pub card: Card,
    pub lamp: Lamp,
    pub title: String,
    pub body: String,
    /// The status line's lock (`computers.lock`): end-to-end encrypted only while online.
    pub e2ee_lock: bool,
    /// The state word the tests and the matrix read (`data-state-name`).
    pub state_name: &'static str,
    pub online: bool,
    /// Set up (not set up) or Sign in (signed out) is the one next action, and whether the
    /// Sign in one waits on a load.
    pub action: Option<Action>,
    pub open_on_device: bool,
    pub limit_link: bool,
    pub writes: Option<Writes>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    SetUp,
    SignIn { loading: bool },
    LinkAgain { loading: bool },
}

/// The "Let my devices make changes" row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Writes {
    pub checked: bool,
    pub disabled: bool,
    pub description: String,
}

/// `statusCardState`'s name for a card.
fn state_name(card: &Card) -> &'static str {
    match card {
        Card::NotSetUp => "not-set-up",
        Card::Connecting => "connecting",
        Card::Online => "online",
        Card::OnlineViewOnly => "online-view-only",
        Card::OnlineChanges => "online-changes",
        Card::OnlineWebOnly { .. } => "online-web-only",
        Card::SignedOut => "signed-out",
        Card::LinkLost => "link-lost",
        Card::Limit { .. } => "limit",
        Card::AdminOff => "admin-off",
    }
}

impl State {
    /// The strip button's press: open the popover and read what it shows (`initialize()`), or
    /// close it.
    pub(crate) fn toggle_remote_popover(&mut self) {
        if self.remote_popover.open {
            self.close_remote_popover();
            return;
        }
        log::info!("[remote-access-popover] opened");
        self.remote_popover.open = true;
        // The account and link state, the host's write setting and the running web address.
        self.troupe_connect_opened();
        self.load_tunnel();
    }

    pub(crate) fn close_remote_popover(&mut self) {
        self.remote_popover.open = false;
    }

    /// The popover's state: the status card's words and the one action each state offers.
    pub(crate) fn remote_popover_model(&self) -> PopoverModel {
        let card = self.remote_access_card();
        let name = self.remote_access_name();
        let online = matches!(card, Card::Online | Card::OnlineViewOnly | Card::OnlineChanges | Card::OnlineWebOnly { .. });
        let status = self.troupe_connect.model.host_status.as_ref();
        let tc = &self.troupe_connect;
        let policy = self.device_trust_policy();
        let action = match card {
            Card::NotSetUp => Some(Action::SetUp),
            Card::SignedOut => Some(Action::SignIn { loading: tc.model.loading || tc.model.linking_host }),
            Card::LinkLost => Some(Action::LinkAgain { loading: tc.model.loading || tc.model.linking_host }),
            _ => None,
        };
        let writes = (!matches!(card, Card::NotSetUp | Card::AdminOff)).then(|| {
            let host_writes = tc.notice_host_writes;
            let effective = model::remote_access::effective_writes(policy, host_writes);
            let unrestricted = policy == RemotePolicy::Unrestricted;
            let description = if policy == RemotePolicy::ViewOnly {
                copy("devices.writes.adminViewOnly").to_owned()
            } else {
                tc.full_control_error.clone().unwrap_or_else(|| copy("popover.writes.description").to_owned())
            };
            Writes {
                checked: effective == Some(true),
                // `writes.unavailableReason`: only this desktop may change it.
                disabled: !unrestricted || host_writes.is_none() || tc.full_control_saving || !self.full_control_changeable(),
                description,
            }
        });
        PopoverModel {
            lamp: card.lamp(),
            title: card.title(&name),
            body: card.body(),
            e2ee_lock: online && status.is_some_and(|h| h.e2ee_only),
            state_name: state_name(&card),
            online,
            action,
            open_on_device: online,
            limit_link: matches!(card, Card::Limit { .. }),
            writes,
            card,
        }
    }

    /// Set up remote access, or Sign in: the guided flow (`startSetup`).
    pub(crate) fn remote_popover_start_setup(&mut self) {
        self.close_remote_popover();
        self.remote_access_setup_open(Source::Popover, None);
    }

    /// Open on another device (`openOnAnotherDevice`). Linked, the flow's last step shows the QR
    /// for `app.usetroupe.dev/c/{hostId}`; a web address alone needs a paired device, which the
    /// page's Add a device sheet makes.
    pub(crate) fn remote_popover_open_on_device(&mut self) {
        self.close_remote_popover();
        if self.troupe_connect.model.host_status.as_ref().is_some_and(|h| h.linked) {
            self.remote_access_setup_open(Source::Popover, Some(Step::Open));
        } else {
            self.remote_popover_open_page("add-device");
            self.remote_access_open_sheet();
        }
    }

    /// The Remote access page, with `intent` named for the log: `add-device` opens the sheet and
    /// `focus` scrolls to a section once the page mounts.
    pub(crate) fn remote_popover_open_page(&mut self, intent: &str) {
        self.close_remote_popover();
        log::info!("[remote-access-popover] opens Remote access settings ({intent})");
        self.open_settings(Some(PAGE));
    }

    /// The limit line's "Your computers" link (`REMOTE_ACCESS_ANCHORS.computers`).
    pub(crate) fn remote_popover_open_computers(&mut self) {
        self.remote_popover_open_page("focus");
        self.remote_access_focus(anchor::COMPUTERS);
    }

    /// The footer's "Remote access settings".
    pub(crate) fn remote_popover_open_settings(&mut self) {
        self.remote_popover_open_page("settings");
    }

    /// The switch: ask the host to change "Let my devices make changes" and log the choice.
    pub(crate) fn remote_popover_set_writes(&mut self, allow: bool) {
        log::info!("[remote-access-popover] Let my devices make changes -> {allow}");
        self.troupe_connect_set_full_control(allow);
    }
}
