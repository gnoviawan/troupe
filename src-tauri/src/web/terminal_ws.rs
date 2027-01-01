//! Dedicated interactive terminal websocket.
//!
//! This endpoint intentionally stays separate from the ACP relay. A fresh
//! connection is never implicitly authed: it must send
//! `authenticate{protocolVersion, deviceId, clientInstanceId, token?}` before
//! any other request, gated or not. The version/identity checks run first
//! (`PROTOCOL_VERSION_MISMATCH` / `INVALID_CLIENT_IDENTITY`); then, when the
//! server runs with the web auth gate (`AppState.web_auth = Some` — public
//! bind or explicit token, see `web::auth::resolve`), the token must match.
//! Every pre-auth op is refused with the single generic `UNAUTHORIZED` and
//! spawns no PTY; an ungated server accepts any token once the handshake
//! checks pass. Beyond the connection gate, all operations are
//! project-scoped: a connection may only interact with terminals whose
//! `project_id` it has been authorized for via spawn or explicit attach.

use parking_lot::RwLock;
use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;

use axum::extract::ws::{Message, WebSocketUpgrade};
use axum::extract::{ConnectInfo, State};
use axum::response::IntoResponse;
use futures_util::{Sink, SinkExt, Stream, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;
use std::time::Duration;
use tracing::{info, warn};
use troupe_protocol::terminal::{
    DataTag, TerminalGapTag, WebTerminalDataFrame, WebTerminalErrReply, WebTerminalGapFrame,
    WebTerminalOkReply,
};
use troupe_protocol::{False, True};

use crate::pty::manager::{PtyManager, SpawnOptions};
use crate::web::auth::principal::{state_refusal, DevicePrincipal, RemoteAuth, AUTH_STATUS_REQUEST, DEVICE_PENDING_CODE, DEVICE_PENDING_MESSAGE, DEVICE_REVOKED_CODE, DEVICE_REVOKED_MESSAGE};
use crate::web::capabilities::{terminal_request_is_view, Capabilities, CapabilityPolicy, Carrier};
use crate::web::connection_runtime::{send_going_away, SocketLease};
use crate::web::keepalive::{PING_INTERVAL, PING_PAYLOAD};
use crate::web::presence::PresenceGuard;
use crate::web::ws::{validate_authenticate_handshake, AppState, ClientIdentity};

const MAX_RECONNECT_FRAMES: usize = 64;
/// #851: sequential per-connection id source for the size-owner marker.
static NEXT_CONNECTION_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Request {
    id: String,
    #[serde(rename = "type")]
    type_: String,
    #[serde(default)]
    payload: Value,
    /// The client-minted `commandId` (AD-5) of a ledgered request (`spawn`,
    /// `write`, `kill`, `rotate_claim`, `revoke_claim`); absent = today's
    /// behavior. See [`commands`].
    #[serde(default)]
    command_id: Option<String>,
}

mod command_editor;
mod commands;
mod visibility;
pub use visibility::HostVisibility;

/// The peer address (`ConnectInfo`) feeds the connection's capabilities,
/// resolved at `authenticate`; the router MUST be served with
/// `into_make_service_with_connect_info::<SocketAddr>()`.
pub async fn terminal_ws_upgrade(
    ws: WebSocketUpgrade,
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: axum::http::HeaderMap,
) -> impl IntoResponse {
    // Joins the host shutdown before the handler returns, so the host's drain
    // cannot miss a socket whose upgrade is still completing.
    let lease = state.connections.shutdown.admit();
    let proxied = crate::web::capabilities::names_a_proxy(&headers);
    let rate_peer = crate::web::capabilities::rate_limit_peer(
        peer,
        &headers,
        state.connections.cloudflared_tunnel_active(),
    );
    let peer = crate::web::capabilities::effective_peer(peer, &headers);
    ws.on_upgrade(move |socket| serve_socket(lease, socket, state, peer, proxied, rate_peer))
}

/// Serve an upgraded socket under its shutdown `lease`: [`run`] until it ends,
/// or until the host's drain bound forces an abort.
async fn serve_socket<S>(
    lease: SocketLease,
    socket: S,
    state: AppState,
    peer: SocketAddr,
    proxied: bool,
    rate_peer: String,
) where
    S: Stream<Item = Result<Message, axum::Error>>
        + Sink<Message, Error = axum::Error>
        + Send
        + 'static,
{
    let stop = lease.stop_token();
    lease.run(run(socket, state, peer, proxied, rate_peer, stop)).await;
}

/// The write half: forwards queued frames to the socket and emits keepalive
/// Pings. A host stop jumps the queue (`Close(1001)`, bounded by the close
/// drain timeout) and ends the loop, even while a send to a peer that stopped
/// reading is pending.
async fn write_loop<K>(
    mut sink: K,
    mut rx: mpsc::Receiver<Message>,
    stop: CancellationToken,
    force_close: CancellationToken,
) where
    K: Sink<Message, Error = axum::Error> + Unpin,
{
    let mut ping = tokio::time::interval(PING_INTERVAL);
    // Steady, not bursty: if a slow client stalls the write loop, do not
    // ping-storm it on recovery; delay missed ticks to the next period.
    ping.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    // Discard the immediate first tick so the first keepalive lands one full
    // interval after connect. A fresh connection needs no keepalive yet.
    ping.tick().await;
    loop {
        // The keepalive arm precedes the queue: a queue that never empties
        // must not starve it, or an otherwise healthy busy peer still looks
        // idle to the proxies in the network path.
        let (message, keepalive) = tokio::select! {
            biased;
            () = stop.cancelled() => break,
            () = force_close.cancelled() => return,
            _ = ping.tick() => (Message::Ping(PING_PAYLOAD.to_vec().into()), true),
            message = rx.recv() => match message {
                Some(message) => (message, false),
                None => return,
            },
        };
        let closing = matches!(message, Message::Close(_));
        let sent = tokio::select! {
            biased;
            () = stop.cancelled() => break,
            () = force_close.cancelled() => return,
            sent = sink.send(message) => sent,
        };
        if let Err(error) = sent {
            if keepalive {
                tracing::debug!("[terminal-ws] keepalive ping failed to send: {error}");
            }
            return;
        }
        if closing {
            return;
        }
    }
    send_going_away(&mut sink).await;
}

/// Close a terminal socket woken by its device cancellation token: 1012 when
/// the device's access changed, otherwise the 4001 revoked close.
async fn close_woken_terminal(
    tx: &mpsc::Sender<Message>,
    force_close: &CancellationToken,
    remote_auth: Option<&RemoteAuth>,
    principal: Option<&DevicePrincipal>,
) {
    let (code, reason) = crate::web::auth::devices::device_wake_close(remote_auth, principal);
    close_device_terminal(tx, force_close, code, reason).await;
}

/// The connection's "Allow full control" wake token, if it registered one.
fn remote_writes_wake(ctx: &ConnectionContext) -> Option<CancellationToken> {
    ctx.remote_writes_cancellation.as_ref().map(|(token, _)| token.clone())
}

/// Resolve when `token` is cancelled; never without one.
async fn wait_for(token: Option<CancellationToken>) {
    match token {
        Some(token) => token.cancelled().await,
        None => std::future::pending::<()>().await,
    }
}

/// How a pending request's wait ended: served, woken by the device's
/// cancellation token, or closed by the live-state watchdog with its close.
enum PendingOutcome<T> {
    Served(T),
    Woken,
    Watched(u16, &'static str),
}

/// Owned identity of a signed device socket for the live-state watchdog.
struct SignedDeviceWatch {
    auth: Arc<RemoteAuth>,
    device_id: String,
    access: crate::web::auth::registry::Access,
    approval: crate::web::auth::registry::Approval,
}

impl SignedDeviceWatch {
    fn close(&self) -> Option<(u16, &'static str)> {
        crate::web::auth::devices::device_watch_close(&self.auth, &self.device_id, &self.access, &self.approval)
    }
}

fn signed_device_watch(
    principal: Option<&DevicePrincipal>,
    remote_auth: Option<&Arc<RemoteAuth>>,
) -> Option<SignedDeviceWatch> {
    let (device_id, access, approval) = principal?.signed_device()?;
    Some(SignedDeviceWatch {
        auth: remote_auth?.clone(),
        device_id: device_id.to_string(),
        access: access.clone(),
        approval: approval.clone(),
    })
}

/// Send the watchdog's close: the 4001 revoked close, or the 1012 reconnect
/// close for an access change. Either way the writer gets a bounded interval
/// to flush what was already ahead of it before the teardown is forced, so a
/// peer that stops reading cannot keep the device's attachments alive.
async fn close_watched_terminal(
    tx: &mpsc::Sender<Message>,
    force_close: &CancellationToken,
    code: u16,
    reason: &'static str,
) {
    if code == crate::web::auth::devices::DEVICE_ACCESS_CHANGED_CLOSE_CODE {
        info!("[terminal-ws] signed socket closing so the device reconnects with its changed access");
    }
    close_device_terminal(tx, force_close, code, reason).await;
}

async fn close_device_terminal(
    tx: &mpsc::Sender<Message>,
    force_close: &CancellationToken,
    code: u16,
    reason: &'static str,
) {
    let close = axum::extract::ws::CloseFrame {
        code,
        reason: reason.into(),
    };
    let admitted = tokio::time::timeout(
        Duration::from_millis(500),
        tx.send(Message::Close(Some(close))),
    )
    .await;
    if admitted.is_ok() {
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    force_close.cancel();
}

async fn run<S>(
    socket: S,
    state: AppState,
    peer: SocketAddr,
    proxied: bool,
    rate_peer: String,
    stop: CancellationToken,
)
where
    S: Stream<Item = Result<Message, axum::Error>>
        + Sink<Message, Error = axum::Error>
        + Send
        + 'static,
{
    let (sink, mut stream) = socket.split();
    let (tx, rx) = mpsc::channel::<Message>(MAX_RECONNECT_FRAMES);
    let force_close = CancellationToken::new();

    let write_task = tokio::spawn(write_loop(sink, rx, stop.clone(), force_close.clone()));

    // Per-connection authorization: terminal IDs this socket may operate on,
    // with the claim generation captured at spawn/attach.
    // Shared with the event-forwarding task so it can see updates.
    let authorized: Arc<RwLock<HashMap<String, Option<u64>>>> =
        Arc::new(RwLock::new(HashMap::new()));
    // #851: per-connection client id (opaque, sequential) — identifies the
    // connection for the "single size owner" (last writer wins) marker and
    // logs. Never exposed to the peer.
    let client_id = format!(
        "termconn-{}",
        NEXT_CONNECTION_ID.fetch_add(1, Ordering::Relaxed)
    );
    // Per-terminal output forwarding tasks.
    let attachments: HashMap<String, Attachment> = HashMap::new();

    if state.web_auth.is_some() {
        info!("[terminal-ws] client connected (web auth gate ON — token + handshake required)");
    } else {
        info!("[terminal-ws] client connected (ungated — handshake required)");
    }

    let attaching = command_editor::AttachRegistry::default();
    let event_task = command_editor::spawn_event_forwarder(
        tx.clone(),
        state.terminal_events.subscribe(),
        authorized.clone(),
        attaching.clone(),
        Some(state.pty.clone()),
    );

    let capability_policy =
        CapabilityPolicy::for_connection(Carrier::TerminalWs, peer, &state).through_proxy(proxied);
    let challenge_dir = state
        .connections
        .remote_auth_dir()
        .cloned()
        .or_else(|| state.web_auth.as_ref().and_then(|auth| auth.challenge_dir.get().cloned()));
    let challenge = match challenge_dir {
        Some(dir) => match crate::web::auth::challenge::Challenge::new_for_peer(
            dir.clone(),
            "terminal/ws",
            rate_peer,
            peer,
            capability_policy.flags,
            capability_policy.remote_policy,
        ) {
            Ok(c) => {
                let frame = troupe_protocol::terminal::WebTerminalFrame::AuthChallenge(troupe_protocol::terminal::WebTerminalAuthChallenge { kind: troupe_protocol::terminal::TerminalAuthChallengeTag, payload: serde_json::from_value(c.payload()).expect("valid challenge") });
                if tx.send(Message::Text(serde_json::to_string(&frame).expect("serialize challenge").into())).await.is_err() { event_task.abort(); write_task.abort(); return; }
                Some(c)
            },
            Err(_) => { warn!("Signed terminal challenge unavailable"); None }
        },
        None => None,
    };
    let ctx = ConnectionContext {
        challenge,
        authorized: authorized.clone(),
        attaching,
        attachments,
        principal: None,
        device_cancellation: None,
        remote_writes_cancellation: None,
        remote_auth: None,
        // Every connection starts un-authed, gated or not; only a valid
        // `authenticate` handshake flips it.
        authed: false,
        identity: None,
        // Capabilities are resolved ONCE, at `authenticate`.
        capabilities: Capabilities::none(Carrier::TerminalWs),
        capability_policy,
        presence: None,
        visibility: None,
        // #851: opaque per-connection id for the size-owner marker.
        client_id,
    };
    // Owns the connection's context and event task so every way out of this
    // function (the loop ending, or the future being dropped when the host's
    // drain aborts a straggler) aborts the forwarders and releases each
    // attachment exactly once.
    let mut session = SessionTeardown {
        ctx,
        state: state.clone(),
        event_task,
    };

    let mut device_state_watch = tokio::time::interval(Duration::from_secs(1));
    device_state_watch.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    device_state_watch.tick().await;
    let route_dir = session.ctx.challenge.as_ref().map(|c| c.remote_auth().dir().to_path_buf()).unwrap_or_default();
    let mut routes = crate::web::auth::routes::subscribe(&route_dir);
    loop {
        // A host stop ends the loop even while a request is being served; the
        // write half sends the `Close(1001)`. A targeted revocation or the
        // one-second live-state watchdog ends only this device connection.
        let revoked = session
            .ctx
            .device_cancellation
            .as_ref()
            .map(|(token, _)| token.clone());
        let writes_off = remote_writes_wake(&session.ctx);
        let frame = tokio::select! {
            biased;
            () = stop.cancelled() => break,
            () = async {
                if let Some(token) = revoked {
                    token.cancelled().await;
                } else {
                    std::future::pending::<()>().await;
                }
            } => {
                close_woken_terminal(&tx, &force_close, session.ctx.remote_auth.as_deref(), session.ctx.principal.as_ref()).await;
                break;
            }
            () = wait_for(writes_off) => {
                info!("[terminal-ws] remote socket closing so it reconnects after Allow full control turned off");
                close_device_terminal(&tx, &force_close, crate::web::auth::devices::DEVICE_ACCESS_CHANGED_CLOSE_CODE, crate::web::auth::devices::DEVICE_ACCESS_CHANGED_REASON).await;
                break;
            }
            _ = device_state_watch.tick() => {
                let close = signed_device_watch(session.ctx.principal.as_ref(), session.ctx.remote_auth.as_ref())
                    .and_then(|watch| watch.close());
                if let Some((code, reason)) = close {
                    close_watched_terminal(&tx, &force_close, code, reason).await;
                    break;
                }
                continue;
            }
            changed = routes.changed() => {
                if changed.is_err() { break; }
                let payload = troupe_protocol::ws::RoutesChanged { routes: routes.borrow_and_update().clone() };
                if crate::web::auth::routes::permitted(session.ctx.principal.as_ref(), session.ctx.remote_auth.as_deref()) {
                    let event = troupe_protocol::terminal::WebTerminalRoutesChanged { kind: Default::default(), payload };
                    if tx.send(Message::Text(serde_json::to_string(&event).expect("route event serializes").into())).await.is_err() { break; }
                }
                continue;
            }
            frame = stream.next() => match frame {
                Some(frame) => frame,
                None => break,
            },
        };
        let Ok(message) = frame else { break };
        let Message::Text(text) = message else {
            continue;
        };
        let request = match serde_json::from_str::<Request>(&text) {
            Ok(request) => request,
            Err(error) => {
                let _ = send_error(&tx, "malformed", "VALIDATION_ERROR", error.to_string()).await;
                continue;
            }
        };
        // Owned copy of the device, authenticated access and approval, so the
        // pending loop's watchdog runs the same check while `serve` borrows
        // the context (and possibly blocks in a send).
        let device_watch = signed_device_watch(session.ctx.principal.as_ref(), session.ctx.remote_auth.as_ref());
        let revoked = session
            .ctx
            .device_cancellation
            .as_ref()
            .map(|(token, _)| token.clone());
        let writes_off = remote_writes_wake(&session.ctx);
        // Owned copies for the close after `serve`, which borrows the context.
        let wake_identity = (session.ctx.remote_auth.clone(), session.ctx.principal.clone());
        let serve = command_editor::serve_request(request, &state, &tx, &mut session.ctx, &stop);
        tokio::pin!(serve);
        let outcome = loop {
            tokio::select! {
                biased;
                () = async {
                    if let Some(token) = revoked.clone() {
                        token.cancelled().await;
                    } else {
                        std::future::pending::<()>().await;
                    }
                } => break PendingOutcome::Woken,
                () = wait_for(writes_off.clone()) => break PendingOutcome::Watched(
                    crate::web::auth::devices::DEVICE_ACCESS_CHANGED_CLOSE_CODE,
                    crate::web::auth::devices::DEVICE_ACCESS_CHANGED_REASON,
                ),
                _ = device_state_watch.tick() => {
                    if let Some((code, reason)) = device_watch.as_ref().and_then(SignedDeviceWatch::close) {
                        break PendingOutcome::Watched(code, reason);
                    }
                }
                result = &mut serve => break PendingOutcome::Served(result),
            }
        };
        let result = match outcome {
            PendingOutcome::Served(result) => result,
            PendingOutcome::Woken => {
                close_woken_terminal(&tx, &force_close, wake_identity.0.as_deref(), wake_identity.1.as_ref()).await;
                break;
            }
            PendingOutcome::Watched(code, reason) => {
                close_watched_terminal(&tx, &force_close, code, reason).await;
                break;
            }
        };
        if result.is_none() {
            break;
        }
    }

    // Cleanup: abort all output forwarding tasks. PTYs are preserved.
    drop(session);
    info!(
        "[terminal-ws] client disconnected; {} PTY(s) preserved",
        authorized.read().len()
    );
    drop(tx);
    let _ = write_task.await;
}

/// Teardown of one `/terminal/ws` connection, run on drop: aborts the lifecycle
/// event task and ends every attachment (each releases its `live_attachments`
/// count exactly once). PTYs themselves are preserved.
struct SessionTeardown {
    ctx: ConnectionContext,
    state: AppState,
    event_task: tokio::task::JoinHandle<()>,
}

impl Drop for SessionTeardown {
    fn drop(&mut self) {
        self.event_task.abort();
        command_editor::teardown(&self.ctx.client_id);
        self.ctx.release_all(&self.state);
    }
}

/// A live output-forwarding attachment: the forwarder task plus the one-shot
/// release of its `live_attachments` count. Every path that ends an attachment
/// (forwarder exit, re-attach replacement, detach/rotate/revoke, connection
/// cleanup) goes through [`AttachmentRelease::release`], so the count is
/// decremented exactly once per attach — never twice for a forwarder that
/// self-released before cleanup ran, and never for another viewer's attach.
struct Attachment {
    task: tokio::task::JoinHandle<()>,
    release: AttachmentRelease,
}

impl Attachment {
    /// Abort the forwarder and release its attachment count (idempotent).
    fn end(self, pty: &PtyManager, terminal_id: &str) {
        self.task.abort();
        self.release.release(pty, terminal_id);
    }
}

/// Exactly-once release flag shared between an [`Attachment`] and its
/// forwarder task.
#[derive(Clone, Default)]
struct AttachmentRelease(Arc<AtomicBool>);

impl AttachmentRelease {
    fn release(&self, pty: &PtyManager, terminal_id: &str) {
        if !self.0.swap(true, Ordering::AcqRel) {
            if let Some(instance) = pty.get(terminal_id) {
                instance.remove_live_attachment();
            }
        }
    }
}

/// Owns a freshly taken `live_attachments` count between `add_live_attachment`
/// and the moment the forwarder's [`Attachment`] is registered. Dropping it
/// while still armed (early error return, failed replay send, or the
/// connection task being cancelled mid-`await`) releases the count through the
/// shared exactly-once [`AttachmentRelease`].
struct PendingAttachCount {
    release: AttachmentRelease,
    pty: Arc<PtyManager>,
    terminal_id: String,
    armed: bool,
}

impl Drop for PendingAttachCount {
    fn drop(&mut self) {
        if self.armed {
            self.release.release(&self.pty, &self.terminal_id);
        }
    }
}

struct ConnectionContext {
    challenge: Option<crate::web::auth::challenge::Challenge>,
    /// Cancellation registered for this signed device; dropping it unregisters.
    device_cancellation: Option<(CancellationToken, crate::web::auth::principal::DeviceSocketRegistration)>,
    /// Woken when the owner turns "Allow full control" off while this remote
    /// socket holds write through it; dropping it unregisters.
    remote_writes_cancellation: Option<(CancellationToken, crate::web::remote_writes::WriteSocketRegistration)>,
    /// Terminal IDs this connection is authorized to operate on, with the
    /// claim generation captured at spawn or attach.
    authorized: Arc<RwLock<HashMap<String, Option<u64>>>>,
    /// SessionLifecycle events buffered while that terminal's attach replay is in flight.
    attaching: command_editor::AttachRegistry,
    /// Per-terminal output forwarding attachments (terminal_id -> attachment).
    attachments: HashMap<String, Attachment>,
    /// The device principal recorded by `authenticate`, distinct from the
    /// tab-scoped client instance id.
    principal: Option<DevicePrincipal>,
    /// Shared in-memory registry of a signed-device socket.
    remote_auth: Option<Arc<RemoteAuth>>,
    /// Whether this connection has completed a valid `authenticate`
    /// handshake. Every connection starts un-authed, gated or not; only a
    /// valid `authenticate` flips it.
    authed: bool,
    /// Identity validated by the `authenticate` handshake (AD-4), kept
    /// exactly as received.
    identity: Option<ClientIdentity>,
    /// What this connection may do; none until `authenticate` succeeds.
    capabilities: Capabilities,
    /// Carrier + deployment flags + peer, resolved into `capabilities` once.
    capability_policy: CapabilityPolicy,
    /// Device presence registration, held for the connection's lifetime.
    presence: Option<PresenceGuard>,
    /// This connection's vote on whether the host is hidden (`set_visibility`),
    /// held from `authenticate` until the connection ends.
    visibility: Option<visibility::VisibilityVote>,
    /// #851: opaque per-connection id (see `NEXT_CONNECTION_ID`) used for
    /// the single-size-owner marker on write/resize.
    client_id: String,
}

/// Pure connection-gate decision for an incoming request (unit-testable
/// without a live socket). `authenticate` is ALWAYS routed (it is the way
/// in); every other request requires an authed connection — pre-auth ops are
/// refused with the single generic `UNAUTHORIZED` before any handler runs
/// (so a pre-auth `spawn` never creates a PTY).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ConnectionGate {
    /// Route to the `authenticate` handling (token validation / no-op).
    Authenticate,
    /// Proceed to the normal request arms.
    Allow,
    /// Refuse pre-auth: `("UNAUTHORIZED", "Unauthorized")`.
    Refuse,
}

fn connection_gate(authed: bool, request_type: &str) -> ConnectionGate {
    if request_type == "authenticate" {
        ConnectionGate::Authenticate
    } else if authed {
        ConnectionGate::Allow
    } else {
        ConnectionGate::Refuse
    }
}

fn device_gate(request_type: &str, ctx: &ConnectionContext) -> Option<(&'static str, String)> {
    let (device_id, _, authenticated_approval) = ctx.principal.as_ref()?.signed_device()?;
    let auth = ctx.remote_auth.as_ref()?;
    let state = auth.live_state(device_id);
    if request_type != AUTH_STATUS_REQUEST {
        if let Some((code, message)) = state_refusal(state) {
            return Some((code, message.to_string()));
        }
        if matches!(authenticated_approval, crate::web::auth::registry::Approval::Pending) {
            return Some((DEVICE_PENDING_CODE, DEVICE_PENDING_MESSAGE.to_string()));
        }
    }
    None
}

impl ConnectionContext {
    #[cfg(test)]
    fn authorize(&mut self, terminal_id: &str) {
        self.authorize_with_generation(terminal_id, None);
    }

    fn authorize_with_generation(&mut self, terminal_id: &str, generation: Option<u64>) {
        self.authorized
            .write()
            .insert(terminal_id.to_string(), generation);
    }

    fn is_authorized(&self, terminal_id: &str) -> bool {
        self.authorized.read().contains_key(terminal_id)
    }

    fn claim_generation_holds(&self, terminal_id: &str, current: Option<u64>) -> bool {
        command_editor::claim_generation_holds(&self.authorized.read(), terminal_id, current)
    }

    fn captured_generation(&self, terminal_id: &str) -> Option<u64> {
        self.authorized.read().get(terminal_id).copied().flatten()
    }

    fn detach(&mut self, terminal_id: &str, state: &AppState) {
        // The aborted forwarder never reaches its own release path — end()
        // releases the live-attachment accounting (rotate/revoke tear-down;
        // the claim is already invalid, but accounting must stay balanced
        // for `list_preserved` skip decisions).
        if let Some(attachment) = self.attachments.remove(terminal_id) {
            attachment.end(&state.pty, terminal_id);
        }
        self.authorized.write().remove(terminal_id);
        self.attaching.write().forget(terminal_id);
    }

    /// Connection teardown: end every attachment, releasing each exactly once
    /// so a later `list_preserved` can reissue claims for this connection's
    /// terminals (CodeRabbit: preserve live attachments when reissuing claims).
    fn release_all(&mut self, state: &AppState) {
        for (terminal_id, attachment) in self.attachments.drain() {
            attachment.end(&state.pty, &terminal_id);
        }
    }
}

async fn handle(
    request: Request,
    state: &AppState,
    tx: &mpsc::Sender<Message>,
    ctx: &mut ConnectionContext,
) -> Result<Value, (&'static str, String)> {
    let gate = connection_gate(ctx.authed, request.type_.as_str());
    if ctx.authed {
        if request.type_ == AUTH_STATUS_REQUEST {
            if let Some((device_id, _, _)) = ctx.principal.as_ref().and_then(|principal| principal.signed_device()) {
                if let Some(auth) = ctx.remote_auth.as_ref() {
                    let state = auth.live_state(device_id);
                    if matches!(
                        state,
                        crate::web::auth::principal::LiveDeviceState::Approved
                            | crate::web::auth::principal::LiveDeviceState::Pending
                    ) {
                        return auth
                            .status_payload(device_id)
                            .map_err(|_| (DEVICE_REVOKED_CODE, DEVICE_REVOKED_MESSAGE.to_string()));
                    }
                    let (code, message) = state_refusal(state)
                        .unwrap_or((DEVICE_REVOKED_CODE, DEVICE_REVOKED_MESSAGE));
                    return Err((code, message.to_string()));
                }
            }
            return Err((
                "AUTH_NOT_A_DEVICE",
                "this connection does not carry a signed device".to_string(),
            ));
        }
        if let Some(refusal) = device_gate(request.type_.as_str(), ctx) {
            return Err(refusal);
        }
    }
    // Required-capability check before any handler arm: a view-only
    // connection may attach/read but never mutate (spawn, write, resize,
    // kill, claims).
    if gate == ConnectionGate::Allow
        && !ctx.capabilities.write
        && !terminal_request_is_view(request.type_.as_str())
    {
        warn!(
            "[terminal-ws] request refused type={} id={} (view-only connection)",
            request.type_, request.id
        );
        return Err((FORBIDDEN_CODE, forbidden_message(&request.type_)));
    }
    match gate {
        ConnectionGate::Refuse => Err(("UNAUTHORIZED", "Unauthorized".to_string())),
        ConnectionGate::Authenticate => {
            // Already authed: idempotent success, no re-validation.
            if ctx.authed {
                return Ok(json!({}));
            }
            let mut payload = request.payload.clone();
            let v2 = payload.get("version").is_some();
            let mut structural = payload.clone();
            if v2 && structural.get("deviceId").is_none() { structural["deviceId"] = json!("pending-signed-device"); }
            validate_authenticate_handshake(&structural).map_err(|r| (r.terminal_code(), r.message))?;
            if v2 && payload["version"].as_u64() != Some(2) { return Err(("AUTH_VERSION", "Unsupported auth version".into())); }
            if !crate::web::host_policy::token_auth_allowed_for_origin(
                ctx.capability_policy.peer,
                ctx.capability_policy.proxied,
                ctx.capability_policy.remote_policy,
            ) {
                warn!(
                    "[terminal-ws] authenticate rejected id={} (administrator policy)",
                    request.id
                );
                return Err((
                    crate::web::host_policy::REMOTE_POLICY_OFF_CODE,
                    crate::web::host_policy::ADMIN_OFF_MESSAGE.to_string(),
                ));
            }
            let signed = if v2 {
                let legacy_token = state.web_auth.as_deref().map(crate::web::auth::WebAuth::token);
                let legacy_access = crate::web::auth::legacy::token_access(
                    ctx.capability_policy.peer,
                    ctx.capability_policy.flags,
                    ctx.capability_policy.remote_policy,
                    ctx.capability_policy.proxied,
                );
                let (device, reply) = ctx.challenge.as_mut().ok_or(("AUTH_UNAVAILABLE", "Challenge unavailable".into()))?
                    .authenticate_with_legacy_token(&payload, legacy_token, legacy_access)
                    .map_err(|e| { warn!("Signed terminal challenge refused: {}", e.code()); (e.code(), e.code().to_string()) })?;
                payload["deviceId"] = json!(device.id);
                Some((device, reply))
            } else { None };
            // Handshake checks run FIRST (gated and ungated alike) so a stale
            // tab learns it must reload even when its token is also wrong.
            let identity =
                validate_authenticate_handshake(&payload).map_err(|refusal| {
                    warn!(
                        "[terminal-ws] authenticate rejected id={} check={} code={}",
                        request.id,
                        refusal.check,
                        refusal.terminal_code()
                    );
                    (refusal.terminal_code(), refusal.message)
                })?;
            // Gated: validate the presented token (constant-time). A wrong
            // or absent token refuses with the single generic UNAUTHORIZED
            // and leaves the connection un-authed (retry allowed) — the same
            // collapse the terminal claim/attach paths use. Ungated servers
            // admit any token once the handshake checks pass.
            if let Some(gate) = state.web_auth.as_ref().filter(|_| !v2) {
                let presented = request.payload["token"].as_str().unwrap_or("");
                if !gate.accepts(presented) {
                    warn!(
                        "[terminal-ws] authenticate rejected id={} (bad token)",
                        request.id
                    );
                    return Err(("UNAUTHORIZED", "Unauthorized".to_string()));
                }
            }
            // Same rule as `/ws`: a signed v2 authenticate may carry the
            // host-local credential. It grants the desktop write exception
            // only for a direct loopback peer (`direct_desktop`), and that
            // peer is the operator: it gets no compat row, so a revoked row
            // under its device id cannot lock it out.
            let host_credential = state.web_auth.as_ref().is_some_and(|gate| {
                gate.accepts_host_local(request.payload["hostLocalToken"].as_str().unwrap_or(""))
            });
            let mut compat_credential = None;
            if !v2
                && state.web_auth.is_some()
                && !ctx.capability_policy.direct_desktop(host_credential)
            {
                let auth = ctx
                    .challenge
                    .as_ref()
                    .map(|challenge| challenge.remote_auth())
                    .or_else(|| state.connections.remote_auth());
                if let Some(auth) = auth {
                    let _ = auth.refresh();
                    match auth.enroll_compat_device(
                        &identity.device_id,
                        crate::web::auth::legacy::token_access(
                            ctx.capability_policy.peer,
                            ctx.capability_policy.flags,
                            ctx.capability_policy.remote_policy,
                            ctx.capability_policy.proxied,
                        ),
                        crate::web::auth::challenge::now(),
                        ctx.capability_policy.remote_policy,
                    ) {
                        Ok(Some(enrollment)) => compat_credential = Some(enrollment.credential),
                        Ok(None) => {}
                        Err(crate::web::auth::pairing::Error::Revoked) => {
                            warn!(
                                "[terminal-ws] authenticate rejected id={} (compat device revoked)",
                                request.id
                            );
                            return Err(("UNAUTHORIZED", "Unauthorized".to_string()));
                        }
                        Err(_) => {
                            warn!(
                                "[terminal-ws] compat enrollment failed id={}; legacy authenticate continues",
                                request.id
                            );
                        }
                    }
                }
            }
            ctx.authed = true;
            ctx.capabilities = ctx.capability_policy.resolve(host_credential);
            let pending_signed = signed.as_ref().is_some_and(|(device, _)| {
                matches!(device.approval, crate::web::auth::registry::Approval::Pending)
            });
            let limited = signed.as_ref().is_some_and(|(device, _)| {
                matches!(device.access, crate::web::auth::registry::Access::ViewOnly)
            }) || pending_signed;
            if limited && !ctx.capability_policy.direct_desktop(host_credential) {
                ctx.capabilities.write = false;
                ctx.capabilities.host_local = false;
            }
            ctx.principal = Some(if let Some((device, _)) = &signed {
                DevicePrincipal::Device {
                    device_id: device.id.clone(),
                    access: device.access.clone(),
                    approval: device.approval.clone(),
                }
            } else if host_credential {
                DevicePrincipal::HostLocal { device_id: identity.device_id.clone() }
            } else {
                DevicePrincipal::Legacy { device_id: identity.device_id.clone() }
            });
            if signed.is_some() {
                ctx.remote_auth = ctx.challenge.as_ref().map(|challenge| challenge.remote_auth());
                if let (Some(auth), Some((device, _))) = (ctx.remote_auth.clone(), signed.as_ref()) {
                    let token = CancellationToken::new();
                    let registration = auth.register_device_cancellation(
                        ctx.client_id.clone(),
                        device.id.clone(),
                        token.clone(),
                    );
                    ctx.device_cancellation = Some((token, registration));
                }
            }
            if ctx.capability_policy.write_follows_remote_writes(ctx.capabilities) {
                let token = CancellationToken::new();
                let registration = crate::web::remote_writes::register_write_socket(token.clone());
                ctx.remote_writes_cancellation = Some((token, registration));
            }
            if !pending_signed {
                ctx.presence = Some(
                    state
                        .relay
                        .presence()
                        .register(&identity, Carrier::TerminalWs),
                );
                ctx.visibility = Some(
                    state
                        .connections
                        .terminal_visibility
                        .register(visibility::host_applier(state)),
                );
            }
            let identity = ctx.identity.insert(identity);
            info!(
                "[terminal-ws] connection authenticated device_id={} client_instance_id={}",
                ClientIdentity::log_label(&identity.device_id),
                ClientIdentity::log_label(&identity.client_instance_id)
            );
            Ok(signed.map(|(_, mut reply)| {
                reply.capabilities = troupe_protocol::ws::DeviceAuthCapabilities {
                    write: ctx.capabilities.write,
                    host_local: ctx.capabilities.host_local,
                };
                serde_json::to_value(reply).expect("signed authenticate reply serializes")
            }).unwrap_or_else(|| match compat_credential {
                Some(credential) => json!({"credential": credential}),
                None => json!({}),
            }))
        }
        ConnectionGate::Allow => match request.type_.as_str() {
            "spawn" => commands::spawn(&request, state, ctx).await,
            "write" => commands::write(&request, state, ctx).await,
            command_editor::SUBMIT => command_editor::submit(&request, state, ctx).await,
            command_editor::RESTORE_PROMPT => {
                command_editor::restore_prompt(&request, state, ctx).await
            }
            command_editor::REQUEST_COMPLETION => {
                command_editor::request_completion(&request, state, ctx, tx).await
            }
            command_editor::CANCEL_COMPLETION => {
                command_editor::cancel_completion(&request, state, ctx).await
            }
            "resize" => {
                let terminal_id = string_field(&request.payload, "terminalId")?;
                if !ctx.claim_generation_holds(terminal_id, state.pty.claim_generation(terminal_id))
                {
                    return Err(unauthorized_error(terminal_id));
                }
                let cols = u16_field(&request.payload, "cols")?;
                let rows = u16_field(&request.payload, "rows")?;
                // #851 "single size owner": last-writer-wins on resize;
                // a changed owner is logged (reconciled conflict) by
                // `note_web_size_owner`.
                if let Some(instance) = state.pty.get(terminal_id) {
                    instance.note_web_size_owner(&ctx.client_id);
                }
                state
                    .pty
                    .resize(terminal_id, cols, rows)
                    .await
                    .map(|_| Value::Null)
                    .map_err(|e| ("RESIZE_FAILED", e))
            }
            "kill" => commands::kill(&request, state, ctx).await,
            "attach" => {
                let terminal_id = string_field(&request.payload, "terminalId")?.to_string();
                // CAP-3: verification is the gate and runs BEFORE any replay; every
                // failure mode collapses to the single generic UNAUTHORIZED error
                // (the leaking TERMINAL_NOT_FOUND branch is gone — existence stays
                // hidden). A missing or empty claim is NOT a shape error: it flows
                // through verification like any bad credential (contract: "missing/
                // invalid claim" collapses into the one generic error).
                let claim = request.payload["claim"].as_str().unwrap_or("");
                let last_seq = request.payload["lastSeq"].as_u64().unwrap_or(0);
                let log_epoch = request.payload["logEpoch"].as_str();

                // Capture the generation BEFORE verifying (TOCTOU-safe ordering,
                // same as the desktop command): captured-first means a rotate/
                // revoke landing mid-handshake either fails verification or leaves
                // the attachment task holding a stale generation it terminates on.
                let generation = state.pty.claim_generation(&terminal_id);
                if state.pty.verify_claim(&terminal_id, claim).is_err() {
                    return Err(unauthorized_error(&terminal_id));
                }
                let Some(instance) = state.pty.get(&terminal_id) else {
                    // Verified a heartbeat ago but gone now — same generic error.
                    return Err(unauthorized_error(&terminal_id));
                };
                // The credential is the gate now (same-connection prior
                // authorization no longer is): verified attach authorizes the
                // connection for write/resize/events on this terminal.
                // Mark attaching first so live SessionLifecycle is buffered
                // until the replayed session events are sent.
                let _attaching = ctx.begin_attach(&terminal_id, generation);
                // CodeRabbit (story 5 reattach): track live attachments so
                // `list_preserved` never reissues a claim under a live forwarder
                // — a second connection's reload must not invalidate the first
                // one's credential. The forwarder task below releases on exit.
                // #851b: an attach IS a web listing — stamp it so the
                // web-listed reaper window restarts for this terminal.
                // A re-attach on this connection replaces its previous
                // attachment. Count the new one BEFORE ending the old one so
                // the count never touches zero mid-swap (a zero would let
                // another connection's `list_preserved` reissue the claim and
                // invalidate the generation this new forwarder holds).
                instance.add_live_attachment();
                // The count taken above is owned by this guard until the
                // forwarder's `Attachment` is registered: an early return, a
                // failed reply send, or this connection task being cancelled
                // at the replay `.await` below drops it and releases the
                // count — it can never leak a live attachment.
                let release = AttachmentRelease::default();
                let mut pending = PendingAttachCount {
                    release: release.clone(),
                    pty: state.pty.clone(),
                    terminal_id: terminal_id.clone(),
                    armed: true,
                };
                if let Some(previous) = ctx.attachments.remove(&terminal_id) {
                    previous.end(&state.pty, &terminal_id);
                }
                // Sequenced replay: only unseen chunks, with gap detection; a cursor
                // from another epoch or ahead of the head replays from the start
                // with `reset`.
                let replay = instance.subscribe_from(last_seq, log_epoch);
                let attach_result = state.pty.build_attach_result(&instance, &replay);
                let (session_snapshot, snapshot) = instance
                    .session_gate
                    .attach_snapshot(&state.terminal_events, &terminal_id);

                // Send replay frame: chunks + gap flag + latest seq + state snapshot.
                let chunk_payloads: Vec<Value> = replay
                    .chunks
                    .iter()
                    .map(|chunk| {
                        json!({
                            "seq": chunk.seq,
                            "data": chunk.data.iter().map(|b| *b as u64).collect::<Vec<u64>>()
                        })
                    })
                    .collect();
                // NOTE: the previous attachment is ended BEFORE this send, on
                // purpose. Ending it after would leave the old forwarder
                // streaming into the same socket while the new one is
                // subscribed, delivering the chunks between the replay
                // snapshot and the swap twice. A failed send here means this
                // connection's outbound channel is closed (socket gone), so
                // keeping the old attachment alive would protect nothing.
                send_json(
                    tx,
                    json!({
                        "type": "replay",
                        "terminalId": terminal_id,
                        "chunks": chunk_payloads,
                        "gap": replay.gap,
                        "reset": replay.reset,
                        "logEpoch": replay.log_epoch,
                        "latestSeq": replay.latest_seq,
                        "snapshot": serde_json::to_value(&snapshot).unwrap_or(json!({}))
                    }),
                )
                .await
                .map_err(|e| ("NETWORK_ERROR", e))?;
                let sequence =
                    command_editor::send_authentic_session(tx, session_snapshot, &terminal_id)
                        .await
                        .map_err(|e| ("NETWORK_ERROR", e))?;
                ctx.finish_attach(tx, &terminal_id, sequence)
                    .await
                    .map_err(|e| ("NETWORK_ERROR", e))?;

                let output_tx = tx.clone();
                let attached_id = terminal_id.clone();
                let pty = state.pty.clone();
                let task_release = release.clone();
                let task = tokio::spawn(async move {
                    let mut receiver = replay.receiver;
                    let mut current_seq = replay.latest_seq;
                    loop {
                        // CAP-3 teardown (amendment R1): when this credential is
                        // rotated/revoked — by ANY connection — or the terminal is
                        // killed/reaped, the derived stream ends. The generation
                        // check is what makes rotate/revoke sever the holders on
                        // other connections, not just the rotating one.
                        if crate::commands::forwarder_should_terminate(
                            generation,
                            pty.claim_generation(&attached_id),
                        ) {
                            info!(
                            "[terminal-ws] attachment terminating (claim invalidated) terminal_id={attached_id}"
                        );
                            break;
                        }
                        let received = receiver.recv().await;
                        // Again: the claim may be gone since the wait began.
                        if crate::commands::forwarder_should_terminate(
                            generation,
                            pty.claim_generation(&attached_id),
                        ) {
                            continue;
                        }
                        match received {
                            Ok(chunk) => {
                                current_seq = chunk.seq;
                                if send_json(
                                    &output_tx,
                                    WebTerminalDataFrame {
                                        kind: DataTag,
                                        terminal_id: attached_id.clone(),
                                        seq: current_seq,
                                        data: chunk.data,
                                    },
                                )
                                .await
                                .is_err()
                                {
                                    break;
                                }
                            }
                            Err(tokio::sync::broadcast::error::RecvError::Lagged(skipped)) => {
                                // Recoverable: send a gap marker and continue.
                                warn!(
                                "[terminal-ws] output receiver lagged by {skipped} for {attached_id}"
                            );
                                let _ = send_json(
                                    &output_tx,
                                    WebTerminalGapFrame {
                                        kind: TerminalGapTag,
                                        terminal_id: attached_id.clone(),
                                        last_seq: current_seq,
                                    },
                                )
                                .await;
                            }
                            Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                        }
                    }
                    // Release this connection's live-attachment accounting so a
                    // later `list_preserved` may reissue the claim (CodeRabbit:
                    // preserve live attachments when reissuing claims).
                    task_release.release(&pty, &attached_id);
                });
                ctx.attachments
                    .insert(terminal_id.clone(), Attachment { task, release });
                // Registered: the attachment (and the forwarder's own release)
                // owns the count from here.
                pending.armed = false;
                // Shared attach result — byte-identical camelCase shape to the
                // desktop `terminal_attach` response (no claim key, ever).
                serde_json::to_value(attach_result).map_err(|e| ("NETWORK_ERROR", e.to_string()))
            }
            "rotate_claim" => commands::rotate_claim(&request, state, ctx).await,
            "revoke_claim" => commands::revoke_claim(&request, state, ctx).await,
            "detach" => {
                let terminal_id = string_field(&request.payload, "terminalId")?;
                ctx.detach(terminal_id, state);
                Ok(Value::Null)
            }
            // The client's window or pane was hidden or shown. The host pauses
            // polling only while every connection is hidden (`visibility`).
            "set_visibility" => {
                let Some(visible) = request.payload.get("isVisible").and_then(Value::as_bool)
                else {
                    return Err((
                        "VALIDATION_ERROR",
                        "set_visibility requires a boolean isVisible".to_string(),
                    ));
                };
                if let Some(vote) = &ctx.visibility {
                    vote.set_visible(visible);
                }
                Ok(Value::Null)
            }
            "get_cwd" => {
                let terminal_id = string_field(&request.payload, "terminalId")?;
                if !ctx.is_authorized(terminal_id) {
                    return Err((
                        "UNAUTHORIZED",
                        format!("Not authorized for terminal {terminal_id}"),
                    ));
                }
                Ok(json!(state.cwd_tracker.get_cwd(terminal_id)))
            }
            "get_git_branch" => {
                let terminal_id = string_field(&request.payload, "terminalId")?;
                if !ctx.is_authorized(terminal_id) {
                    return Err((
                        "UNAUTHORIZED",
                        format!("Not authorized for terminal {terminal_id}"),
                    ));
                }
                Ok(json!(state.git_tracker.get_branch(terminal_id)))
            }
            "get_git_status" => {
                let terminal_id = string_field(&request.payload, "terminalId")?;
                if !ctx.is_authorized(terminal_id) {
                    return Err((
                        "UNAUTHORIZED",
                        format!("Not authorized for terminal {terminal_id}"),
                    ));
                }
                Ok(json!(state.git_tracker.get_status(terminal_id)))
            }
            "get_exit_code" => {
                let terminal_id = string_field(&request.payload, "terminalId")?;
                if !ctx.is_authorized(terminal_id) {
                    return Err((
                        "UNAUTHORIZED",
                        format!("Not authorized for terminal {terminal_id}"),
                    ));
                }
                Ok(json!(state.exit_code_tracker.get_exit_code(terminal_id)))
            }
            "list_preserved" => {
                // Cross-reload reattach (QA round 2, spec story 5): an AUTHED
                // connection asks which PTYs the host still preserves for a
                // project and gets metadata + a freshly issued claim per
                // attachable terminal. Scoping is the terminal's OWN write-once
                // `project_id` — never the per-connection authorized set — so
                // the reply is a function of the project, not of who is asking.
                // The connection gate above already refuses pre-auth
                // `list_preserved` with the single generic UNAUTHORIZED, so no
                // terminal existence leaks to un-authed clients, and an authed
                // client querying an unknown project gets the same empty reply
                // shape as a project with nothing preserved.
                let project_id = string_field(&request.payload, "projectId")?;
                let terminal_id = string_field(&request.payload, "terminalId").ok();
                let preserved = state.pty.list_preserved(project_id, terminal_id);
                info!(
                    "[terminal-ws] list_preserved project_id={} terminal_id={:?} count={}",
                    project_id,
                    terminal_id,
                    preserved.len()
                );
                Ok(json!({ "projectId": project_id, "terminals": preserved }))
            }
            _ => Err(("NOT_IMPLEMENTED", "unknown terminal request".to_string())),
        },
    }
}

/// `/terminal/ws` wire form of the stable `forbidden` code (this surface's
/// codes are SCREAMING_SNAKE_CASE, like `UNAUTHORIZED`).
const FORBIDDEN_CODE: &str = "FORBIDDEN";

fn forbidden_message(request_type: &str) -> String {
    format!("`{request_type}` requires write capability; this connection is view-only")
}

fn string_field<'a>(value: &'a Value, key: &str) -> Result<&'a str, (&'static str, String)> {
    value[key]
        .as_str()
        .filter(|value| !value.is_empty())
        .ok_or_else(|| ("VALIDATION_ERROR", format!("missing {key}")))
}

