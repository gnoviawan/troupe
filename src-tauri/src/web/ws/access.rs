//! Per-connection access state for `/ws`: the capabilities resolved at
//! `authenticate` and the connection's own `ClientId` (first-wins identity for
//! ticket answers). Plain `Copy` data: request tasks take a copy; the presence
//! registration lives in `ConnState`.

use super::*;
use crate::web::capabilities::{
    ws_request_permitted, ws_request_requirement, Capabilities, CapabilityPolicy, Requirement,
};
use crate::web::host_policy;

#[derive(Debug, Clone, Copy)]
pub(super) struct ConnectionAccess {
    policy: CapabilityPolicy,
    capabilities: Capabilities,
    connection_id: ClientId,
}

impl ConnectionAccess {
    /// A pre-`authenticate` connection: no capabilities, not in presence.
    pub(super) fn new(policy: CapabilityPolicy) -> Self {
        Self {
            capabilities: Capabilities::none(policy.carrier),
            policy,
            connection_id: ClientId::new(),
        }
    }

    /// `authenticate` succeeded: resolve capabilities once. `host_credential`:
    /// the client presented the host-local credential.
    pub(super) fn grant(&mut self, host_credential: bool) {
        self.capabilities = self.policy.resolve(host_credential);
    }

    /// A view-only or pending signed device loses write and host-local.
    /// `host_credential` keeps both when this socket is the direct desktop
    /// channel: that credential is the operator, and [`CapabilityPolicy::direct_desktop`]
    /// already refuses a remote or proxied peer.
    pub(super) fn restrict_signed_device(&mut self, limited: bool, host_credential: bool) {
        if limited && !self.policy.direct_desktop(host_credential) {
            self.capabilities.write = false;
            self.capabilities.host_local = false;
        }
    }

    /// Whether `host_credential` proves this socket is the direct desktop
    /// channel ([`CapabilityPolicy::direct_desktop`]).
    pub(super) fn direct_desktop(&self, host_credential: bool) -> bool {
        self.policy.direct_desktop(host_credential)
    }

    /// The connection's effective peer and whether its upgrade carried a
    /// proxy header: what an `http.invoke` replay presents to the router.
    pub(super) fn bridge_peer(&self) -> (std::net::SocketAddr, bool) {
        (self.policy.peer, self.policy.proxied)
    }

    /// Whether this socket's write access depends on "Allow full control".
    pub(super) fn write_follows_remote_writes(&self) -> bool {
        self.policy.write_follows_remote_writes(self.capabilities)
    }

    pub(super) fn carrier(&self) -> Carrier {
        self.policy.carrier
    }

    pub(super) fn capabilities(&self) -> Capabilities {
        self.capabilities
    }

    /// Whether the administrator policy lets this origin authenticate remotely.
    pub(super) fn token_auth_allowed(&self) -> bool {
        host_policy::token_auth_allowed_for_origin(
            self.policy.peer,
            self.policy.proxied,
            self.policy.remote_policy,
        )
    }

    /// The device ceiling a legacy bearer token may enroll on this connection.
    pub(super) fn legacy_token_access(&self) -> crate::web::auth::registry::Access {
        crate::web::auth::legacy::token_access(
            self.policy.peer,
            self.policy.flags,
            self.policy.remote_policy,
            self.policy.proxied,
        )
    }

    /// The administrator policy pinned for this connection.
    pub(super) fn remote_policy(&self) -> host_policy::RemotePolicy {
        self.policy.remote_policy
    }

    /// The connection's own id: ticket answers (first-wins) are attributed to
    /// it regardless of which sessions the connection subscribed to.
    pub(super) fn connection_id(&self) -> ClientId {
        self.connection_id
    }

    /// An already-authenticated access (tests that skip the handshake).
    #[cfg(test)]
    pub(super) fn granted(policy: CapabilityPolicy) -> Self {
        let mut access = Self::new(policy);
        access.capabilities = policy.resolve(false);
        access
    }

    /// An authenticated access under an explicit administrator policy.
    #[cfg(test)]
    pub(super) fn granted_with_policy(
        policy: CapabilityPolicy,
        host_credential: bool,
        remote_policy: host_policy::RemotePolicy,
    ) -> Self {
        let mut access = Self::new(policy);
        access.capabilities = policy.resolve_with_policy(host_credential, remote_policy);
        access
    }
}

/// The required-capability check run before the post-auth dispatch: `Some`
/// holds the `forbidden` reply when `request` needs a capability the
/// connection lacks.
pub(super) fn forbidden_reply(
    id: &str,
    request_type: &str,
    payload: &Value,
    access: &ConnectionAccess,
    identity: Option<&ClientIdentity>,
) -> Option<WsReply> {
    if ws_request_permitted(request_type, payload, access.capabilities(), identity) {
        return None;
    }
    let host_local = ws_request_requirement(request_type, payload) == Requirement::HostLocal;
    // Boundary log: request type + carrier + device label only — never the
    // payload (it can carry prompt text, store values or SSH secrets).
    warn!(
        target: "termul::web::ws",
        request_id = %id,
        request_type = %request_type,
        carrier = access.capabilities().carrier.as_str(),
        host_local,
        device_id = %identity.map_or_else(String::new, |i| ClientIdentity::log_label(&i.device_id)),
        "/ws request refused: the connection lacks the capability it needs"
    );
    let message = if host_local {
        format!(
            "`{request_type}` uses this host's credentials; only the desktop app on this host may send it"
        )
    } else {
        format!("`{request_type}` requires write capability; this connection is view-only")
    };
    Some(WsReply::err(id, WsErrorCode::Forbidden, message))
}
