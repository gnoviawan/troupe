//! Connection capabilities + the single remote-write predicate.
//!
//! Every web carrier (`/ws`, `/terminal/ws`, the HTTP write routes) decides
//! "may this peer mutate host state?" with [`write_decision`]. WebSocket
//! connections evaluate it ONCE at `authenticate` (carrier, deployment flags
//! and peer address) and keep the result as [`Capabilities`]; HTTP routes
//! evaluate it per request through `fs_api::check_local_only`.
//!
//! A connection without [`Capabilities::write`] is *view-only*: it may read,
//! ping, subscribe and write `device/<its deviceId>/…` store keys, and every
//! other mutation is refused with the stable `forbidden` code.
//!
//! [`Capabilities::host_local`] is the narrower grant for requests that act
//! with the host's own credentials: a `/ws` connection from a loopback peer,
//! on a token-gated host that does not deny writes, whose upgrade names no
//! proxy ([`PROXY_HEADERS`]), and that presented the host-local credential
//! (`web::host_local`) at `authenticate`. `--allow-remote-writes` never
//! grants it.

use std::net::SocketAddr;

use axum::http::HeaderMap;

use crate::web::host_policy::{self, RemotePolicy};
use crate::web::ws::{AppState, ClientIdentity};

/// Which WebSocket carrier a connection arrived on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Carrier {
    /// The multiplexed ACP relay (`/ws`).
    Ws,
    /// The desktop's in-process Tauri `ipc::Channel` (`ws_channel_*`): the
    /// same relay as `/ws`, reached without a network socket.
    Ipc,
    /// The dedicated interactive terminal socket (`/terminal/ws`).
    TerminalWs,
}

impl Carrier {
    /// Stable label for logs.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Ws => "ws",
            Self::TerminalWs => "terminal_ws",
            Self::Ipc => "ipc",
        }
    }
}

/// The deployment flags the write predicate reads (copied from [`AppState`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WriteFlags {
    /// Operator opt-in (`--allow-remote-writes`): admit non-loopback peers.
    pub allow_remote_writes: bool,
    /// Deployment-mode deny (desktop shared-live): refuse every write before
    /// the peer address is even looked at.
    pub shared_live_writes_denied: bool,
}

impl WriteFlags {
    /// Read the flags off the router state.
    #[must_use]
    pub fn from_state(state: &AppState) -> Self {
        Self {
            allow_remote_writes: state.allow_remote_writes,
            shared_live_writes_denied: state.shared_live_writes_denied,
        }
    }
}

/// Outcome of the shared write predicate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WriteDecision {
    /// Loopback peer on a deployment that does not deny writes.
    Allowed,
    /// Non-loopback peer admitted by the `--allow-remote-writes` opt-in.
    AdmittedByOptIn,
    /// Shared-live deployment: all writes denied regardless of peer.
    DeniedSharedLive,
    /// Non-loopback peer without the opt-in.
    DeniedRemotePeer,
    /// Administrator policy caps remote access at view-only and this
    /// connection did not prove it is the host-local desktop channel.
    DeniedAdminPolicy,
}

impl WriteDecision {
    /// Whether the peer may mutate host state.
    #[must_use]
    pub const fn is_allowed(self) -> bool {
        matches!(self, Self::Allowed | Self::AdmittedByOptIn)
    }

    /// Human-readable refusal reason (`None` when allowed).
    #[must_use]
    pub fn refusal_message(self, peer: SocketAddr) -> Option<String> {
        match self {
            Self::Allowed | Self::AdmittedByOptIn => None,
            Self::DeniedSharedLive => {
                Some("shared-live deployment mode denies all remote writes".to_string())
            }
            Self::DeniedRemotePeer => Some(format!(
                "write routes are localhost-only (peer {peer} is not loopback)"
            )),
            Self::DeniedAdminPolicy => {
                Some("administrator policy makes this connection read-only".to_string())
            }
        }
    }
}

/// THE remote-write predicate. Deployment-mode deny comes first: the desktop
/// shared-live host binds localhost and a cloudflared quick-tunnel forwards
/// public traffic to it from a loopback source, so `is_loopback()` cannot
/// tell a tunnelled browser from a genuine local caller. The administrator
/// policy is part of the decision itself: under `view-only` (or the stronger
/// `off`) a loopback peer is not enough — only a connection that proved the
/// host-local desktop credential may write.
#[must_use]
pub fn write_decision(peer: SocketAddr, flags: WriteFlags) -> WriteDecision {
    write_decision_with_policy(peer, flags, host_policy::current(), false)
}

