//! The "Turned off by your administrator" gate (`RemotePolicyOffScreen.tsx`, and
//! `retryWebAuthGate` in `web-auth-gate.ts`): what its Try again does with the probe's answer.

use super::AuthGate;

/// The refusal code a policy-off server answers every remote request with
/// (`REMOTE_POLICY_OFF`, `web-auth-gate.ts` `checkWebAuthGate`).
pub const CODE: &str = "REMOTE_POLICY_OFF";

/// The title (`DEVICE_TRUST_COPY.adminOff`).
pub const TITLE: &str = crate::device_trust::copy::ADMIN_OFF;
/// The body under the title.
pub const BODY: &str =
    "Remote access to this server is disabled by administrator policy. Try again once access is restored.";
/// The error under the button when the re-probe could not reach the server.
pub const UNREACHABLE: &str = "Could not reach the server. Try again.";
pub const RETRY: &str = "Try again";
pub const CHECKING: &str = "Checking…";

/// How a Try again's probe of a gated route ended (`retryWebAuthGate`'s return).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Retry {
    /// The server answered: remote access is back.
    Ok,
    /// Still off: the screen stays, with no error.
    PolicyOff,
    /// Back on, but it wants a token.
    Unauthorized,
    /// Back on, but it refused this device by its trust state: the link's own handshake
    /// names which (waiting, rejected, re-pair).
    Device,
    /// The probe never got an answer: "Could not reach the server. Try again."
    Error,
}

/// The outcome from the probe's verdict (`auth_verdict`) and whether the refusal code was a
/// device-trust one.
#[must_use]
pub fn retry_outcome(verdict: AuthGate, device_refusal: bool) -> Retry {
    match verdict {
        AuthGate::Ok => Retry::Ok,
        AuthGate::PolicyOff => Retry::PolicyOff,
        AuthGate::Unauthorized => Retry::Unauthorized,
        AuthGate::NetworkError | AuthGate::Checking if device_refusal => Retry::Device,
        AuthGate::NetworkError | AuthGate::Checking => Retry::Error,
    }
}

/// The screen's retry state: `submitting` and the error line of `RemotePolicyOffScreen`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PolicyOff {
    /// A re-probe is out: the button shows "Checking…" and does nothing.
    pub checking: bool,
    pub error: Option<&'static str>,
}

impl PolicyOff {
    /// Try again pressed. False while a re-probe is already out (`if (gate.submitting) return`).
    pub fn begin(&mut self) -> bool {
        if self.checking {
            return false;
        }
        self.checking = true;
        self.error = None;
        true
    }

    /// The re-probe answered.
    pub fn settle(&mut self, outcome: Retry) {
        self.checking = false;
        self.error = (outcome == Retry::Error).then_some(UNREACHABLE);
    }

    /// The screen was left or came up again by another route: no stale error or spinner.
    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

#[cfg(test)]
#[path = "policy_off_tests.rs"]
mod tests;
