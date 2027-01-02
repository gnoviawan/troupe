//! Per-connection state and the read loop's per-frame dispatch (AD-19).
//!
//! [`ConnState`] is owned by the read loop: the authed flag, identity and
//! capabilities change only there, so the loop evaluates the pre-auth gate and
//! the capability check itself and hands the request to the executor already
//! validated. Request tasks share only the [`Subscriptions`] (short,
//! never-awaited locks) and the cloneable [`HandlerEnv`].

use std::sync::OnceLock;

use troupe_protocol::ws::{AcpAuthenticateReply, DeviceAuthCapabilities};

use crate::web::auth::principal::{state_refusal, DevicePrincipal, RemoteAuth, AUTH_STATUS_REQUEST, DEVICE_PENDING_CODE, DEVICE_PENDING_MESSAGE, DEVICE_REVOKED_CODE, DEVICE_REVOKED_MESSAGE};
use crate::web::presence::PresenceGuard;

use super::super::*;
use super::executor::{entity_key, KeyedExecutor, MAX_INFLIGHT_REQUESTS};
use super::outbound::OutboundSender;

/// The `(session, client)` registrations a connection made through `subscribe`
/// / `open_persisted_session` / `recover_session_snapshot`, released on
/// disconnect. Shared between request tasks and the cleanup; every method
/// takes the lock briefly and never across an await.
#[derive(Default)]
pub(crate) struct Subscriptions {
    entries: parking_lot::Mutex<Vec<(String, ClientId)>>,
}

impl Subscriptions {
    /// This connection's current registrations for `session_id`.
    pub(crate) fn clients_for(&self, session_id: &str) -> Vec<ClientId> {
        self.entries
            .lock()
            .iter()
            .filter(|(sid, _)| sid == session_id)
            .map(|(_, client_id)| *client_id)
            .collect()
    }

    /// Record `client_id` for `session_id` and drop the `prior` registrations
    /// of that session; returns the dropped ids, which the caller unsubscribes.
    pub(crate) fn replace(
        &self,
        session_id: &str,
        prior: &[ClientId],
        client_id: ClientId,
    ) -> Vec<ClientId> {
        let mut entries = self.entries.lock();
        let mut dropped = Vec::new();
        entries.retain(|(sid, cid)| {
            let stale = sid == session_id && prior.contains(cid);
            if stale {
                dropped.push(*cid);
            }
            !stale
        });
        entries.push((session_id.to_string(), client_id));
        dropped
    }

    /// Forget every registration of `session_id`; returns the ids to
    /// unsubscribe.
    pub(crate) fn remove_session(&self, session_id: &str) -> Vec<ClientId> {
        let mut entries = self.entries.lock();
        let mut removed = Vec::new();
        entries.retain(|(sid, cid)| {
            let hit = sid == session_id;
            if hit {
                removed.push(*cid);
            }
            !hit
        });
        removed
    }

    /// Take every registration (connection teardown).
    pub(crate) fn take_all(&self) -> Vec<(String, ClientId)> {
        std::mem::take(&mut *self.entries.lock())
    }

    #[cfg(test)]
    pub(crate) fn is_empty(&self) -> bool {
        self.entries.lock().is_empty()
    }

    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.entries.lock().len()
    }
}

