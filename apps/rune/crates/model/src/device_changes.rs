//! Requests to make changes from devices that signed in through Troupe Connect.
//!
//! The host enrolls the owner's devices approved and view-only at once. When it
//! lets devices make changes, the device also carries a request the owner
//! approves on the host by checking a six-digit code. This module holds the
//! shared copy (1:1 with React `device-trust-helpers.ts` and
//! `device-changes-request.ts`) and THIS device's side of the request.

use troupe_protocol::ws::DeviceAccess;

pub mod copy {
    pub const APPROVE: &str = "Approve";
    pub const DENY: &str = "Deny";
    pub const CODE_PLACEHOLDER: &str = "6-digit code";
    pub const MAKE_CHANGES: &str = "Make changes";
    pub const CHANGES_TOO_SOON: &str = "Wait a minute, then try again.";
    pub const CHANGES_FAILED: &str = "Couldn't ask. Try again.";
    /// Toast host name when the reply carried none.
    pub const THIS_COMPUTER: &str = "this computer";
}

/// Row B title on the host: "{device} wants to make changes".
#[must_use]
pub fn changes_request_title(name: &str) -> String {
    format!("{name} wants to make changes")
}

/// Row B line: "Check that {device} shows 482 913."
#[must_use]
pub fn changes_request_check(name: &str, code: &str) -> String {
    format!("Check that {name} shows {}.", format_approval_code(code))
}

/// Accessible name of the code field when the host missed the request's code.
#[must_use]
pub fn changes_code_label(name: &str) -> String {
    format!("Code shown on {name}")
}

/// Toast on the device once the owner approved it.
#[must_use]
pub fn changes_approved_toast(host_name: &str) -> String {
    format!("You can make changes on {host_name} now.")
}

/// "482913" → "482 913"; anything else is returned unchanged.
#[must_use]
pub fn format_approval_code(code: &str) -> String {
    if code.len() == 6 && code.bytes().all(|b| b.is_ascii_digit()) {
        format!("{} {}", &code[..3], &code[3..])
    } else {
        code.to_owned()
    }
}

/// Why the host refused `devices.request_changes`. 1:1 with React `ChangesRefusal`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChangesRefusal {
    /// The owner declined; the host waits before a new request.
    Denied,
    /// A new code was asked for within a minute of the last one.
    TooSoon,
    /// The host-wide "Let my devices make changes" switch is off.
    HostViewOnly,
    /// Administrator policy caps remote access at view only.
    AdminViewOnly,
    /// Too many devices wait for approval.
    Busy,
    /// Anything else (network, unknown code).
    Failed,
}

impl ChangesRefusal {
    /// Map a refusal code. Matches React `changesRefusalFromCode`.
    #[must_use]
    pub fn from_code(code: &str) -> Self {
        match code {
            "DEVICE_CHANGES_DENIED" => Self::Denied,
            "DEVICE_CHANGES_TOO_SOON" => Self::TooSoon,
            "DEVICE_CHANGES_HOST_VIEW_ONLY" => Self::HostViewOnly,
            "REMOTE_POLICY_VIEW_ONLY" => Self::AdminViewOnly,
            "PAIRING_PENDING_LIMIT" => Self::Busy,
            _ => Self::Failed,
        }
    }

    /// Whether **Make changes** stays offered (asking again may work later).
    #[must_use]
    pub fn can_ask_again(self) -> bool {
        !matches!(self, Self::HostViewOnly | Self::AdminViewOnly)
    }
}

/// What THIS device shows about making changes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum ChangesStatus {
    #[default]
    None,
    /// View only with no open request: offer **Make changes**.
    Available,
    /// `devices.request_changes` is on its way.
    Asking,
    /// View only for now; `code` is `None` while it is unknown.
    Requested { code: Option<String> },
    /// The host said no for now.
    Refused(ChangesRefusal),
}

/// THIS device's status line for every status but `Requested` (which shows
/// `banner.viewOnly.requested` from [`crate::remote_access`] and its code). Matches React `formatChangesStatusLine`.
#[must_use]
pub fn changes_status_line(status: &ChangesStatus, host_name: Option<&str>) -> String {
    let host = host_name.unwrap_or(copy::THIS_COMPUTER);
    match status {
        ChangesStatus::Available => format!("View only on {host}"),
        ChangesStatus::Asking => format!("Asking {host}…"),
        ChangesStatus::Refused(ChangesRefusal::Denied) => {
            format!("{host} said no for now. Try again in a few minutes.")
        }
        ChangesStatus::Refused(ChangesRefusal::TooSoon) => copy::CHANGES_TOO_SOON.to_owned(),
        ChangesStatus::Refused(ChangesRefusal::HostViewOnly) => {
            format!("{host} lets devices view only. Change it on {host} in Settings > Remote access.")
        }
        ChangesStatus::Refused(ChangesRefusal::AdminViewOnly) => {
            crate::device_trust::copy::ADMIN_VIEW_ONLY.to_owned()
        }
        ChangesStatus::Refused(ChangesRefusal::Busy) => {
            format!("Too many devices are waiting for {host}. Try again later.")
        }
        ChangesStatus::Refused(ChangesRefusal::Failed) | ChangesStatus::None | ChangesStatus::Requested { .. } => {
            copy::CHANGES_FAILED.to_owned()
        }
    }
}

