//! Which host a config may sign device challenges for.
//!
//! A host's challenge names its own id, and the device signs with the credential it enrolled
//! for that id. Nothing in the challenge proves that the server asking is that host: a server
//! the user added could fetch another host's challenge, relay its id and nonce, and replay the
//! signed answer to that host. So every signing path (the HTTP session exchange, `/ws` and the
//! direct `/terminal/ws`) first checks the challenge's host id against the host this config is
//! for: the `<hostId>` of a `/v1/relay/<hostId>` base path, and [`Config::expected_host_id`],
//! which the caller sets when it built the config for a known host (a saved host, a relay
//! pairing, a Connect launch). When both are set they must agree, or nothing is signed.
//!
//! The pin lives on the config, not on the shared device layer: what one host advertises (its
//! routes) never changes which host another config signs for. A config with no pin signs as
//! before (React's `expectedHostId: null`): the first sign-in on a fresh route has nothing to
//! compare against. A config that follows the `/ws` link to another address takes the host that
//! link reached along as its pin ([`Config::move_to`]).

use crate::machine::Config;

/// The refusal code when a challenge names a host this config is not for.
pub const HOST_ID_MISMATCH: &str = "HOST_ID_MISMATCH";

/// What the user reads when a route answers as another host.
pub const MISMATCH_MESSAGE: &str = "this address answered as a different computer than the one saved. \
     If it was reinstalled or its address now points elsewhere, pair it again or forget it.";

/// The `<hostId>` in a Troupe Connect relay base URL (`…/v1/relay/<hostId>`). Only the URL's
/// path counts: a `/v1/relay/` in its query or fragment is not a relay route.
#[must_use]
pub fn relay_host_id(base_url: &str) -> Option<String> {
    let after_scheme = base_url.split_once("://").map_or(base_url, |(_, rest)| rest);
    let path_start = after_scheme.find(['/', '?', '#'])?;
    let path = &after_scheme[path_start..];
    let path = path.split(['?', '#']).next()?;
    let rest = path.split_once("/v1/relay/")?.1;
    let id = rest.split('/').next()?;
    (!id.is_empty()).then(|| id.to_owned())
}

impl Config {
    /// Go to `base_url`, where the host `host_id` proved who it is. A direct address can come to
    /// belong to another host, so from here on this config signs for `host_id` only.
    pub fn move_to(&mut self, host_id: &str, base_url: &str) {
        self.expected_host_id = Some(host_id.to_owned());
        self.base_url = base_url.to_owned();
    }
}

/// The host `config` may sign challenges for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pin {
    /// Nothing to compare against: sign for whichever host answers.
    Any,
    /// Only this host.
    Host(String),
    /// The relay path and the config's expected host disagree: sign for no host.
    Conflict { relay: String, expected: String },
}

/// What `config` is pinned to.
#[must_use]
pub fn pin(config: &Config) -> Pin {
    match (relay_host_id(&config.base_url), config.expected_host_id.clone()) {
        (Some(relay), Some(expected)) if relay != expected => Pin::Conflict { relay, expected },
        (Some(host), _) | (None, Some(host)) => Pin::Host(host),
        (None, None) => Pin::Any,
    }
}

/// The host id `config` may sign challenges for, when it is known.
#[must_use]
pub fn expected_host_id(config: &Config) -> Option<String> {
    match pin(config) {
        Pin::Host(host) => Some(host),
        Pin::Conflict { expected, .. } => Some(expected),
        Pin::Any => None,
    }
}

/// Whether a challenge naming `host_id` may be signed for `config`. A refusal is logged with
/// the ids and the route (`what` names the carrier); no secret is.
#[must_use]
pub fn admits(config: &Config, host_id: &str, what: &str) -> bool {
    let route = || crate::session::session_base(&config.base_url).unwrap_or_else(|| "this route".to_owned());
    match pin(config) {
        Pin::Any => true,
        Pin::Host(expected) if expected == host_id => true,
        Pin::Host(expected) => {
            log::warn!(
                "[client] {what} challenge names host {host_id}, but {} is for host {expected}; not signing",
                route()
            );
            false
        }
        Pin::Conflict { relay, expected } => {
            log::warn!(
                "[client] {what} challenge on {} not signed: the relay path names host {relay}, but this config is for host {expected}",
                route()
            );
            false
        }
    }
}