/// The single generic authorization failure shared by attach, rotate_claim,
/// revoke_claim, kill and resize. CAP-3 forbids any of these surfaces from
/// distinguishing unknown terminal from wrong/revoked credential from binding
/// mismatch - one code, one message shape. Message matches the desktop
/// `terminal_attach` / rotate / revoke error string byte-for-byte (transport
/// parity) and never echoes the terminal id. Kept free-standing so the
/// contract is testable.
fn unauthorized_error(_terminal_id: &str) -> (&'static str, String) {
    ("UNAUTHORIZED", "Unauthorized".to_string())
}

fn u16_field(value: &Value, key: &str) -> Result<u16, (&'static str, String)> {
    value[key]
        .as_u64()
        .and_then(|value| u16::try_from(value).ok())
        .filter(|value| *value > 0)
        .ok_or_else(|| ("VALIDATION_ERROR", format!("invalid {key}")))
}

async fn send_json(tx: &mpsc::Sender<Message>, frame: impl Serialize) -> Result<(), String> {
    let text = serde_json::to_string(&frame).map_err(|error| error.to_string())?;
    tx.send(Message::Text(text.into()))
        .await
        .map_err(|_| "terminal websocket closed".to_string())
}

async fn send_error(
    tx: &mpsc::Sender<Message>,
    id: &str,
    code: &str,
    error: String,
) -> Result<(), String> {
    send_json(
        tx,
        WebTerminalErrReply {
            id: id.to_string(),
            success: False,
            error,
            code: code.to_string(),
        },
    )
    .await
}

#[cfg(test)]
mod attach_props_tests;
#[cfg(test)]
mod command_editor_tests;
#[cfg(test)]
mod command_tests;
#[cfg(test)]
mod protocol_fixture_tests;
#[cfg(test)]
mod request_props_tests;
#[cfg(test)]
mod tests;