/// The write predicate with the policy and host-local proof explicit. Production
/// callers use [`write_decision`]; socket authentication uses this after it has
/// verified the host-local credential, and tests use it to exercise policies
/// without mutating the process-wide startup value. `host_local_proof` is
/// honored only for a loopback peer, never as a way to admit a remote address.
#[must_use]
pub(crate) fn write_decision_with_policy(
    peer: SocketAddr,
    flags: WriteFlags,
    remote_policy: RemotePolicy,
    host_local_proof: bool,
) -> WriteDecision {
    if flags.shared_live_writes_denied {
        return WriteDecision::DeniedSharedLive;
    }
    let host_local_proof = host_local_proof && peer.ip().is_loopback();
    if remote_policy.forces_view_only() && !host_local_proof {
        return WriteDecision::DeniedAdminPolicy;
    }
    if peer.ip().is_loopback() {
        WriteDecision::Allowed
    } else if crate::web::remote_writes::effective(flags.allow_remote_writes) {
        WriteDecision::AdmittedByOptIn
    } else {
        WriteDecision::DeniedRemotePeer
    }
}

/// What a connection may do, computed once at `authenticate`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Capabilities {
    /// The carrier the connection arrived on.
    pub carrier: Carrier,
    /// May mutate host state (otherwise view-only).
    pub write: bool,
    /// Runs on the host as the server's user and may act with the host's own
    /// credentials (see the module doc).
    pub host_local: bool,
}

impl Capabilities {
    /// Nothing granted — the pre-authenticate state.
    #[must_use]
    pub const fn none(carrier: Carrier) -> Self {
        Self {
            carrier,
            write: false,
            host_local: false,
        }
    }

    /// Resolve a connection's capabilities from its carrier, deployment flags
    /// and peer address. Logs the decision at the connection boundary (peer +
    /// carrier only — never a token).
    #[must_use]
    pub fn resolve(carrier: Carrier, peer: SocketAddr, flags: WriteFlags) -> Self {
        Self::resolve_with_policy(carrier, peer, flags, host_policy::current(), false)
    }

    fn resolve_with_policy(
        carrier: Carrier,
        peer: SocketAddr,
        flags: WriteFlags,
        remote_policy: RemotePolicy,
        host_local_proof: bool,
    ) -> Self {
        // The Tauri `ipc::Channel` never crosses a network socket; it is the
        // desktop host channel by construction. Network carriers need the
        // host-local credential proof instead.
        let host_local_proof = host_local_proof || carrier == Carrier::Ipc;
        let decision = write_decision_with_policy(peer, flags, remote_policy, host_local_proof);
        match decision {
            WriteDecision::Allowed => {}
            WriteDecision::AdmittedByOptIn => tracing::warn!(
                target: "termul::web::capabilities",
                carrier = carrier.as_str(),
                peer = %peer,
                "connection granted write capability (--allow-remote-writes)",
            ),
            WriteDecision::DeniedSharedLive
            | WriteDecision::DeniedRemotePeer
            | WriteDecision::DeniedAdminPolicy => tracing::info!(
                target: "termul::web::capabilities",
                carrier = carrier.as_str(),
                peer = %peer,
                reason = ?decision,
                "connection is view-only (write capability denied)",
            ),
        }
        Self {
            carrier,
            write: decision.is_allowed(),
            host_local: false,
        }
    }
}

/// Headers a reverse proxy or tunnel adds to a forwarded request. Their
/// presence on a loopback upgrade means the client is somewhere else.
/// Defense in depth behind the host-local credential: nginx adds none of
/// them by default.
pub const PROXY_HEADERS: [&str; 11] = [
    "forwarded",
    "via",
    "x-forwarded-for",
    "x-forwarded-host",
    "x-forwarded-proto",
    "x-real-ip",
    "x-client-ip",
    "true-client-ip",
    "cf-connecting-ip",
    "cf-ray",
    "tailscale-user-login",
];

/// Whether `headers` carry any of [`PROXY_HEADERS`].
#[must_use]
pub fn names_a_proxy(headers: &HeaderMap) -> bool {
    PROXY_HEADERS.iter().any(|name| headers.contains_key(*name))
}

