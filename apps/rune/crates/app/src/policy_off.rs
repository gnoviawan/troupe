//! The "Turned off by your administrator" gate on the web client: the boot probe, a token's
//! check or the link's handshake was refused `REMOTE_POLICY_OFF`, so the screen replaces the app
//! until Try again finds access restored (`RemotePolicyOffScreen.tsx`, `retryWebAuthGate` and
//! `flagRemotePolicyOff` in `web-auth-gate.ts`). The screen itself is `policy_off_view`.

use client::device::{RefusalKind, device_refusal_kind};
use client::http::{HttpError, HttpRequest};
use model::setup::policy_off::{self, Retry};
use model::setup::{self, AuthGate};
use serde_json::Value;

use crate::State;
use crate::first_run::{Ask, Gate};

impl State {
    /// The server refused with `REMOTE_POLICY_OFF` (`source` names the probe, for the log):
    /// the gate comes up and nothing else in the app talks to the server until it is lifted.
    pub(crate) fn policy_off_flag(&mut self, source: &str) {
        log::warn!("[first-run] remote access is turned off by administrator policy ({source}); showing the gate");
        self.first_run.policy_off.reset();
        self.first_run.auth = AuthGate::PolicyOff;
    }

    /// A live link the host halted for `REMOTE_POLICY_OFF` brings the gate up
    /// (`flagDeviceTrustRefusal`). Called from the first-run tick; whether it did.
    pub(crate) fn policy_off_halted(&mut self) -> bool {
        if self.first_run.gate != Gate::Off
            && matches!(self.first_run.auth, AuthGate::Ok | AuthGate::NetworkError)
            && matches!(&self.session.status, client::link::Status::Halted { code, .. } if code == policy_off::CODE)
        {
            self.policy_off_flag("the link");
            return true;
        }
        false
    }

    /// Try again (`handleRetry`): a gated route is probed once more. Nothing happens while a
    /// probe is out.
    pub(crate) fn policy_off_retry(&mut self) {
        if !self.first_run.policy_off.begin() {
            return;
        }
        log::info!("[first-run] re-probing the server after remote access was turned off");
        self.first_run_send(Ask::Projects { submitted: false }, HttpRequest::get("/projects"));
    }

    /// Access is back: the boot `/health` refused writes while it was off, so ask again and
    /// let write admission (and the link and device trust it reconciles) follow the policy now,
    /// whether the app connects at once or the token screen comes first. Recovering, the answer
    /// does not route the app to the setup wizard.
    fn policy_off_refresh_admission(&mut self) {
        self.first_run.recovering = true;
        self.request_health();
    }

    /// The re-probe's reply (`retryWebAuthGate`): in again, back to a token or a device
    /// refusal, still off, or no answer.
    pub(crate) fn policy_off_replied(&mut self, result: Result<Value, HttpError>) {
        let code = match &result {
            Ok(_) => None,
            Err(HttpError::Refused { code, .. }) => Some(code.as_str()),
            Err(_) => None,
        };
        let kind = code.and_then(device_refusal_kind);
        let mut verdict = setup::auth_verdict(match &result {
            Ok(_) => Ok(()),
            Err(HttpError::Refused { code, .. }) => Err(Some(code.as_str())),
            Err(_) => Err(None),
        });
        // A revoked or unknown device credential is a re-pair: the token screen takes it.
        if matches!(kind, Some(RefusalKind::Revoked | RefusalKind::RePair)) {
            verdict = AuthGate::Unauthorized;
        }
        let outcome = setup::policy_off::retry_outcome(verdict, kind.is_some());
        log::info!("[first-run] the policy re-probe ended: {outcome:?}");
        self.first_run.policy_off.settle(outcome);
        match outcome {
            Retry::Ok | Retry::Device => {
                // The handshake names a device refusal itself (waiting, not approved).
                self.first_run.auth = AuthGate::Ok;
                self.first_run.policy_token_held = false;
                self.first_run_connect();
                self.policy_off_refresh_admission();
            }
            Retry::Unauthorized => {
                self.first_run.auth = AuthGate::Unauthorized;
                // The token the user entered behind the gate was checked and refused.
                if std::mem::take(&mut self.first_run.policy_token_held) {
                    self.first_run.token_error = Some(model::setup::Submit::Invalid);
                }
                self.first_run_token_gate_fleet();
                self.policy_off_refresh_admission();
            }
            Retry::PolicyOff | Retry::Error => {}
        }
    }
}

#[cfg(test)]
#[path = "policy_off_tests.rs"]
mod tests;