/// Everything the read loop knows about its connection.
pub(in crate::web::ws) struct ConnState {
    /// Set once by a successful `authenticate`.
    pub(in crate::web::ws) authed: bool,
    /// The validated `authenticate` identity (AD-4). Shared with every
    /// request task through [`HandlerEnv`]; set once, by `authenticate`.
    pub(in crate::web::ws) identity: Arc<OnceLock<ClientIdentity>>,
    pub(in crate::web::ws) browser_principal: Arc<OnceLock<String>>,
    /// Capabilities resolved at `authenticate`, plus the connection's id.
    pub(in crate::web::ws) access: ConnectionAccess,
    /// The device principal recorded by `authenticate`, distinct from the
    /// tab-scoped client instance id.
    pub(in crate::web::ws) principal: Option<DevicePrincipal>,
    /// Shared with post-auth request handlers (first authenticate wins).
    pub(in crate::web::ws) principal_shared: Arc<OnceLock<DevicePrincipal>>,
    /// Shared in-memory registry of a signed-device socket.
    pub(in crate::web::ws) remote_auth: Option<Arc<RemoteAuth>>,
    /// Registered subscriptions, shared with request tasks and the cleanup.
    pub(in crate::web::ws) subscriptions: Arc<Subscriptions>,
    /// Targeted revocation signal registered for a signed device socket.
    pub(in crate::web::ws) device_cancellation: tokio_util::sync::CancellationToken,
    /// Removes that registration when the connection state drops.
    pub(in crate::web::ws) device_cancellation_registration: Option<crate::web::auth::principal::DeviceSocketRegistration>,
    /// Woken when the owner turns "Allow full control" off while this remote
    /// socket holds write through it.
    pub(in crate::web::ws) remote_writes_cancellation: tokio_util::sync::CancellationToken,
    /// Removes that registration when the connection state drops.
    pub(in crate::web::ws) remote_writes_registration: Option<crate::web::remote_writes::WriteSocketRegistration>,
    /// Device presence, held for the connection's life: dropped with the read
    /// loop, so presence goes away exactly when the connection does.
    presence: Option<PresenceGuard>,
    pub(super) challenge: Option<crate::web::auth::challenge::Challenge>,
    /// Removes this signed socket from pairing-notice delivery on teardown.
    pub(in crate::web::ws) trust_registration: Option<crate::web::auth::pairing::TrustSocketRegistration>,
    /// Removes this host-local socket from the pre-activation trust registry.
    pub(in crate::web::ws) host_local_trust_registration: Option<crate::web::auth::pairing::HostLocalTrustRegistration>,
}

impl ConnState {
    pub(in crate::web::ws) fn new(
        access: ConnectionAccess,
        subscriptions: Arc<Subscriptions>,
    ) -> Self {
        Self {
            authed: false,
            identity: Arc::new(OnceLock::new()),
            browser_principal: Arc::new(OnceLock::new()),
            access,
            principal: None,
            principal_shared: Arc::new(OnceLock::new()),
            remote_auth: None,
            subscriptions,
            device_cancellation: tokio_util::sync::CancellationToken::new(),
            device_cancellation_registration: None,
            remote_writes_cancellation: tokio_util::sync::CancellationToken::new(),
            remote_writes_registration: None,
            presence: None,
            challenge: None,
            trust_registration: None,
            host_local_trust_registration: None,
        }
    }

    #[cfg(test)]
    pub(in crate::web::ws) fn set_challenge(
        &mut self,
        challenge: crate::web::auth::challenge::Challenge,
    ) {
        self.challenge = Some(challenge);
    }

    /// A connection that already passed `authenticate` (tests that skip the
    /// handshake).
    #[cfg(test)]
    pub(in crate::web::ws) fn authenticated(access: ConnectionAccess) -> Self {
        let mut conn = Self::new(access, Arc::new(Subscriptions::default()));
        conn.authed = true;
        conn
    }
}