/// The identity used for pairing-attempt rate limits. A managed cloudflared
/// tunnel reaches the host from loopback, so the socket address alone shares
/// one bucket across every tunnel client. Only while that child is attached
/// may a loopback request's `cf-connecting-ip` be treated as edge-supplied;
/// without the tunnel the header is client-controlled, and the generic
/// forwarding headers (`x-forwarded-for`, `x-real-ip`) are never edge proof
/// here. A non-loopback peer is already the real client and its spoofed
/// forwarding headers are ignored.
#[must_use]
pub fn rate_limit_peer(
    peer: SocketAddr,
    headers: &HeaderMap,
    cloudflared_tunnel_active: bool,
) -> String {
    // A Troupe Connect relay channel (the bridge in this process tags its
    // loopback socket with a per-process secret) gets a `relay:{channel}` key:
    // its own per-channel and relay-wide pairing budgets (#2844 review).
    if peer.ip().is_loopback() {
        let relay = headers
            .get(crate::remote::relay_channel_tag::RELAY_CHANNEL_HEADER)
            .and_then(|value| value.to_str().ok())
            .and_then(crate::remote::relay_channel_tag::rate_peer);
        if let Some(relay) = relay {
            return relay;
        }
    }
    if peer.ip().is_loopback() && cloudflared_tunnel_active {
        let header_ip = |name: &str| {
            headers
                .get(name)
                .and_then(|value| value.to_str().ok())
                .and_then(|value| value.split(',').next())
                .and_then(|value| value.trim().parse::<std::net::IpAddr>().ok())
        };
        if let Some(ip) = header_ip("cf-connecting-ip") {
            return ip.to_string();
        }
    }
    peer.ip().to_string()
}

/// Everything needed to resolve [`Capabilities`] at `authenticate`, captured
/// when the socket upgrades.
#[derive(Debug, Clone, Copy)]
pub struct CapabilityPolicy {
    pub carrier: Carrier,
    pub peer: SocketAddr,
    pub flags: WriteFlags,
    /// The host requires the bearer token at `authenticate`.
    pub token_gated: bool,
    /// The upgrade carried a [`PROXY_HEADERS`] header.
    pub proxied: bool,
    /// The administrator policy pinned for this connection.
    pub remote_policy: RemotePolicy,
}

impl CapabilityPolicy {
    /// Policy for a freshly upgraded socket.
    #[must_use]
    pub fn for_connection(carrier: Carrier, peer: SocketAddr, state: &AppState) -> Self {
        Self {
            carrier,
            peer,
            flags: WriteFlags::from_state(state),
            token_gated: state.web_auth.is_some(),
            proxied: false,
            remote_policy: host_policy::current(),
        }
    }

    /// The same policy for an upgrade that did (`true`) or did not carry a
    /// proxy header.
    #[must_use]
    pub const fn through_proxy(mut self, proxied: bool) -> Self {
        self.proxied = proxied;
        self
    }

    /// Resolve the connection's capabilities (called once, at authenticate).
    /// `host_credential`: the client presented the host-local credential.
    #[must_use]
    pub fn resolve(&self, host_credential: bool) -> Capabilities {
        self.resolve_with_policy(host_credential, self.remote_policy)
    }

    /// Whether `host_credential` proves the desktop channel on this socket:
    /// a token-gated direct loopback peer, with no proxy header and no
    /// shared-live write denial. A remote address never qualifies, even when
    /// the credential matches.
    #[must_use]
    pub(crate) fn direct_desktop(&self, host_credential: bool) -> bool {
        host_credential
            && self.token_gated
            && !self.proxied
            && self.peer.ip().is_loopback()
            && !self.flags.shared_live_writes_denied
    }

    /// Whether `capabilities` hold write only through the host's "Allow full
    /// control" setting: a write-capable, non-host-local socket from a
    /// non-loopback peer (LAN, or a Troupe Connect relay device, whose
    /// effective peer is never loopback). Such a socket registers with
    /// [`crate::web::remote_writes::register_write_socket`] so turning the
    /// setting off closes it.
    #[must_use]
    pub(crate) fn write_follows_remote_writes(&self, capabilities: Capabilities) -> bool {
        capabilities.write
            && !capabilities.host_local
            && self.carrier != Carrier::Ipc
            && !self.peer.ip().is_loopback()
    }

