//! Marks the local `/ws` and `/terminal/ws` sockets the Troupe Connect relay
//! bridge opens, so pairing attempts arriving over the relay get their own rate
//! budget (#2844 review) instead of sharing the loopback peer's and the global
//! one with LAN and tunnel pairing.
//!
//! The bridge connects from 127.0.0.1, like a cloudflared tunnel. A plain
//! header would let a tunnel client claim to be a relay channel and get a fresh
//! budget per socket, so the value carries a per-process random secret that
//! never leaves this process: `{secret}.{channelId}`.

use std::sync::OnceLock;

use base64::{engine::general_purpose::URL_SAFE_NO_PAD as B64, Engine};
use subtle::ConstantTimeEq;

/// The header the relay bridge sets on its local socket upgrades.
pub const RELAY_CHANNEL_HEADER: &str = "x-troupe-relay-channel";

/// Prefix of the rate-limit peer key for a relay channel (`relay:{channelId}`).
/// IP-derived keys never start with it.
pub const RELAY_RATE_PEER_PREFIX: &str = "relay:";

const MAX_CHANNEL_ID_LEN: usize = 64;

fn secret() -> &'static str {
    static SECRET: OnceLock<String> = OnceLock::new();
    SECRET.get_or_init(|| {
        let mut bytes = [0u8; 32];
        // A failed RNG leaves an all-zero tag; `verify` then refuses every value
        // (see `tag_is_usable`), so relay sockets fall back to the loopback budget.
        if getrandom::getrandom(&mut bytes).is_err() {
            log::warn!("Troupe Connect relay channel tag unavailable: no system randomness");
            return String::new();
        }
        B64.encode(bytes)
    })
}

/// The header value for relay channel `channel_id`, or `None` when no tag can be made.
#[must_use]
pub fn header_value(channel_id: &str) -> Option<String> {
    let secret = secret();
    if secret.is_empty() || !valid_channel_id(channel_id) {
        return None;
    }
    Some(format!("{secret}.{channel_id}"))
}

/// The relay channel id in `value` when it carries this process's secret.
#[must_use]
pub fn verify(value: &str) -> Option<&str> {
    let secret = secret();
    if secret.is_empty() {
        return None;
    }
    let (tag, channel_id) = value.split_once('.')?;
    if !bool::from(tag.as_bytes().ct_eq(secret.as_bytes())) || !valid_channel_id(channel_id) {
        return None;
    }
    Some(channel_id)
}

/// The rate-limit peer key for a verified relay channel header value.
#[must_use]
pub fn rate_peer(value: &str) -> Option<String> {
    verify(value).map(|channel_id| format!("{RELAY_RATE_PEER_PREFIX}{channel_id}"))
}

fn valid_channel_id(channel_id: &str) -> bool {
    !channel_id.is_empty()
        && channel_id.len() <= MAX_CHANNEL_ID_LEN
        && channel_id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

#[cfg(test)]
#[path = "relay_channel_tag_tests.rs"]
mod tests;