/// What a request handler needs from the host, cloned into each request task.
#[derive(Clone)]
pub(in crate::web::ws) struct HandlerEnv {
    pub(in crate::web::ws) acp: Arc<AcpManager>,
    pub(in crate::web::ws) relay: Arc<WsRelaySink>,
    pub(in crate::web::ws) registry: Arc<ProjectRegistry>,
    pub(in crate::web::ws) pty: Arc<PtyManager>,
    pub(in crate::web::ws) history_mode: HistoryMode,
    pub(in crate::web::ws) acp_catalog: Option<Arc<crate::acp::AcpCatalogService>>,
    pub(in crate::web::ws) acp_install: Option<Arc<crate::acp::install::AcpInstallService>>,
    pub(in crate::web::ws) store: Option<Arc<WebStore>>,
    /// The connection's authenticated identity; empty until `authenticate`
    /// succeeds (request tasks only run after it).
    pub(in crate::web::ws) identity: Arc<OnceLock<ClientIdentity>>,
    /// The device/host principal resolved by authenticate.
    pub(in crate::web::ws) principal: Arc<OnceLock<DevicePrincipal>>,
    /// The host runtime that lazily retains the shared remote-device authenticator.
    pub(in crate::web::ws) connections: crate::web::connection_runtime::ConnectionRuntime,
    /// Signed-state dir carried by a legacy token gate when the runtime has none.
    pub(in crate::web::ws) remote_auth_dir: Option<std::path::PathBuf>,
    pub(in crate::web::ws) browser_principal: Arc<OnceLock<String>>,
    /// The carrier the connection arrived on (the desktop's `store_*` requests
    /// claim the pending plugin-store import).
    pub(in crate::web::ws) carrier: Carrier,
    pub(in crate::web::ws) web_auth: Option<Arc<WebAuth>>,
    /// This connection's outbound queue.
    pub(in crate::web::ws) out_tx: OutboundSender,
    pub(in crate::web::ws) subscriptions: Arc<Subscriptions>,
    /// Attributes ticket answers (first-wins) to this connection.
    pub(in crate::web::ws) connection_id: ClientId,
    /// The access a Troupe Connect device would enroll with on this
    /// connection (the host-wide write switch and policy): a view-only
    /// ceiling refuses `devices.request_changes`.
    pub(in crate::web::ws) connect_access_ceiling: crate::web::auth::registry::Access,
}

impl HandlerEnv {
    pub(in crate::web::ws) fn new(
        state: &AppState,
        out_tx: OutboundSender,
        conn: &ConnState,
    ) -> Self {
        Self {
            acp: Arc::clone(&state.acp),
            relay: Arc::clone(&state.relay),
            registry: Arc::clone(&state.registry),
            pty: Arc::clone(&state.pty),
            history_mode: state.history_mode,
            acp_catalog: state.acp_catalog.clone(),
            acp_install: state.acp_install.clone(),
            store: state.store.clone(),
            identity: Arc::clone(&conn.identity),
            principal: Arc::clone(&conn.principal_shared),
            connections: state.connections.clone(),
            remote_auth_dir: state
                .web_auth
                .as_ref()
                .and_then(|auth| auth.challenge_dir.get().cloned()),
            browser_principal: Arc::clone(&conn.browser_principal),
            carrier: conn.access.carrier(),
            web_auth: state.web_auth.clone(),
            out_tx,
            subscriptions: Arc::clone(&conn.subscriptions),
            connection_id: conn.access.connection_id(),
            connect_access_ceiling: conn.access.legacy_token_access(),
        }
    }

    /// Open the shared remote-device authenticator when a trust operation
    /// needs it. The runtime retains that service for the host lifetime.
    pub(in crate::web::ws) fn remote_auth(&self) -> Option<Arc<RemoteAuth>> {
        self.connections.remote_auth().or_else(|| {
            self.remote_auth_dir
                .clone()
                .and_then(|dir| RemoteAuth::shared(dir).ok())
        })
    }

    /// The state directory a trust registration belongs to, without opening it.
    pub(in crate::web::ws) fn remote_auth_state_dir(&self) -> Option<std::path::PathBuf> {
        self.connections
            .remote_auth_dir()
            .cloned()
            .or_else(|| self.remote_auth_dir.clone())
    }
}

/// The registry-backed device gate. It runs before capabilities on every
/// post-auth request: a device that authenticated while pending keeps the
/// approval-only channel until it authenticates again, and an approved device
/// is refused on the first request after its registry entry loses approval.
fn device_gate_reply(request: &WsRequest, conn: &ConnState) -> Option<WsReply> {
    let (device_id, _, authenticated_approval) = conn.principal.as_ref()?.signed_device()?;
    let auth = conn.remote_auth.as_ref()?;
    let state = auth.live_state(device_id);
    if request.type_ == AUTH_STATUS_REQUEST {
        if matches!(
            state,
            crate::web::auth::principal::LiveDeviceState::Approved
                | crate::web::auth::principal::LiveDeviceState::Pending
        ) {
            return Some(match auth.status_payload(device_id) {
                Ok(payload) => WsReply::ok(request.id.clone(), Some(payload)),
                Err(_) => WsReply::err_with_code(request.id.clone(), DEVICE_REVOKED_CODE, DEVICE_REVOKED_MESSAGE),
            });
        }
        let (code, message) = state_refusal(state).unwrap_or((DEVICE_REVOKED_CODE, DEVICE_REVOKED_MESSAGE));
        return Some(WsReply::err_with_code(request.id.clone(), code, message));
    }
    if let Some((code, message)) = state_refusal(state) {
        return Some(WsReply::err_with_code(request.id.clone(), code, message));
    }
    if matches!(authenticated_approval, crate::web::auth::registry::Approval::Pending) {
        return Some(WsReply::err_with_code(
            request.id.clone(),
            DEVICE_PENDING_CODE,
            DEVICE_PENDING_MESSAGE,
        ));
    }
    None
}

