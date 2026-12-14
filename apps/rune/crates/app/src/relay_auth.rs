//! The Connect edge's own credential on relay HTTP: React's `connectBearerForRelay` and
//! `RELAY_CONNECT_AUTH_HEADER` (`lib/active-remote-route.ts`).
//!
//! The edge (`authorizeRelayHttpAccess`) admits relay HTTP, the `/health` probe included, only
//! with `X-Troupe-Connect-Authorization: Bearer <session token>`. The token goes on relay
//! routes alone, and only when the relay is on the same origin as the issuer that minted it:
//! saved hosts outlive account and issuer switches, so a relay on another issuer never
//! receives it. The header value is a secret and is never logged.

use model::connect::ConnectSession;

use crate::State;

/// The header the Connect edge verifies and strips before forwarding.
pub(crate) const RELAY_CONNECT_AUTH_HEADER: &str = "X-Troupe-Connect-Authorization";

/// A header name and value sent with every HTTP request on the route.
pub(crate) type HeaderPair = (String, String);

fn is_loopback(host: Option<&str>) -> bool {
    matches!(host, Some("127.0.0.1" | "localhost" | "[::1]"))
}

/// React's `strictConnectIssuerOrigin`: the issuer's origin when it is `https:` (or `http:` to
/// a loopback address) without credentials, else `None`.
pub(crate) fn strict_connect_issuer_origin(raw: &str) -> Option<String> {
    let url = url::Url::parse(raw).ok()?;
    if !url.username().is_empty() || url.password().is_some() {
        return None;
    }
    let secure = url.scheme() == "https" || (url.scheme() == "http" && is_loopback(url.host_str()));
    secure.then(|| url.origin().ascii_serialization())
}

/// React's `normalizeRouteUrl`: a route's `http(s):` origin (`ws(s):` read as `http(s):`),
/// `None` with credentials or another scheme.
pub(crate) fn route_origin(raw: &str) -> Option<String> {
    let url = url::Url::parse(raw).ok()?;
    if !url.username().is_empty() || url.password().is_some() {
        return None;
    }
    let origin = url.origin().ascii_serialization();
    match url.scheme() {
        "http" | "https" => Some(origin),
        "ws" => Some(origin.replacen("ws://", "http://", 1)),
        "wss" => Some(origin.replacen("wss://", "https://", 1)),
        _ => None,
    }
}

/// The header a relay at `endpoint_base` gets: the session's token when the session's issuer
/// origin is the relay's origin, else nothing.
pub(crate) fn connect_bearer_for_relay(
    endpoint_base: &str,
    session: Option<&ConnectSession>,
) -> Option<HeaderPair> {
    let session = session.filter(|s| !s.session_token.is_empty())?;
    let destination = route_origin(endpoint_base)?;
    if strict_connect_issuer_origin(&session.connect_url)? != destination {
        return None;
    }
    Some((
        RELAY_CONNECT_AUTH_HEADER.to_owned(),
        format!("Bearer {}", session.session_token),
    ))
}

impl State {
    /// The window's HTTP goes through a Connect relay route of its saved host.
    pub(crate) fn on_connect_relay(&self) -> bool {
        let Some(saved) = &self.session.remote_host else {
            return false;
        };
        let server = self.session.server.trim_end_matches('/');
        saved.routes.iter().any(|r| {
            r.kind == troupe_protocol::ws::RouteKind::Relay
                && model::remote::route_endpoint_base(r, &saved.id)
                    .is_some_and(|base| base.trim_end_matches('/') == server)
        })
    }

    /// The Connect edge header this window's route sends, if any (relay routes only).
    pub(crate) fn relay_connect_auth(&self) -> Option<HeaderPair> {
        if !self.on_connect_relay() {
            return None;
        }
        connect_bearer_for_relay(&self.session.server, self.troupe_connect.model.session.as_ref())
    }

    /// The Connect session the page's relay sockets offer the edge, which picks the relay
    /// channels it applies to (`client::relay_bearer`).
    pub(crate) fn relay_socket_bearer(&self) -> Option<client::relay_bearer::RelayBearer> {
        let session = self.troupe_connect.model.session.as_ref().filter(|s| !s.session_token.is_empty())?;
        Some(client::relay_bearer::RelayBearer {
            token: session.session_token.clone(),
            connect_url: session.connect_url.clone(),
        })
    }

    /// Hands the browser's sockets the Connect session. Native sockets carry no bearer.
    pub(crate) fn publish_relay_bearer(&self) {
        #[cfg(target_arch = "wasm32")]
        client::web::set_relay_bearer(self.relay_socket_bearer());
    }

    /// The session changed (sign-in, sign-out, expiry): the live route's header follows, and
    /// so does the bearer the page's relay sockets offer.
    pub(crate) fn troupe_connect_sync_relay_auth(&mut self) {
        self.publish_relay_bearer();
        let auth = self.relay_connect_auth();
        if let Some(host) = &mut self.session.host
            && host.relay_auth().is_some() != auth.is_some()
        {
            log::info!(
                "[troupe-connect] relay Connect authorization {}",
                if auth.is_some() { "attached" } else { "removed" }
            );
        }
        if let Some(host) = &mut self.session.host {
            host.set_relay_auth(auth);
        }
    }
}

#[cfg(test)]
#[path = "relay_auth_tests.rs"]
mod tests;