    /// Resolve with an explicit administrator policy. The host-local credential
    /// is proof of the desktop channel for WRITE purposes on either socket
    /// carrier; the narrower `host_local` privilege still exists only on `/ws`.
    #[must_use]
    pub(crate) fn resolve_with_policy(
        &self,
        host_credential: bool,
        remote_policy: RemotePolicy,
    ) -> Capabilities {
        let host_proof = self.direct_desktop(host_credential);
        let mut capabilities = Capabilities::resolve_with_policy(
            self.carrier,
            self.peer,
            self.flags,
            remote_policy,
            host_proof,
        );
        if !host_credential || self.carrier != Carrier::Ws {
            return capabilities;
        }
        let refusal = if !self.token_gated {
            Some("the host is not token-gated")
        } else if self.proxied {
            Some("the upgrade carried a proxy header")
        } else if !host_proof {
            Some("the peer is not a direct loopback writer")
        } else {
            None
        };
        capabilities.host_local = refusal.is_none();
        match refusal {
            None => tracing::info!(
                target: "termul::web::capabilities",
                carrier = self.carrier.as_str(),
                peer = %self.peer,
                "connection is host-local",
            ),
            Some(reason) => tracing::warn!(
                target: "termul::web::capabilities",
                carrier = self.carrier.as_str(),
                peer = %self.peer,
                reason,
                "host-local credential presented but refused",
            ),
        }
        capabilities
    }
}

/// The `store_*` key prefix a view-only connection may still write:
/// `device/<deviceId>/`. `None` when the id contains `/` — such an id could
/// alias another device's namespace (`device/a/b/…` belongs to device `a/b`
/// AND would be reachable by device `a`), so it gets no private namespace.
#[must_use]
pub fn device_store_prefix(device_id: &str) -> Option<String> {
    if device_id.contains('/') {
        return None;
    }
    Some(format!("device/{device_id}/"))
}

/// What a `/ws` request type needs from the connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Requirement {
    /// Reads, ping, subscribe and a chat or group read (`mark_chat_read` and
    /// `crew_group_mark_read` move only the shared unread marker a viewer
    /// clears by reading): any authenticated connection.
    View,
    /// `store_write` / `store_delete`: view-only connections only for keys
    /// under their own `device/<deviceId>/` prefix.
    DeviceStore,
    /// Every other mutation: needs [`Capabilities::write`].
    Write,
    /// Acts with the host's own credentials or changes who can reach the
    /// host (the SSH requests, the remote access controls): needs
    /// [`Capabilities::host_local`].
    HostLocal,
}

/// Classify a `/ws` request type. Allow-list of the view-level types; every
/// other type (including unknown ones) needs write, so a new mutating request
/// is guarded by default.
#[must_use]
pub fn ws_requirement(request_type: &str) -> Requirement {
    match request_type {
        "authenticate"
        | "get_auth_status"
        // Trust administration is narrower than write and is authorized
        // explicitly by its handler (approved full-control or host-local).
        | "pairing.create"
        | "push.config"
        | "push.subscribe"
        | "push.unsubscribe"
        | "devices.list"
        | "devices.revoke"
        | "devices.approve"
        | "devices.reject"
        | "devices.set_access"
        | "device_set_can_approve"
        | "devices.restore"
        | "devices.forget"
        // A view-only device asks for itself; the handler checks it is an
        // approved Troupe Connect device.
        | "devices.request_changes"
        | "connect.status"
        // A workspace HTTP request replayed through the router, whose auth
        // gate applies the same write admission as over HTTP
        // (`web::router::http_bridge`).
        | "http.invoke"
        | "ping"
        | "subscribe"
        // The watches (projects, chat history, agents, file changes, store
        // keys, terminals) only route frames to this connection, like
        // `subscribe`.
        | "watch"
        | "unwatch"
        | "list_persisted_sessions"
        | "open_persisted_session"
        | "get_session_payload"
        | "get_session_payload_tail"
        | "get_session_payload_before"
        | "recover_session_snapshot"
        | "get_session_cursor"
        | "list_sessions"
        | "list_agents"
        | "list_acp_catalog"
        | "fetch_acp_registry_snapshot"
        | "get_acp_agent_overlay"
        | "search_mcp_catalog"
        | "describe_mcp_install"
        | "get_mcp_catalog_status"
        | "get_mcp_catalog_icon"
        | "list_claude_accounts"
        | "list_claude_usage"
        | "list_codex_accounts"
        | "list_codex_usage"
        | "list_token_usage"
        | "list_antigravity_accounts"
        | "list_antigravity_usage"
        | "subagent_settings_get"
        | "get_chat_mcp_servers"
        | "crew_requests"
        | "crew_rules"
        | "crew_always_asks"
        | "crew_addresses"
        | "crew_rule_offers"
        | "crew_done_alone"
        | "crew_routines"
        | "crew_routine_runs"
        | "crew_initiative"
        | "crew_list"
        | "crew_picture_get"
        | "crew_group_messages"
        | "crew_group_mark_read"
        | "crew_handoffs"
        | "crew_member_memory"
        | "crew_skill_get"
        | "crew_turn_steps"
        | "store_read"
        | "mark_chat_read" => Requirement::View,
        "store_write" | "store_delete" => Requirement::DeviceStore,
        // `store_migrate_legacy_device` bulk-copies a legacy partition and writes
        // host migration metadata; it requires write / full-control access.
        "store_migrate_legacy_device" => Requirement::Write,
        // Opens the sign-in page on the host's own screen.
        "claude_account_login" => Requirement::HostLocal,
        t if crate::web::ws::SSH_WS_REQUESTS.contains(&t)
            || crate::web::ws::LISTENERS_WS_REQUESTS.contains(&t) =>
        {
            Requirement::HostLocal
        }
        _ => Requirement::Write,
    }
}