/// Route one text frame. Pre-auth, only `authenticate` is served (inline: it
/// awaits nothing slow). Post-auth the frame is validated here — the
/// required-capability check runs before any handler — and handed to the
/// executor; this function never awaits a handler. Returns `false` once the
/// connection is closing.
pub(in crate::web::ws) async fn dispatch_connection_text(
    text: &str,
    conn: &mut ConnState,
    env: &HandlerEnv,
    exec: &KeyedExecutor,
) -> bool {
    let request: WsRequest = match serde_json::from_str(text) {
        Ok(request) => request,
        Err(error) => {
            return env
                .out_tx
                .reply(WsReply::err(
                    "malformed",
                    WsErrorCode::Unsupported,
                    format!("malformed request frame: {error}"),
                ))
                .await;
        }
    };
    if !conn.authed {
        let reply = pre_auth_reply(&request, conn, env);
        return env.out_tx.reply(reply).await;
    }
    if let Some(reply) = device_gate_reply(&request, conn) {
        return env.out_tx.reply(reply).await;
    }
    // A view-only connection is refused every mutation before any handler
    // runs.
    if let Some(reply) = forbidden_reply(
        &request.id,
        &request.type_,
        &request.payload,
        &conn.access,
        conn.identity.get(),
    ) {
        return env.out_tx.reply(reply).await;
    }
    // The request itself waits its turn behind the `send_prompt` it is meant
    // to stop, which may still be getting ready.
    if request.type_ == "cancel_prompt" {
        if let Ok(stop) = stop_request(&request.payload) {
            env.acp
                .starting_turns()
                .stop(&stop.session_id, stop.turn_id.as_deref());
        }
    }
    // A `kill_agent` would wait behind the Codex sign-in it is meant to end.
    if request.type_ == "kill_agent" {
        super::super::cancel_agent_auth::before_kill(&request.payload, &env.acp);
    }
    let key = entity_key(&request);
    let id = request.id.clone();
    let job_env = env.clone();
    // `http.invoke` replays as this connection's peer, which only the read
    // loop's `ConnState` knows.
    let bridge_peer = (request.type_ == "http.invoke").then(|| conn.access.bridge_peer());
    let submitted = exec.submit(key, async move {
        match bridge_peer {
            Some((peer, proxied)) => {
                let reply = super::super::handle_http_invoke(request.id, &request.payload, &job_env, peer, proxied).await;
                job_env.out_tx.reply(reply).await;
            }
            None => run_request(request, job_env).await,
        }
    });
    if submitted.is_err() {
        warn!(
            target: "termul::web::ws",
            request_id = %id,
            "/ws request refused: too many requests in flight on this connection"
        );
        return env
            .out_tx
            // Not `rate_limited`: the client reads that code as "a prompt turn
            // is already in progress" and silently queues the prompt.
            .reply(WsReply::err(
                id,
                WsErrorCode::Unsupported,
                format!(
                    "too many requests in flight on this connection (limit {MAX_INFLIGHT_REQUESTS})"
                ),
            ))
            .await;
    }
    true
}

