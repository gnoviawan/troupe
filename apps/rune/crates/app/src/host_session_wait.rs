//! Workspace HTTP held until the `/ws` link signs in, for a device that has no credential for
//! the host yet.
//!
//! A device-session config sends HTTP with a session bearer (`client::session`), and the
//! bearer is signed with the credential `/ws` enrolls. On open from Troupe Connect the device
//! enrolls over `/ws` (a Connect grant or pairing code), so a request sent before that sign-in
//! finishes has no session and the host refuses it as `credential=none`. Such requests wait
//! here until the link is `Live` and then go as usual. If the link stops connecting without
//! signing in (halted, host offline, stopped), they go at once and report what the host
//! answers, as they did before. A retrying link keeps them waiting: the host is unreachable
//! then, and the offline screen says so.

use client::Config;
use client::link::Status;
use client::ws::Output;

use crate::host_plaintext::{GatedHost, Held};

#[derive(Debug, Default)]
pub(crate) struct SessionWait {
    waiting: bool,
    held: Vec<Held>,
}

impl SessionWait {
    pub(crate) fn for_config(config: &Config) -> Self {
        Self {
            waiting: client::session::awaits_enrollment(config),
            held: Vec::new(),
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

    /// Follow the link: once it signs in, or stops trying, the held requests go.
    pub(crate) fn follow(&mut self, outputs: &[Output]) -> Vec<Held> {
        if !self.waiting {
            return Vec::new();
        }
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
        Vec::new()
    }

    fn release(&mut self) -> Vec<Held> {
        self.waiting = false;
        std::mem::take(&mut self.held)
    }
}

/// Send what the link's sign-in released, through the plaintext gate.
pub(crate) fn follow<H: GatedHost>(host: &mut H, outputs: &[Output]) {
    for held in host.session_wait().follow(outputs) {
        crate::host_plaintext::admit(host, held);
    }
}

#[cfg(test)]
#[path = "host_session_wait_tests.rs"]
mod tests;