/// THIS device's request to make changes on the computer it opened through
/// Troupe Connect. 1:1 with React `device-changes-request.ts`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ThisDeviceChanges {
    pub status: ChangesStatus,
    pub host_name: Option<String>,
    /// `{hostId}:{deviceId}` the status belongs to; a code is kept only for it.
    key: Option<String>,
    /// A `devices.request_changes` re-checking the shown code is in flight.
    refreshing: bool,
}

/// One signed `authenticate` reply, as [`ThisDeviceChanges::note_authenticated`] reads it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChangesAuth {
    /// `{hostId}:{deviceId}` when both are known.
    pub key: Option<String>,
    pub access: Option<DeviceAccess>,
    pub changes_requested: bool,
    /// An approved view-only Troupe Connect device with no open request.
    pub can_request_changes: bool,
    pub code: Option<String>,
    pub host_name: Option<String>,
}

/// What the app does after [`ThisDeviceChanges::note_authenticated`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChangesOutcome {
    Nothing,
    /// The request is open but this device holds no code for it: send
    /// `devices.request_changes` (the status is already `Asking`).
    FetchCode,
    /// The request is open and this device shows a code for it: send
    /// `devices.request_changes` again (the code stays on screen) so a code
    /// the host renewed meanwhile replaces it.
    RefreshCode,
    /// The owner approved the request: toast with this host name.
    Approved(String),
    /// The request closed without approval: the device stays view only.
    Closed,
}

impl ThisDeviceChanges {
    /// Update from a signed `authenticate` reply. A reply that says the
    /// request is open but carries no code keeps showing the code this device
    /// holds for the same host and device while it asks the host again, and
    /// fetches one when it holds none.
    pub fn note_authenticated(&mut self, auth: ChangesAuth) -> ChangesOutcome {
        let same_device = auth.key.is_some() && auth.key == self.key;
        let previous = std::mem::take(&mut self.status);
        let previous_host = self.host_name.take();
        self.refreshing = false;
        let was_open = matches!(previous, ChangesStatus::Requested { .. } | ChangesStatus::Asking);
        self.key = auth.key;
        if auth.access == Some(DeviceAccess::FullControl) {
            // Only the device and host the request was open on was approved;
            // switching to a host where it already has full control is not.
            return if same_device && was_open {
                ChangesOutcome::Approved(
                    auth.host_name
                        .or(previous_host)
                        .unwrap_or_else(|| copy::THIS_COMPUTER.to_owned()),
                )
            } else {
                ChangesOutcome::Nothing
            };
        }
        if auth.access != Some(DeviceAccess::ViewOnly) {
            return ChangesOutcome::Nothing;
        }
        let host_name = auth.host_name.or(previous_host);
        if !auth.changes_requested {
            let closed = if matches!(previous, ChangesStatus::Requested { .. }) {
                ChangesOutcome::Closed
            } else {
                ChangesOutcome::Nothing
            };
            // Only a Troupe Connect device can ask; paired devices keep their flow.
            if !auth.can_request_changes {
                return closed;
            }
            self.host_name = host_name;
            // A refusal that may lift by itself stays until this device asks again.
            self.status = match previous {
                ChangesStatus::Refused(refusal) if same_device && refusal.can_ask_again() => {
                    ChangesStatus::Refused(refusal)
                }
                _ => ChangesStatus::Available,
            };
            return closed;
        }
        self.host_name = host_name;
        if let Some(code) = auth.code.filter(|c| !c.is_empty()) {
            self.status = ChangesStatus::Requested { code: Some(code) };
            return ChangesOutcome::Nothing;
        }
        match previous {
            ChangesStatus::Requested { code: Some(code) } if same_device => {
                self.status = ChangesStatus::Requested { code: Some(code) };
                self.refreshing = true;
                ChangesOutcome::RefreshCode
            }
            _ => {
                self.status = ChangesStatus::Asking;
                ChangesOutcome::FetchCode
            }
        }
    }

    /// **Make changes**: `true` when THIS device may ask now (the status
    /// becomes `Asking`; send `devices.request_changes`).
    pub fn begin_ask(&mut self) -> bool {
        let may = match self.status {
            ChangesStatus::Available => true,
            ChangesStatus::Refused(refusal) => refusal.can_ask_again(),
            _ => false,
        };
        if may {
            self.status = ChangesStatus::Asking;
        }
        may
    }

    /// The code from `devices.request_changes`.
    pub fn apply_code(&mut self, fresh: String) {
        let refreshed = self.refreshing && matches!(self.status, ChangesStatus::Requested { .. });
        self.refreshing = false;
        if self.status == ChangesStatus::Asking || refreshed {
            self.status = ChangesStatus::Requested { code: Some(fresh) };
        }
    }

    /// `devices.request_changes` was refused with `code`.
    pub fn apply_refusal(&mut self, code: &str) {
        // A failed re-check keeps the code on screen.
        self.refreshing = false;
        if self.status == ChangesStatus::Asking {
            self.status = ChangesStatus::Refused(ChangesRefusal::from_code(code));
        }
    }

    /// Whether the banner offers **Make changes**.
    #[must_use]
    pub fn offers_ask(&self) -> bool {
        match self.status {
            ChangesStatus::Available => true,
            ChangesStatus::Refused(refusal) => refusal.can_ask_again(),
            _ => false,
        }
    }

    #[must_use]
    pub fn code(&self) -> Option<&str> {
        match &self.status {
            ChangesStatus::Requested { code } => code.as_deref(),
            _ => None,
        }
    }
}

#[cfg(test)]
#[path = "device_changes_tests.rs"]
mod tests;
