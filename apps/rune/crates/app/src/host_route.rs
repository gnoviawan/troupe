//! Which address a computer's HTTP and terminals use when its `/ws` link races several routes:
//! React's `setActiveRemoteRoute`, set on every route the transport adopts, and `serverBase()`.
//!
//! Until the race has a winner the address is a guess (`model::remote::planned_endpoint`), so
//! requests wait for it (`host_session_wait`), and the terminal link dials nothing. The link then
//! reports each address it moves to ([`client::ws::Output::Route`]), and [`State::route_adopted`]
//! moves the rest there.

use client::Config;
use client::raced_ws::RouteRaceConfig;
use rune::Waker;

use crate::term_host::TermHost;
use crate::{Host, State};

/// Whether HTTP and the terminals go to the address the link's race chooses. Only a device session
/// is made for the route it is sent to: a shared token stays on the address it was given for. A
/// page the computer itself serves keeps its requests on its own origin.
pub(crate) fn follows_race(config: &Config, raced: bool, page_origin: Option<&str>) -> bool {
    raced
        && client::session::uses_session(config)
        && page_origin != Some(config.base_url.trim_end_matches('/'))
}

impl State {
    /// Starts the `/ws` link of a computer and, with `terminals`, its terminal link.
    pub(crate) fn connect_links(
        &mut self,
        config: Config,
        wake: Waker,
        race: Option<RouteRaceConfig>,
        terminals: bool,
    ) {
        #[cfg(test)]
        {
            self.session.race_host = race.as_ref().map(|r| r.host_id.clone());
        }
        let host = Host::connect_with_race(config.clone(), wake.clone(), race);
        if terminals {
            self.session.terms.host = Some(TermHost::connect(config, wake, host.follows_route()));
        }
        self.connect(host);
    }

    /// The `/ws` link moved to the socket at `base_url`, where it reached the computer `host_id`.
    /// A terminal socket that works stays where it is; its next dial goes to the new address.
    pub(crate) fn route_adopted(&mut self, host_id: &str, base_url: &str) {
        let Some(host) = self.session.host.as_mut().filter(|host| host.follows_route()) else {
            return;
        };
        let moved = host.address() != base_url;
        host.move_to(host_id, base_url);
        if moved {
            log::info!("[app] the /ws link is on {base_url}; HTTP and terminals follow it");
            self.session.server = base_url.to_owned();
            let (auth, verdict) = (self.relay_connect_auth(), self.relay_plaintext_http());
            if let Some(host) = &mut self.session.host {
                // The verdict can send a probe, which needs the header.
                host.set_relay_auth(auth);
                host.set_plaintext_http(verdict);
            }
        }
        if let Some(terms) = &mut self.session.terms.host {
            terms.send(client::terminal::Command::Route {
                host_id: host_id.to_owned(),
                base_url: base_url.to_owned(),
            });
        }
    }
}

#[cfg(test)]
#[path = "host_route_tests.rs"]
mod tests;
