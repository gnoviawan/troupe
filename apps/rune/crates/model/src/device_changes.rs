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
    pub const VIEW_ONLY_FOR_NOW: &str = "View only for now · show this code to make changes";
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

/// THIS device's request to make changes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum ThisDeviceChanges {
    #[default]
    None,
    /// View only for now; `code` is `None` while a fresh one is on its way.
    Requested { code: Option<String>, host_name: Option<String> },
}

/// What the app does after [`ThisDeviceChanges::note_authenticated`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChangesOutcome {
    Nothing,
    /// The request is open but this sign-in carried no code: send
    /// `devices.request_changes` for a fresh one.
    FetchCode,
    /// The owner approved the request: toast with this host name.
    Approved(String),
    /// The request closed without approval (declined): the device stays view only.
    Closed,
}

impl ThisDeviceChanges {
    /// Update from a signed `authenticate` reply.
    pub fn note_authenticated(
        &mut self,
        access: Option<DeviceAccess>,
        changes_requested: bool,
        code: Option<String>,
        host_name: Option<String>,
    ) -> ChangesOutcome {
        let was_requested = matches!(self, Self::Requested { .. });
        if access == Some(DeviceAccess::FullControl) {
            let previous_host = match std::mem::take(self) {
                Self::Requested { host_name, .. } => host_name,
                Self::None => None,
            };
            return if was_requested {
                ChangesOutcome::Approved(
                    host_name
                        .or(previous_host)
                        .unwrap_or_else(|| copy::THIS_COMPUTER.to_owned()),
                )
            } else {
                ChangesOutcome::Nothing
            };
        }
        if !changes_requested || access != Some(DeviceAccess::ViewOnly) {
            *self = Self::None;
            return if was_requested { ChangesOutcome::Closed } else { ChangesOutcome::Nothing };
        }
        let code = code.filter(|c| !c.is_empty());
        let fetch = code.is_none();
        *self = Self::Requested { code, host_name };
        if fetch { ChangesOutcome::FetchCode } else { ChangesOutcome::Nothing }
    }

    /// A fresh code from `devices.request_changes`.
    pub fn apply_code(&mut self, fresh: String) {
        if let Self::Requested { code, .. } = self {
            *code = Some(fresh);
        }
    }

    #[must_use]
    pub fn code(&self) -> Option<&str> {
        match self {
            Self::Requested { code, .. } => code.as_deref(),
            Self::None => None,
        }
    }
}

#[cfg(test)]
#[path = "device_changes_tests.rs"]
mod tests;
