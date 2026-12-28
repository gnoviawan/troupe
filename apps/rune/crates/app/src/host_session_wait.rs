//! Workspace HTTP held until the `/ws` link signs in, for a device that has no credential for
//! the host yet, or for a link that still races several routes.
//!
//! A device-session config sends HTTP with a session bearer (`client::session`), and the
//! bearer is signed with the credential `/ws` enrolls. On open from Troupe Connect the device
//! enrolls over `/ws` (a Connect grant or pairing code), so a request sent before that sign-in
//! finishes has no session and the host refuses it as `credential=none`. Such requests wait
//! here until the link is `Live` and then go as usual. If the link stops connecting without
//! signing in (halted, host offline, stopped), they go at once and report what the host
//! answers, as they did before. A retrying link keeps them waiting, but only for
//! [`HOLD_LIMIT_S`] from the first held request (React's `DEVICE_HANDSHAKE_WAIT_MS`): past
//! that they go and the host answers for itself, so a link stuck connecting does not pile up
//! requests forever.
//!
//! A link that races several routes chooses the address HTTP uses (`host_route`), so a request
//! sent before that would go to a guess. It waits here under the same rules. `Host::drain` only
//! collects what is released: `Host::send_released` sends it once the app has applied the
//! link's outputs, the new address among them.

use client::Config;
use client::link::Status;
use client::ws::Output;

use crate::host_plaintext::Held;

/// Longest a request waits for the `/ws` sign-in, in seconds.
pub(crate) const HOLD_LIMIT_S: f64 = 10.0;

#[derive(Debug, Default)]
pub(crate) struct SessionWait {
    waiting: bool,
    held: Vec<Held>,
    /// When the hold's 10 s clock started (the first `follow` or `due` after a hold).
    since: Option<f64>,
}

impl SessionWait {
    /// `may_move`: the link's race can still choose another address than `config`'s.
    pub(crate) fn for_link(config: &Config, may_move: bool) -> Self {
        Self {
            waiting: may_move || client::session::awaits_enrollment(config),
            held: Vec::new(),
            since: None,
        }
    }

    /// Keep `held` until the link signs in; hands it back when it may go now.
    pub(crate) fn hold(&mut self, held: Held) -> Option<Held> {
        if !self.waiting || held.is_bare_health() {
            return Some(held);
        }
        if self.held.is_empty() {
            log::info!("[app] holding workspace HTTP until the /ws link signs this device in");
        }
        self.held.push(held);
        None
    }

    /// When the held requests go even if the link has not signed in yet; starts the clock
    /// for requests held since the last `follow`.
    pub(crate) fn due(&mut self, now: f64) -> Option<f64> {
        self.start_clock(now);
        self.since.map(|since| since + HOLD_LIMIT_S)
    }

    fn start_clock(&mut self, now: f64) {
        if self.waiting && self.since.is_none() && !self.held.is_empty() {
            self.since = Some(now);
        }
    }

    /// Follow the link: once it signs in, stops trying, or the hold runs past
    /// [`HOLD_LIMIT_S`], the held requests go.
    pub(crate) fn follow(&mut self, outputs: &[Output], now: f64) -> Vec<Held> {
        if !self.waiting {
            return Vec::new();
        }
        self.start_clock(now);
        for output in outputs {
            match output {
                Output::Status(Status::Connecting | Status::Reconnecting { .. }) => {}
                Output::Status(Status::Live) => {
                    log::info!(
                        "[app] /ws signed in; sending {} held workspace request(s)",
                        self.held.len()
                    );
                    return self.release();
                }
                Output::Status(other) => {
                    log::warn!(
                        "[app] /ws did not sign in ({other:?}); sending {} held workspace request(s) anyway",
                        self.held.len()
                    );
                    return self.release();
                }
                _ => {}
            }
        }
        if self.due(now).is_some_and(|due| now >= due) {
            log::warn!(
                "[app] /ws has not signed in after {HOLD_LIMIT_S} s; sending {} held workspace request(s) anyway",
                self.held.len()
            );
            return self.release();
        }
        Vec::new()
    }

    fn release(&mut self) -> Vec<Held> {
        self.waiting = false;
        self.since = None;
        std::mem::take(&mut self.held)
    }
}

#[cfg(test)]
#[path = "host_session_wait_tests.rs"]
mod tests;
#[cfg(test)]
#[path = "host_session_wait_props_tests.rs"]
mod props_tests;
