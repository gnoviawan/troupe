//! Auth deadline for Troupe Connect relay channels (#2844 review).
//!
//! Anyone who knows a host id can open relay `/ws` or `/terminal/ws` channels:
//! the edge cannot tell a pairing device from an attacker. An idle channel that
//! never authenticates would hold a slot of the host's relay budget for as long
//! as keepalives flow, so the bridge closes any channel that has not
//! authenticated within [`RELAY_AUTH_DEADLINE`] of opening (E2EE handshake
//! included). Authentication is read off the decrypted frames the bridge
//! already forwards: a client `authenticate` request and the local server's
//! success reply to that same id (`{"id","ok":true}` on `/ws`,
//! `{"id","success":true}` on `/terminal/ws`).

use std::collections::HashSet;
use std::time::Duration;

/// How long a relay channel may stay open without authenticating.
pub const RELAY_AUTH_DEADLINE: Duration = Duration::from_secs(20);

/// Outstanding `authenticate` ids tracked per channel; more are ignored.
const MAX_PENDING_AUTH_IDS: usize = 8;

/// Watches one relay channel's plaintext for a successful `authenticate`.
#[derive(Debug, Default)]
pub struct RelayAuthWatch {
    pending: HashSet<String>,
    authenticated: bool,
}

impl RelayAuthWatch {
    /// Whether the channel has authenticated.
    #[must_use]
    pub fn authenticated(&self) -> bool {
        self.authenticated
    }

    /// A decrypted frame from the remote client.
    pub fn observe_client(&mut self, text: &str) {
        if self.authenticated || self.pending.len() >= MAX_PENDING_AUTH_IDS {
            return;
        }
        let Ok(frame) = serde_json::from_str::<serde_json::Value>(text) else {
            return;
        };
        if frame.get("type").and_then(|t| t.as_str()) != Some("authenticate") {
            return;
        }
        if let Some(id) = frame.get("id").and_then(|id| id.as_str()) {
            self.pending.insert(id.to_owned());
        }
    }

    /// A frame from the local server. Returns `true` when it completed authentication.
    pub fn observe_host(&mut self, text: &str) -> bool {
        if self.authenticated || self.pending.is_empty() {
            return false;
        }
        let Ok(frame) = serde_json::from_str::<serde_json::Value>(text) else {
            return false;
        };
        let Some(id) = frame.get("id").and_then(|id| id.as_str()) else {
            return false;
        };
        if !self.pending.remove(id) {
            return false;
        }
        let ok = |key: &str| frame.get(key).and_then(serde_json::Value::as_bool) == Some(true);
        if ok("ok") || ok("success") {
            self.authenticated = true;
            self.pending.clear();
        }
        self.authenticated
    }
}

#[cfg(test)]
#[path = "connect_relay_auth_tests.rs"]
mod tests;
