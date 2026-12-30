//! The Connect session on a browser relay socket: React's `relaySessionSubprotocols`
//! (`lib/troupe-connect/e2ee-ws.ts`).
//!
//! A browser cannot set headers on a WebSocket, so a relay channel shows the Connect edge it
//! belongs to the signed-in account with two subprotocols: `troupe-relay.v1`, which the edge
//! selects, and `troupe-connect-bearer.<session token>`, which it reads and never echoes
//! (`infra/connect/src/relay-client-auth.ts`). The edge then admits the channel from the
//! account's budget, which an anonymous pairing flood cannot use up. The token goes only to a
//! relay socket on the origin of the issuer that minted it. It is a secret and is never logged.

use std::fmt;

/// The subprotocol the Connect edge selects on a relay channel.
pub const RELAY_SUBPROTOCOL: &str = "troupe-relay.v1";
/// Carries the Connect session to the edge only.
pub const RELAY_BEARER_SUBPROTOCOL_PREFIX: &str = "troupe-connect-bearer.";

/// The signed-in account's Connect session token and the issuer URL that minted it.
#[derive(Clone, PartialEq, Eq)]
pub struct RelayBearer {
    pub token: String,
    pub connect_url: String,
}

impl fmt::Debug for RelayBearer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RelayBearer")
            .field("token", &"<redacted>")
            .field("connect_url", &self.connect_url)
            .finish()
    }
}

/// React's `connectIssuerOrigin`: `scheme://host[:port]`, with `ws(s):` read as `http(s):`, the
/// default port dropped and the host lowercased. `None` with credentials, or unless `https:` or
/// `http:` to a loopback address.
pub(crate) fn issuer_origin(raw: &str) -> Option<String> {
    let (scheme, rest) = raw.split_once("://")?;
    let scheme = match scheme.to_ascii_lowercase().as_str() {
        "https" | "wss" => "https",
        "http" | "ws" => "http",
        _ => return None,
    };
    let authority = rest.split(['/', '?', '#']).next()?.to_ascii_lowercase();
    if authority.is_empty() || authority.contains('@') {
        return None;
    }
    let (host, port) = match authority.rsplit_once(':') {
        Some((host, port)) if !port.contains(']') => (host, Some(port)),
        _ => (authority.as_str(), None),
    };
    let default_port = if scheme == "https" { "443" } else { "80" };
    let port = port.filter(|p| *p != default_port && !p.is_empty());
    if scheme == "http" && !matches!(host, "127.0.0.1" | "localhost" | "[::1]") {
        return None;
    }
    Some(match port {
        Some(port) => format!("{scheme}://{host}:{port}"),
        None => format!("{scheme}://{host}"),
    })
}

/// A relay channel's path: `/v1/relay/<host>/...`.
fn is_relay_socket(url: &str) -> bool {
    url.split_once("://")
        .and_then(|(_, rest)| rest.find('/').map(|at| &rest[at..]))
        .is_some_and(|path| path.starts_with("/v1/relay/"))
}

/// The subprotocols a socket to `socket_url` offers: the relay pair when it is a relay channel on
/// the bearer's issuer origin and the token is one a subprotocol can carry, else none.
#[must_use]
pub fn subprotocols(socket_url: &str, bearer: Option<&RelayBearer>) -> Option<[String; 2]> {
    let bearer = bearer?;
    let token_ok = !bearer.token.is_empty()
        && bearer.token.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'~' | b'-'));
    if !token_ok || !is_relay_socket(socket_url) {
        return None;
    }
    let destination = issuer_origin(socket_url)?;
    if issuer_origin(&bearer.connect_url)? != destination {
        return None;
    }
    Some([RELAY_SUBPROTOCOL.to_owned(), format!("{RELAY_BEARER_SUBPROTOCOL_PREFIX}{}", bearer.token)])
}

#[cfg(test)]
#[path = "relay_bearer_tests.rs"]
mod tests;