/// Execute one validated request and deliver its reply (reliably: queued, or
/// the connection closes). `send_prompt` keeps its fast path: the turn is
/// accepted in order with the session's other requests, but its (long)
/// completion runs on its own task, so `cancel_prompt` queued behind the
/// acceptance is not held for the whole turn.
async fn run_request(request: WsRequest, env: HandlerEnv) {
    if request.type_ == "send_prompt" {
        // `turnId` is the prompt's commandId; `TurnWatermark` is its ledger.
        let payload = match prompt_payload_with_turn_id(&request) {
            Ok(payload) => payload,
            Err(reply) => {
                env.out_tx.reply(reply).await;
                return;
            }
        };
        match accept_send_prompt(request.id, &payload, &env.acp, &env.relay).await {
            Ok(accepted) => {
                let acp = Arc::clone(&env.acp);
                let out_tx = env.out_tx;
                tokio::spawn(async move {
                    let reply = complete_send_prompt(accepted, &acp).await;
                    out_tx.reply(reply).await;
                });
            }
            Err(reply) => {
                env.out_tx.reply(reply).await;
            }
        }
        return;
    }
    // The single admission site: a `commandId` is recorded before the
    // handler runs (after the capability check the read loop already made).
    // Approval refusals stay outside the ledger so a resend is not stuck on
    // the first `APPROVE_NOT_ALLOWED`.
    if let Some(reply) = super::super::dispatch::approve_before_ledger(&request, &env) {
        env.out_tx.reply(reply).await;
        return;
    }
    let reply = execute_request(request, &env).await;
    env.out_tx.reply(reply).await;
}

/// Whether `authenticate` carried the host-local credential
/// (`payload.hostLocalToken`, compared in constant time). A presented but
/// wrong credential is logged, never its value.
fn host_credential_accepted(request: &WsRequest, env: &HandlerEnv) -> bool {
    let presented = request.payload["hostLocalToken"].as_str().unwrap_or("");
    if presented.is_empty() {
        return false;
    }
    let accepted = env
        .web_auth
        .as_deref()
        .is_some_and(|gate| gate.accepts_host_local(presented));
    if !accepted {
        warn!(
            target: "termul::web::ws",
            request_id = %request.id,
            "/ws authenticate presented a host-local credential this host did not issue"
        );
    }
    accepted
}

/// A host-local client is the Rune desktop app. Like the Tauri webview over
/// the desktop carrier, its device takes over the pending import of the
/// retired plugin-store file, here, before its first store request. A failed
/// write leaves the import pending for the next authenticate.
fn claim_desktop_import(store: Option<&Arc<WebStore>>, identity: &ClientIdentity) {
    let Some(store) = store else {
        return;
    };
    if let Err(error) = store.claim_desktop_import(identity, crate::web::store::unix_ms()) {
        warn!(
            target: "termul::web::ws",
            device_id = %ClientIdentity::log_label(&identity.device_id),
            "the desktop device could not take over the retired plugin-store import: {error}"
        );
    }
}