/// [`ws_requirement`] for one request: watching `ssh` is host-local, because
/// its frames name SSH hosts, remote paths and host keys.
#[must_use]
pub fn ws_request_requirement(request_type: &str, payload: &serde_json::Value) -> Requirement {
    if request_type == "watch" && payload["watch"] == "ssh" {
        return Requirement::HostLocal;
    }
    ws_requirement(request_type)
}

/// Whether `caps` may run a `/ws` request of `request_type` whose payload is
/// `payload`. `identity` supplies the `deviceId` for the device-store rule.
#[must_use]
pub fn ws_request_permitted(
    request_type: &str,
    payload: &serde_json::Value,
    caps: Capabilities,
    identity: Option<&ClientIdentity>,
) -> bool {
    match ws_request_requirement(request_type, payload) {
        Requirement::View => true,
        Requirement::Write => caps.write,
        Requirement::HostLocal => caps.host_local,
        Requirement::DeviceStore => {
            caps.write
                || payload["key"]
                    .as_str()
                    .zip(identity.and_then(|id| device_store_prefix(&id.device_id)))
                    .is_some_and(|(key, prefix)| {
                        key.len() > prefix.len() && key.starts_with(&prefix)
                    })
        }
    }
}

/// `/terminal/ws` request types a view-only connection may still send.
/// Everything else mutates the host: spawn/write/resize/kill, claim rotation
/// and revocation — and
/// `list_preserved`, which re-issues (replaces) the claim of every terminal
/// without a live attachment, so a view-only peer could lock out its owner.
/// A view-only connection therefore cannot obtain a claim to `attach` (claims
/// come only from `spawn`, `list_preserved` and claim rotation): it sees
/// terminal events and reads for terminals it already holds, nothing more.
#[must_use]
pub fn terminal_request_is_view(request_type: &str) -> bool {
    matches!(
        request_type,
        "authenticate"
            | "get_auth_status"
            | "attach"
            | "detach"
            | "get_cwd"
            | "get_git_branch"
            | "get_git_status"
            | "get_exit_code"
            // A vote on whether the host is hidden; it only counts with every
            // other connection's, so a view-only client may cast it.
            | "set_visibility"
    )
}

#[cfg(test)]
mod peer_props_tests;
#[cfg(test)]
mod tests;

/// Classify forwarded loopback traffic conservatively without trusting a claimed IP.
#[must_use]
pub(crate) fn effective_peer(peer: SocketAddr, headers: &HeaderMap) -> SocketAddr {
    if peer.ip().is_loopback() && names_a_proxy(headers) {
        SocketAddr::from(([0, 0, 0, 0], peer.port()))
    } else {
        peer
    }
}

/// Socket identity retained only for admission to ungated read surfaces.
#[derive(Clone, Copy)]
pub(crate) struct TransportPeer(pub SocketAddr);

pub(crate) fn transport_peer(parts: &axum::http::request::Parts, fallback: SocketAddr) -> SocketAddr {
    parts.extensions.get::<TransportPeer>().map_or(fallback, |peer| peer.0)
}