/// The pre-auth gate (AC9): only `authenticate` is allowed; everything else is
/// `unauthorized`.
fn pre_auth_reply(request: &WsRequest, conn: &mut ConnState, env: &HandlerEnv) -> WsReply {
    let id = request.id.clone();
    if request.type_ != "authenticate" {
        return WsReply::err(
            id,
            WsErrorCode::Unauthorized,
            "pre-auth: send an `authenticate` request first",
        );
    }
    let mut payload = request.payload.clone();
    let v2 = payload.get("version").is_some();
    let mut structural = payload.clone();
    if v2 && structural.get("deviceId").is_none() { structural["deviceId"] = json!("pending-signed-device"); }
    if let Err(refusal) = validate_authenticate_handshake(&structural) { return WsReply::err(id, refusal.code, refusal.message); }
    if v2 && payload["version"].as_u64() != Some(2) { return WsReply::err_with_code(id, "AUTH_VERSION", "Unsupported auth version"); }
    if !conn.access.token_auth_allowed() {
        warn!(
            target: "termul::web::ws",
            request_id = %request.id,
            "administrator policy refused remote /ws authenticate"
        );
        return WsReply::err_with_code(
            id,
            crate::web::host_policy::REMOTE_POLICY_OFF_CODE,
            crate::web::host_policy::ADMIN_OFF_MESSAGE,
        );
    }
    let signed = if v2 {
        let legacy_token = env.web_auth.as_deref().map(crate::web::auth::WebAuth::token);
        let legacy_access = conn.access.legacy_token_access();
        let result = conn.challenge.as_mut().ok_or(crate::web::auth::challenge::Error::Unavailable)
            .and_then(|c| c.authenticate_with_legacy_token(&payload, legacy_token, legacy_access));
        match result {
            Ok((device, reply)) => { payload["deviceId"] = json!(device.id); Some((device, reply)) },
            Err(e) => { warn!(code = e.code(), "Signed challenge refused"); return WsReply::err_with_code(id, e.code(), e.code()); }
        }
    } else { None };
    // Handshake checks run FIRST — on gated and ungated hosts alike — so a
    // stale tab learns it must reload even when its token is also wrong. A
    // refusal leaves the connection pre-auth.
    let validated = match validate_authenticate_handshake(&payload) {
        Ok(validated) => validated,
        Err(refusal) => {
            warn!(
                target: "termul::web::ws",
                request_id = %request.id,
                check = refusal.check,
                code = refusal.code.as_str(),
                "/ws authenticate refused (handshake check failed)"
            );
            return WsReply::err(id, refusal.code, refusal.message);
        }
    };
    // CAP-1 interim (Story 1): when the server runs gated, validate the
    // presented token in constant time BEFORE marking authed. A wrong/absent
    // token is refused `unauthorized`; the connection stays pre-auth and open so
    // the client may retry. Ungated servers (`web_auth: None`) accept any token
    // once the handshake checks pass.
    if let Some(gate) = env.web_auth.as_deref().filter(|_| !v2) {
        let presented = request.payload["token"].as_str().unwrap_or("");
        if !gate.accepts(presented) {
            // Durable boundary event (AGENTS.md logging policy). NEVER log the
            // presented token — only that the gate refused.
            warn!(
                target: "termul::web::ws",
                request_id = %request.id,
                token_presented = !presented.is_empty(),
                "web auth gate refused /ws authenticate (invalid or missing token)"
            );
            return WsReply::err(
                id,
                WsErrorCode::Unauthorized,
                "invalid or missing auth token",
            );
        }
    }
    // The desktop app proves itself with the host-local credential. It is the
    // operator, not a remote device, so it gets no compat row and a revoked
    // row under its device id cannot lock it out.
    let host_credential = host_credential_accepted(request, env);
    let mut compat_credential = None;
    if !v2 && env.web_auth.is_some() && !conn.access.direct_desktop(host_credential) {
        let auth = conn
            .challenge
            .as_ref()
            .map(|challenge| challenge.remote_auth())
            .or_else(|| env.remote_auth());
        if let Some(auth) = auth {
            let _ = auth.refresh();
            match auth.enroll_compat_device(
                &validated.device_id,
                conn.access.legacy_token_access(),
                crate::web::auth::challenge::now(),
                conn.access.remote_policy(),
            ) {
                Ok(Some(enrollment)) => compat_credential = Some(enrollment.credential),
                Ok(None) => {}
                Err(crate::web::auth::pairing::Error::Revoked) => {
                    warn!(
                        target: "termul::web::ws",
                        request_id = %request.id,
                        device_id = %ClientIdentity::log_label(&validated.device_id),
                        "compat device revocation refused legacy /ws authenticate"
                    );
                    return WsReply::err(id, WsErrorCode::Unauthorized, "invalid or missing auth token");
                }
                Err(_) => {
                    warn!(
                        target: "termul::web::ws",
                        request_id = %request.id,
                        device_id = %ClientIdentity::log_label(&validated.device_id),
                        "compat device enrollment failed; legacy /ws authenticate continues"
                    );
                }
            }
        }
    }
    info!(
        target: "termul::web::ws",
        request_id = %request.id,
        device_id = %ClientIdentity::log_label(&validated.device_id),
        client_instance_id = %ClientIdentity::log_label(&validated.client_instance_id),
        "/ws connection authenticated"
    );
    // Capabilities are resolved ONCE, here (carrier + deployment flags + peer
    // + the host-local credential), and the device joins presence. A signed
    // v2 authenticate may carry the credential; it is not part of the device
    // signature. `grant` still admits it only for a direct loopback peer.
    conn.access.grant(host_credential);
    let pending_signed = signed.as_ref().is_some_and(|(device, _)| {
        matches!(device.approval, crate::web::auth::registry::Approval::Pending)
    });
    let limited = signed.as_ref().is_some_and(|(device, _)| {
        matches!(device.access, crate::web::auth::registry::Access::ViewOnly) || pending_signed
    });
    conn.access.restrict_signed_device(limited, host_credential);
    let caps = conn.access.capabilities();
    // A signed socket stays a device even when it also proved host-local.
    // Host-local is a capability (`caps.host_local`), not a replacement
    // principal: approval polling and revocation still see the device.
    let principal = if let Some((device, _)) = &signed {
        DevicePrincipal::Device {
            device_id: device.id.clone(),
            access: device.access.clone(),
            approval: device.approval.clone(),
        }
    } else if caps.host_local || conn.access.carrier() == Carrier::Ipc {
        DevicePrincipal::HostLocal { device_id: validated.device_id.clone() }
    } else {
        DevicePrincipal::Legacy { device_id: validated.device_id.clone() }
    };
    let _ = conn.principal_shared.set(principal.clone());
    conn.principal = Some(principal);
    if signed.is_some() {
        conn.remote_auth = conn.challenge.as_ref().map(|challenge| challenge.remote_auth());
        if let (Some(auth), Some((device, _))) = (conn.remote_auth.clone(), signed.as_ref()) {
            conn.device_cancellation_registration = Some(auth.register_device_cancellation(
                conn.access.connection_id().to_string(),
                device.id.clone(),
                conn.device_cancellation.clone(),
            ));
            // A decline (or renewal) of the request to make changes that
            // committed between reading this device and registering the
            // socket missed it; wake it so it reconnects (1012) and its reply
            // carries the request state that is current now.
            if crate::web::auth::devices::change_request_moved(&auth, device) {
                conn.device_cancellation.cancel();
            }
        }
    }
    if conn.access.write_follows_remote_writes() {
        conn.remote_writes_registration = Some(crate::web::remote_writes::register_write_socket(
            conn.remote_writes_cancellation.clone(),
        ));
    }
    let trust_principal = conn.principal.as_ref().cloned();
    if let Some(principal) = trust_principal {
        match principal {
            DevicePrincipal::HostLocal { .. } => {
                if let Some(dir) = env.remote_auth_state_dir() {
                    conn.host_local_trust_registration = Some(
                        crate::web::auth::pairing::register_host_local_socket(
                            dir,
                            conn.access.connection_id().to_string(),
                            principal,
                            env.out_tx.clone(),
                        ),
                    );
                }
            }
            DevicePrincipal::Device { .. } => {
                if let Some(auth) = conn.remote_auth.clone() {
                    conn.trust_registration = auth.register_trust_socket(
                        conn.access.connection_id().to_string(),
                        principal,
                        env.out_tx.clone(),
                    );
                }
            }
            DevicePrincipal::Legacy { .. } => {}
        }
    }
    let principal = if !caps.write {
        "remote-read-only"
    } else if caps.host_local {
        "host-local"
    } else if env.web_auth.is_some() {
        "host-token"
    } else {
        "host-ungated"
    };
    let _ = env.browser_principal.set(principal.to_string());
    if conn.access.capabilities().host_local {
        claim_desktop_import(env.store.as_ref(), &validated);
    }
    if !pending_signed {
        conn.presence = Some(
            env.relay
                .presence()
                .register(&validated, conn.access.carrier()),
        );
    }
    // First authenticate wins; the connection is authed from here on.
    let _ = conn.identity.set(validated);
    conn.authed = true;
    if let Some((_, mut reply)) = signed {
        reply.capabilities = DeviceAuthCapabilities { write: caps.write, host_local: caps.host_local };
        reply.history_mode = Some(env.history_mode);
        reply.runtime_policy = Some(resolved_runtime_policy());
        reply.protocol_version = Some(WS_PROTOCOL_VERSION);
        return ok_with_payload(id, &reply);
    }
    ok_with_payload(
        id,
        &AcpAuthenticateReply {
            history_mode: Some(env.history_mode),
            runtime_policy: Some(resolved_runtime_policy()),
            protocol_version: Some(WS_PROTOCOL_VERSION),
            credential: compat_credential,
        },
    )
}
