//! The `/ws` machine: one multiplexed socket for requests, session log events
//! and watches.
//!
//! Sessions, watches and queued requests are what the app wants; they outlive
//! any one socket. On every authenticated socket the machine resubscribes each
//! session from its cursor, rewatches each watch and resends each ledgered
//! request. Session events are judged against the cursor so the app sees each
//! seq once and in order; a hole installs a snapshot instead of waiting.

use model::log_ids::redact_session_id;
use std::collections::{BTreeMap, BTreeSet};

use rune_core::machine::{Attempt, Effects};
use serde_json::{Value, json};
use troupe_protocol::False;
use troupe_protocol::version::WS_PROTOCOL_VERSION;
use troupe_protocol::ws::{
    AcpAuthenticatePayload, AcpRuntimePolicy, AuthChallenge, AuthDevice, AuthHost,
    HistoryMode, Route, SessionSnapshotEvent, SessionSubscribeReply, WsErrReply, WsError,
    WsErrorCode, WsEvent, WsEventType, WsReply, WsRequest, WsRequestType, WsServerFrame, WsWatchName,
    WsWatchRevision,
};

use crate::cursor::{Cursor, Held, HeldItem, Verdict};
use crate::device::{DeviceAuthError, RefusalKind, device_refusal_kind};
use crate::ledger::{Carrier, Ledger, is_in_progress_receipt};
use crate::link::{LinkEffect, LinkEvent, LinkMachine, Liveness, Status};
use crate::machine::{CallId, Config, Effect, Event, HostLocalCredential, Machine, SocketEvent};

#[path = "ws_watch.rs"]
mod watch;
pub use watch::{WATCH_RETRY_MAX_S, WATCH_RETRY_S};
#[path = "ws_snapshot.rs"]
mod snapshot;
use snapshot::{raw_event, read_snapshot};

/// A request from the app.
#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    /// Follow a session from `cursor`; `Cursor::default()` replays the whole log.
    Subscribe {
        session_id: String,
        cursor: Cursor,
    },
    /// Stop judging and forwarding a session's events.
    Unsubscribe {
        session_id: String,
    },
    Watch {
        watch: WsWatchName,
        scope: String,
    },
    Unwatch {
        watch: WsWatchName,
        scope: String,
    },
    /// Send one request. A `ledgered` one carries a `commandId` and survives a
    /// reconnect; use it for every mutating request the host ledgers. A ledgered
    /// `send_prompt` with a `turnId` carries that as its `commandId`, as the host
    /// requires.
    Call {
        call: CallId,
        kind: WsRequestType,
        payload: Value,
        ledgered: bool,
    },
    /// Send one request whose `type` name is not in `WsRequestType` (for example
    /// the browser host's `browser_tab_*` pane requests). One with a `command_id`
    /// is ledgered and resent with that id after a reconnect, as a typed command is.
    RawCall {
        call: CallId,
        kind: String,
        payload: Value,
        command_id: Option<String>,
    },
    /// Cancel a pending device enrollment or rejected state: forget stored
    /// device trust for the pending host and halt the socket.
    CancelPendingDevice,
    /// Ask again after the host stopped (`Close` 1001). No-op in any other state.
    RetryHost,
    /// The page was hidden (`true`) or shown again (`false`). A hidden page's timers
    /// can be throttled or frozen past the host's 75 s, so the host is asked to wait
    /// up to 5 minutes for its frames.
    Visibility { hidden: bool },
}

/// What the machine hands the app.
/// The `authenticate` reply as the host answered it. Legacy answers carry only
/// history and policy; a v2 device answer also carries the public host identity,
/// the authenticated device projection, and its advertised routes. No credential
/// material is part of this type.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AuthenticatedReply {
    pub history_mode: Option<HistoryMode>,
    pub runtime_policy: Option<AcpRuntimePolicy>,
    pub protocol_version: Option<u32>,
    pub host: Option<AuthHost>,
    pub device: Option<AuthDevice>,
    pub routes: Option<Vec<Route>>,
    /// This approved view-only device asks to make changes and waits for the
    /// owner (a Troupe Connect sign-in on a host that lets devices make changes).
    pub changes_requested: bool,
    /// The six-digit code for that request when this reply created or renewed it.
    pub changes_code: Option<String>,
    /// An approved view-only Troupe Connect device with no open request: it
    /// may ask to make changes (`devices.request_changes`).
    pub can_request_changes: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Output {
    Status(Status),
    /// The socket the session moved to is at `base_url`, where the computer
    /// `host_id` proved who it is. It comes before the
    /// [`Output::Authenticated`] and the [`Status::Live`] of that socket.
    Route { host_id: String, base_url: String },
    Authenticated(AuthenticatedReply),
    /// Device enrollment is pending host approval; polling continues.
    /// `approval_code` is the six-digit human comparison code when returned at
    /// enrollment.
    DeviceWaiting {
        approval_code: Option<String>,
    },
    /// A session event in seq order, each seq once, or an agent-level event
    /// (`sid` null, `seq` 0).
    Event(WsEvent),
    /// A subscribe landed; replayed events follow as [`Output::Event`].
    Subscribed(SessionSubscribeReply),
    /// The stream had a hole: replace everything held for the session.
    Snapshot(SessionSnapshotEvent),
    /// A live-only host lost events it cannot replay: the session restarts
    /// from live events with what it already showed.
    Degraded {
        session_id: String,
    },
    /// The host refused the session; the machine stopped following it.
    SessionLost {
        session_id: String,
        error: WsError,
    },
    WatchState {
        watch: WsWatchName,
        scope: String,
        state: Value,
    },
    WatchDelta {
        watch: WsWatchName,
        scope: String,
        delta: Value,
    },
    WatchRefused {
        watch: WsWatchName,
        scope: String,
        error: WsError,
    },
    Reply {
        call: CallId,
        result: Result<Option<Value>, WsError>,
    },
    /// A frame this machine does not own (canvas calls).
    Unhandled(Box<WsServerFrame>),
    /// A server event whose `type` is not yet in `WsEventType` (browser pane/agent events). One
    /// of a followed session comes in seq order with the [`Output::Event`]s.
    RawEvent {
        sid: Option<String>,
        seq: u64,
        kind: String,
        payload: Value,
    },
}

type Fx = Effects<Effect<Output>>;

/// A ledgered `/ws` request: either a type the protocol enum knows or a raw type
/// name the host added before this client's schema did.
#[derive(Clone, Debug, PartialEq)]
enum WsLedgerKind {
    Typed(WsRequestType),
    Raw(String),
}

impl WsLedgerKind {
    /// Nobody decided on a name that this client's schema does not have, so it counts as harm.
    fn does_harm_twice(&self) -> bool {
        match self {
            Self::Typed(kind) => runs_twice_with_harm(*kind),
            Self::Raw(name) => {
                let known = WsRequestType::ALL.iter().find(|kind| kind.as_str() == name);
                known.is_none_or(|kind| runs_twice_with_harm(*kind))
            }
        }
    }
}

/// CAP-3 lifecycle frames: id-less, unanswered, read by the host's watchdog only.
pub const BACKGROUND_FRAME: &str = r#"{"type":"background"}"#;
pub const FOREGROUND_FRAME: &str = r#"{"type":"foreground"}"#;

/// How long a signed-device client waits for `authChallenge` before treating
/// the host as a pre-credential server. Mirrors the React transport.
pub(crate) const DEVICE_CHALLENGE_WAIT_S: f64 = 2.0;
/// Approval polling cadence while enrollment is pending.
const DEVICE_APPROVAL_POLL_S: f64 = 1.0;
#[derive(Default, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AuthenticatedReplyWire {
    history_mode: Option<HistoryMode>,
    runtime_policy: Option<AcpRuntimePolicy>,
    protocol_version: Option<u32>,
    host: Option<AuthHost>,
    device: Option<AuthDevice>,
    routes: Option<Vec<Route>>,
    changes_requested: Option<bool>,
    approval_code: Option<String>,
    can_request_changes: Option<bool>,
}

impl From<AuthenticatedReplyWire> for AuthenticatedReply {
    fn from(reply: AuthenticatedReplyWire) -> Self {
        Self {
            history_mode: reply.history_mode,
            runtime_policy: reply.runtime_policy,
            protocol_version: reply.protocol_version,
            host: reply.host,
            device: reply.device,
            routes: reply.routes,
            changes_requested: reply.changes_requested.unwrap_or(false),
            changes_code: reply
                .approval_code
                .filter(|code| !code.is_empty() && reply.changes_requested == Some(true)),
            can_request_changes: reply.can_request_changes.unwrap_or(false),
        }
    }
}

type WatchKey = (WsWatchName, String);

/// Where one session's subscription stands on the current socket.
#[derive(Clone, Debug, PartialEq)]
enum Sync {
    /// No live socket; the next one resubscribes from the cursor.
    Offline,
    Subscribing(Held),
    /// A `recover_session_snapshot` is in flight.
    Recovering(Held),
    Live,
}

#[derive(Clone, Debug, PartialEq)]
struct Session {
    cursor: Cursor,
    sync: Sync,
    /// Turn ids whose `prompt_complete` was applied (the host may resend it).
    turns: BTreeSet<String>,
}

#[derive(Clone, Debug, PartialEq)]
enum WatchSync {
    Offline,
    /// A request is in flight after `tries` passing refusals.
    Requesting {
        tries: u32,
    },
    Live(WsWatchRevision),
    /// Refused for a passing reason; ask again at `due`.
    Retrying {
        tries: u32,
        due: f64,
    },
    /// The host answered `unsupported` or `not_found`; asking again is pointless.
    Refused,
}

/// Why a request id is in flight on the current socket.
#[derive(Clone, Debug, PartialEq)]
enum Purpose {
    Authenticate { device: bool },
    AuthStatus,
    Ping,
    Subscribe(String),
    Recover(String),
    Watch(WatchKey),
    Unwatch,
    Call(CallId),
    RawCall(CallId, String),
}

/// Signed-device handshake state. This is outside [`LinkMachine`] because the
/// link only knows that authentication is in flight; this machine owns the
/// challenge wait, approval polling and legacy fallback.
#[derive(Clone, Debug, PartialEq)]
enum AuthState {
    Idle,
    /// No challenge yet; at `deadline` authenticate with the legacy payload.
    WaitingChallenge { socket: Attempt, deadline: f64 },
    /// A signed authenticate is in flight.
    Device { socket: Attempt, challenge: AuthChallenge },
    /// Enrollment succeeded as pending; poll `get_auth_status` on this socket.
    WaitingApproval {
        socket: Attempt,
        host_id: String,
        next_poll: f64,
    },
    /// A legacy authenticate is in flight or authentication finished.
    Legacy,
}

pub struct WsClient {
    config: Config,
    link: LinkMachine,
    next_request: u64,
    history: Option<HistoryMode>,
    inflight: BTreeMap<String, Purpose>,
    sessions: BTreeMap<String, Session>,
    watches: BTreeMap<WatchKey, WatchSync>,
    ledger: Ledger<WsLedgerKind>,
    auth: AuthState,
    /// Host id of the active/last pending or rejected device-auth attempt so
    /// `Command::CancelPendingDevice` stays scoped to this host even after the
    /// socket closes and `auth` resets to `Idle`.
    pending_device_host: Option<String>,
}

impl Machine for WsClient {
    type Command = Command;
    type Output = Output;
    const PATH: &'static str = "/ws";

    fn step(&mut self, event: Event<Command>, now: f64) -> Fx {
        let mut fx = Effects::none();
        match event {
            Event::Start => self.link_step(LinkEvent::Start, now, &mut fx),
            Event::Stop => self.link_step(LinkEvent::Stop, now, &mut fx),
            Event::Tick => {
                self.link_step(LinkEvent::Tick, now, &mut fx);
                self.flush_calls(now, &mut fx);
                self.retry_watches(now, &mut fx);
                self.auth_tick(now, &mut fx);
            }
            Event::Socket(SocketEvent::Opened(s)) => {
                self.link_step(LinkEvent::Opened(s), now, &mut fx)
            }
            Event::Socket(SocketEvent::Closed { socket, code }) => {
                if self.link.socket() == Some(socket) {
                    log::info!("[client] /ws closed (code {code:?})");
                }
                if code == Some(crate::link::HOST_GOING_AWAY) {
                    self.link_step(LinkEvent::HostGone(socket), now, &mut fx);
                } else {
                    self.link_step(LinkEvent::Closed(socket), now, &mut fx);
                }
                if self.link.socket() != Some(socket) {
                    self.reset_auth(socket);
                }
            }
            Event::Socket(SocketEvent::Text(s, text)) => {
                if self.link.socket() == Some(s) {
                    self.link_step(LinkEvent::Heard(s), now, &mut fx);
                    self.frame(&text, now, &mut fx);
                }
            }
            Event::Socket(SocketEvent::Signed { .. }) => {}
            Event::Command(command) => self.command(command, now, &mut fx),
        }
        self.keep_background(&mut fx);
        fx
    }
}

impl WsClient {
    /// The connection settings this client was built with.
    #[must_use]
    pub fn config(&self) -> &Config {
        &self.config
    }

    #[must_use]
    pub fn new(config: Config) -> Self {
        Self {
            link: LinkMachine::new(config.seed, Liveness::Heartbeat),
            ledger: Ledger::new(&config, Carrier::Ws),
            config,
            next_request: 0,
            history: None,
            inflight: BTreeMap::new(),
            sessions: BTreeMap::new(),
            watches: BTreeMap::new(),
            auth: AuthState::Idle,
            pending_device_host: None,
        }
    }

    /// The session's cursor, for a caller that persists it.
    #[must_use]
    pub fn cursor(&self, session_id: &str) -> Option<&Cursor> {
        self.sessions.get(session_id).map(|s| &s.cursor)
    }

    #[must_use]
    pub fn link(&self) -> &LinkMachine {
        &self.link
    }

    pub(crate) fn route_refused(&mut self, socket: Attempt, code: String, message: String, now: f64) -> Fx {
        let mut fx = Effects::none();
        self.link_step(LinkEvent::Opened(socket), now, &mut fx);
        self.link_step(LinkEvent::AuthRefused { socket, code, message, fatal: true }, now, &mut fx);
        fx
    }

    fn link_step(&mut self, event: LinkEvent, now: f64, fx: &mut Fx) {
        for effect in self.link.step(event, now) {
            match effect {
                LinkEffect::Open(socket) => fx.push(Effect::Open {
                    socket,
                    url: self.config.socket_url(Self::PATH),
                }),
                LinkEffect::Close(socket) => fx.push(Effect::Close { socket }),
                LinkEffect::Authenticate(socket) => {
                    if self.config.device.is_some() {
                        let deadline = now + DEVICE_CHALLENGE_WAIT_S;
                        self.auth = AuthState::WaitingChallenge { socket, deadline };
                        fx.push(Effect::WakeAt(deadline));
                    } else {
                        self.send_legacy_authenticate(socket, fx);
                    }
                }
                LinkEffect::Ping(socket) => {
                    self.send(
                        socket,
                        Purpose::Ping,
                        WsRequestType::Ping,
                        json!({}),
                        None,
                        fx,
                    );
                }
                LinkEffect::Lifecycle { socket, background } => fx.push(Effect::Send {
                    socket,
                    text: if background { BACKGROUND_FRAME } else { FOREGROUND_FRAME }.to_owned(),
                }),
                LinkEffect::WakeAt(due) => fx.push(Effect::WakeAt(due)),
                LinkEffect::Up(socket) => self.up(socket, now, fx),
                LinkEffect::Down => self.down(fx),
                LinkEffect::Status(status) => fx.push(Effect::Output(Output::Status(status))),
            }
        }
    }

    fn send_legacy_authenticate(&mut self, socket: Attempt, fx: &mut Fx) {
        let payload = AcpAuthenticatePayload {
            token: self.config.token.clone(),
            protocol_version: WS_PROTOCOL_VERSION,
            device_id: self.config.device_id.clone(),
            client_instance_id: self.config.client_instance_id.clone(),
            host_local_token: self.config.host_local.as_ref().and_then(HostLocalCredential::read),
        };
        let payload = serde_json::to_value(payload).unwrap_or(Value::Null);
        self.auth = AuthState::Legacy;
        self.send(
            socket,
            Purpose::Authenticate { device: false },
            WsRequestType::Authenticate,
            payload,
            None,
            fx,
        );
    }

    /// Build and send the signed v2 authenticate for one pinned host challenge.
    fn send_device_authenticate(&mut self, socket: Attempt, challenge: AuthChallenge, now: f64, fx: &mut Fx) {
        let Some(device) = &self.config.device else {
            return self.send_legacy_authenticate(socket, fx);
        };
        if !crate::host_pin::admits(&self.config, &challenge.host_id, "/ws") {
            self.link_step(
                LinkEvent::AuthRefused {
                    socket,
                    code: crate::host_pin::HOST_ID_MISMATCH.into(),
                    message: crate::host_pin::MISMATCH_MESSAGE.into(),
                    fatal: true,
                },
                now,
                fx,
            );
            return;
        }
        let _ = device.restore(&challenge.host_id);
        let mut payload = match device.payload(&challenge, self.config.token.as_deref(), false) {
            Ok(payload) => payload,
            Err(DeviceAuthError::HostKeyChanged) => {
                log::warn!("[client] host key changed for {}", challenge.host_id);
                // A pairing fragment minted for another host is the mismatch: recovery discards
                // that secret and keeps this host's saved credential (React's HostKeyChanged path
                // only runs `clearInitialDevicePairing`); a stored-key mismatch clears this host.
                self.pending_device_host =
                    (!device.pairing_mismatches(&challenge)).then(|| challenge.host_id.clone());
                self.link_step(
                    LinkEvent::AuthRefused {
                        socket,
                        code: "HOST_KEY_CHANGED".into(),
                        message: "the host key changed; pair this device again".into(),
                        fatal: true,
                    },
                    now,
                    fx,
                );
                return;
            }
            Err(error) => {
                log::warn!("[client] signed device authentication unavailable: {error:?}");
                self.link_step(
                    LinkEvent::AuthRefused {
                        socket,
                        code: "DEVICE_AUTH_UNAVAILABLE".into(),
                        message: "the device credential could not sign this challenge".into(),
                        fatal: true,
                    },
                    now,
                    fx,
                );
                return;
            }
        };
        payload["protocolVersion"] = json!(WS_PROTOCOL_VERSION);
        payload["clientInstanceId"] = json!(self.config.client_instance_id);
        if payload.get("deviceId").is_none() {
            payload["deviceId"] = json!(self.config.device_id);
        }
        self.pending_device_host = Some(challenge.host_id.clone());
        // Not part of the signed transcript. The server compares it in
        // constant time and grants host-local only to a direct loopback peer.
        if let Some(token) = self.config.host_local.as_ref().and_then(HostLocalCredential::read) {
            payload["hostLocalToken"] = json!(token);
        }
        self.auth = AuthState::Device {
            socket,
            challenge,
        };
        self.send(
            socket,
            Purpose::Authenticate { device: true },
            WsRequestType::Authenticate,
            payload,
            None,
            fx,
        );
    }

    fn reset_auth(&mut self, socket: Attempt) {
        let matches = match &self.auth {
            AuthState::WaitingChallenge { socket: s, .. }
            | AuthState::Device { socket: s, .. }
            | AuthState::WaitingApproval { socket: s, .. } => *s == socket,
            AuthState::Idle | AuthState::Legacy => false,
        };
        if matches {
            self.auth = AuthState::Idle;
        }
    }

    /// The challenge fallback timer and approval polling timer.
    fn auth_tick(&mut self, now: f64, fx: &mut Fx) {
        match self.auth.clone() {
            AuthState::WaitingChallenge { socket, deadline } if now >= deadline => {
                if self.link.socket() == Some(socket) {
                    self.send_legacy_authenticate(socket, fx);
                }
            }
            AuthState::WaitingApproval {
                socket,
                host_id: _,
                next_poll,
            } if now >= next_poll => {
                let in_flight = self
                    .inflight
                    .values()
                    .any(|purpose| matches!(purpose, Purpose::AuthStatus));
                if !in_flight && self.link.socket() == Some(socket) {
                    self.send(
                        socket,
                        Purpose::AuthStatus,
                        WsRequestType::GetAuthStatus,
                        json!({}),
                        None,
                        fx,
                    );
                }
                self.auth = AuthState::WaitingApproval {
                    socket,
                    host_id: match &self.auth {
                        AuthState::WaitingApproval { host_id, .. } => host_id.clone(),
                        _ => String::new(),
                    },
                    next_poll: now + DEVICE_APPROVAL_POLL_S,
                };
                fx.push(Effect::WakeAt(now + DEVICE_APPROVAL_POLL_S));
            }
            _ => {}
        }
    }

    fn send(
        &mut self,
        socket: Attempt,
        purpose: Purpose,
        kind: WsRequestType,
        payload: Value,
        command_id: Option<String>,
        fx: &mut Fx,
    ) -> String {
        self.next_request += 1;
        let id = format!("r{}", self.next_request);
        let request = WsRequest {
            id: id.clone(),
            kind,
            payload,
            command_id,
        };
        match serde_json::to_string(&request) {
            Ok(text) => {
                self.inflight.insert(id.clone(), purpose);
                fx.push(Effect::Send { socket, text });
            }
            Err(e) => log::error!("[client] could not encode {kind:?}: {e}"),
        }
        id
    }

    /// Send a raw-type ledger frame. Unlike a one-off raw call, its reply wakes the
    /// ledger through `Purpose::Call`, so a socket loss requeues it rather than failing it.
    fn send_raw(
        &mut self,
        socket: Attempt,
        purpose: Purpose,
        kind: String,
        payload: Value,
        command_id: Option<String>,
        fx: &mut Fx,
    ) -> String {
        self.next_request += 1;
        let id = format!("r{}", self.next_request);
        let frame = raw_frame(&id, &kind, payload, command_id);
        match serde_json::to_string(&frame) {
            Ok(text) => {
                self.inflight.insert(id.clone(), purpose);
                fx.push(Effect::Send { socket, text });
            }
            Err(e) => log::error!("[client] could not encode {kind}: {e}"),
        }
        id
    }

    fn command(&mut self, command: Command, now: f64, fx: &mut Fx) {
        match command {
            Command::Subscribe { session_id, cursor } => {
                self.sessions.insert(
                    session_id.clone(),
                    Session {
                        cursor,
                        sync: Sync::Offline,
                        turns: BTreeSet::new(),
                    },
                );
                if let Some(socket) = self.link.live() {
                    self.subscribe(socket, &session_id, fx);
                }
            }
            Command::Unsubscribe { session_id } => {
                self.forget_session(&session_id);
                self.sessions.remove(&session_id);
            }
            Command::Watch { watch, scope } => {
                let key = (watch, scope);
                self.watches.insert(key.clone(), WatchSync::Offline);
                if let Some(socket) = self.link.live() {
                    self.request_watch(socket, key, 0, fx);
                }
            }
            Command::Unwatch { watch, scope } => {
                let key = (watch, scope.clone());
                self.forget_watch(&key);
                self.watches.remove(&key);
                if let Some(socket) = self.link.live() {
                    let payload = json!({ "watch": watch, "scope": scope });
                    self.send(
                        socket,
                        Purpose::Unwatch,
                        WsRequestType::Unwatch,
                        payload,
                        None,
                        fx,
                    );
                }
            }
            Command::Call {
                call,
                kind,
                payload,
                ledgered,
            } => {
                let prompted = prompt_command_id(kind, &payload, ledgered);
                let kind = WsLedgerKind::Typed(kind);
                let added = match prompted {
                    Some(turn_id) => self.ledger.add_as(call, kind, payload, turn_id),
                    None => self.ledger.add(call, kind, payload, ledgered),
                };
                if !added {
                    log::error!("[client] call handle {call} is already in use");
                    let error = WsError {
                        code: "duplicate_call".into(),
                        message: format!("call handle {call} is already in use"),
                        details: None,
                    };
                    let result = Err(error);
                    return fx.push(Effect::Output(Output::Reply { call, result }));
                }
                self.flush_calls(now, fx);
            }
            Command::RawCall {
                call,
                kind,
                payload,
                command_id,
            } => {
                if let Some(command_id) = command_id {
                    let added = self
                        .ledger
                        .add_as(call, WsLedgerKind::Raw(kind), payload, command_id);
                    if !added {
                        log::error!("[client] call handle {call} is already in use");
                        let error = WsError {
                            code: "duplicate_call".into(),
                            message: format!("call handle {call} is already in use"),
                            details: None,
                        };
                        let result = Err(error);
                        return fx.push(Effect::Output(Output::Reply { call, result }));
                    }
                    self.flush_calls(now, fx);
                    return;
                }
                let Some(socket) = self.link.live() else {
                    let error = WsError {
                        code: "closed".into(),
                        message: format!("the socket is not live for {kind}"),
                        details: None,
                    };
                    return fx.push(Effect::Output(Output::Reply {
                        call,
                        result: Err(error),
                    }));
                };
                self.next_request += 1;
                let id = format!("r{}", self.next_request);
                let frame = raw_frame(&id, &kind, payload, None);
                match serde_json::to_string(&frame) {
                    Ok(text) => {
                        self.inflight
                            .insert(id, Purpose::RawCall(call, kind));
                        fx.push(Effect::Send { socket, text });
                    }
                    Err(e) => {
                        log::error!("[client] could not encode {kind}: {e}");
                        let error = WsError {
                            code: "encode_failed".into(),
                            message: e.to_string(),
                            details: None,
                        };
                        fx.push(Effect::Output(Output::Reply {
                            call,
                            result: Err(error),
                        }));
                    }
                }
            }
            Command::CancelPendingDevice => {
                if let Some(device) = &self.config.device {
                    let target_host = match &self.auth {
                        AuthState::WaitingApproval { host_id, .. } => Some(host_id.clone()),
                        AuthState::Device { challenge, .. } => Some(challenge.host_id.clone()),
                        _ => self.pending_device_host.clone(),
                    };
                    if let Some(host_id) = target_host {
                        device.clear_host(&host_id);
                    } else {
                        device.clear_pending_pairing();
                    }
                }
                self.pending_device_host = None;
                self.auth = AuthState::Idle;
                self.link_step(LinkEvent::Stop, now, fx);
            }
            Command::RetryHost => {
                if matches!(self.link.state, crate::link::Link::HostOffline) {
                    self.link_step(LinkEvent::Start, now, fx);
                }
            }
            Command::Visibility { hidden } => {
                self.link_step(LinkEvent::Visibility { hidden }, now, fx);
            }
        }
    }

    /// While the page is hidden, a step that put frames on the live socket ends them
    /// with `background`: the host drops its 5-minute ceiling on any other frame,
    /// keepalive pings included, and would judge a throttled or frozen page against
    /// 75 s again.
    fn keep_background(&self, fx: &mut Fx) {
        let Some(live) = self.link.live().filter(|_| self.link.hidden()) else {
            return;
        };
        let effects: Vec<&Effect<Output>> = match &*fx {
            Effects::None => Vec::new(),
            Effects::One(a) => vec![a],
            Effects::Two(a, b) => vec![a, b],
            Effects::Many(v) => v.iter().collect(),
        };
        let last = effects.into_iter().rev().find_map(|effect| match effect {
            Effect::Send { socket, text } if *socket == live => Some(text.as_str()),
            _ => None,
        });
        if last.is_some_and(|text| text != BACKGROUND_FRAME) {
            fx.push(Effect::Send { socket: live, text: BACKGROUND_FRAME.to_owned() });
        }
    }

    /// Put every due request on the live socket.
    fn flush_calls(&mut self, now: f64, fx: &mut Fx) {
        let Some(socket) = self.link.live() else {
            return;
        };
        for (call, given_up) in self.ledger.lapsed(WsLedgerKind::does_harm_twice) {
            log::warn!("[client] a request was not sent again: the host may have forgotten that it had it");
            // Who sends by name knows `closed` as "it may have happened".
            let code = match given_up.kind {
                WsLedgerKind::Typed(_) => WsErrorCode::OutcomeUnknown.as_str(),
                WsLedgerKind::Raw(_) => "closed",
            };
            let error = WsError {
                code: code.into(),
                message: "Troupe was offline too long to know whether this went through. Check before you try again.".into(),
                details: None,
            };
            fx.push(Effect::Output(Output::Reply { call, result: Err(error) }));
        }
        for call in self.ledger.due(now) {
            let Some(c) = self.ledger.get(call) else {
                continue;
            };
            let (kind, payload, command_id) = (
                c.kind.clone(),
                c.payload.clone(),
                c.command_id.clone(),
            );
            let request = match kind {
                WsLedgerKind::Typed(kind) => {
                    let payload = cas_payload(kind, payload, command_id.as_deref());
                    self.send(socket, Purpose::Call(call), kind, payload, command_id, fx)
                }
                WsLedgerKind::Raw(kind) => {
                    self.send_raw(socket, Purpose::Call(call), kind, payload, command_id, fx)
                }
            };
            self.ledger.mark_sent(call, request);
        }
    }

    fn up(&mut self, socket: Attempt, now: f64, fx: &mut Fx) {
        let sessions: Vec<String> = self.sessions.keys().cloned().collect();
        for session_id in sessions {
            self.subscribe(socket, &session_id, fx);
        }
        let watches: Vec<WatchKey> = self
            .watches
            .iter()
            .filter(|(_, sync)| **sync != WatchSync::Refused)
            .map(|(key, _)| key.clone())
            .collect();
        for key in watches {
            self.request_watch(socket, key, 0, fx);
        }
        self.flush_calls(now, fx);
    }

    /// A newer subscribe or an unsubscribe replaces any subscribe or recover
    /// still in flight for the session, so its late reply is ignored.
    fn forget_session(&mut self, session_id: &str) {
        self.inflight.retain(
            |_, p| !matches!(p, Purpose::Subscribe(id) | Purpose::Recover(id) if id == session_id),
        );
    }

    fn down(&mut self, fx: &mut Fx) {
        let inflight = std::mem::take(&mut self.inflight);
        for purpose in inflight.into_values() {
            if let Purpose::RawCall(call, kind) = purpose {
                let error = WsError {
                    code: "closed".into(),
                    message: format!("the socket closed before {kind} was answered"),
                    details: None,
                };
                fx.push(Effect::Output(Output::Reply {
                    call,
                    result: Err(error),
                }));
            }
        }
        for session in self.sessions.values_mut() {
            session.sync = Sync::Offline;
        }
        for sync in self.watches.values_mut() {
            if *sync != WatchSync::Refused {
                *sync = WatchSync::Offline;
            }
        }
        for (call, c) in self.ledger.down() {
            let error = WsError {
                code: "closed".into(),
                message: format!("the socket closed before {:?} was answered", c.kind),
                details: None,
            };
            fx.push(Effect::Output(Output::Reply {
                call,
                result: Err(error),
            }));
        }
    }

    fn frame(&mut self, text: &str, now: f64, fx: &mut Fx) {
        let frame = match serde_json::from_str::<WsServerFrame>(text) {
            Ok(frame) => frame,
            Err(e) => {
                let value = serde_json::from_str::<Value>(text).unwrap_or_default();
                if let Some(reply) = self.unreadable_reply(&value) {
                    self.reply(reply, now, fx);
                    return;
                }
                if self.raw_event_frame(&value, now, fx) {
                    return;
                }
                log::warn!("[client] unreadable /ws frame ({} bytes): {e}", text.len());
                return;
            }
        };
        match frame {
            WsServerFrame::Reply(reply) => self.reply(reply, now, fx),
            WsServerFrame::Batch(batch) => {
                for event in batch.events {
                    self.event(event, now, fx);
                }
            }
            WsServerFrame::Event(event) => self.event(event, now, fx),
            WsServerFrame::Gap(gap) => self.session_item(&gap.sid, HeldItem::Gap, fx),
            WsServerFrame::Heartbeat(_) => {}
            WsServerFrame::Watch(frame) => self.watch_frame(frame, fx),
            other @ (WsServerFrame::CanvasCall(_) | WsServerFrame::CanvasLeaseLost(_)) => {
                fx.push(Effect::Output(Output::Unhandled(Box::new(other))));
            }
        }
    }

    /// The failure that settles a request whose reply `WsReply` cannot read, so no reply
    /// shape leaves its caller waiting. Without a code of its own nobody knows whether the
    /// command ran: that is `outcome_unknown`. A frame with a `type` is not a reply.
    fn unreadable_reply(&self, value: &Value) -> Option<WsReply> {
        let id = value.get("id").and_then(Value::as_str)?;
        if value.get("type").is_some() || !self.inflight.contains_key(id) {
            return None;
        }
        let said = |key: &str| value.get("err")?.get(key)?.as_str();
        let code = said("code").unwrap_or(WsErrorCode::OutcomeUnknown.as_str());
        let message = said("message")
            .unwrap_or("This app could not read the host's answer. Check whether it took effect.");
        log::warn!("[client] unreadable reply to {id}, settled as {code}");
        Some(WsReply::Err(WsErrReply {
            id: id.to_owned(),
            ok: False,
            err: WsError {
                code: code.to_owned(),
                message: message.to_owned(),
                details: None,
            },
            visible_at: None,
        }))
    }

    /// Fallback for `/ws` frames whose event `type` is outside `WsEventType` (such as
    /// `browser_agent_tab`, `browser_stop_changed`, `browser_tab_updated`, `browser_tab_closed`).
    /// Also handles `"events"` batches that mix known and raw events without dropping the batch.
    fn raw_event_frame(&mut self, value: &Value, now: f64, fx: &mut Fx) -> bool {
        if value.get("type").and_then(Value::as_str) == Some("events")
            && let Some(events) = value.get("events").and_then(Value::as_array)
        {
            for item in events {
                if let Ok(event) = serde_json::from_value::<WsEvent>(item.clone()) {
                    self.event(event, now, fx);
                } else {
                    self.emit_raw_event(item, fx);
                }
            }
            return true;
        }
        self.emit_raw_event(value, fx)
    }

    fn emit_raw_event(&mut self, value: &Value, fx: &mut Fx) -> bool {
        let Some((seq, kind, payload)) = raw_event(value) else {
            return false;
        };
        let sid = value.get("sid").and_then(Value::as_str).map(str::to_owned);
        if let Some(session_id) = sid.as_deref()
            && seq > 0
            && self.sessions.contains_key(session_id)
        {
            self.session_item(session_id, HeldItem::Raw { seq, kind, payload }, fx);
            return true;
        }
        fx.push(Effect::Output(Output::RawEvent {
            sid,
            seq,
            kind,
            payload,
        }));
        true
    }

    fn reply(&mut self, reply: WsReply, now: f64, fx: &mut Fx) {
        let (id, result) = match reply {
            WsReply::Ok(ok) => (ok.id, Ok(ok.payload)),
            WsReply::Err(err) => (err.id, Err(err.err)),
        };
        let Some(purpose) = self.inflight.remove(&id) else {
            return;
        };
        let Some(socket) = self.link.socket() else {
            return;
        };
        match purpose {
            Purpose::Authenticate { device } => match result {
                Ok(payload) => {
                    if device && !self.device_authenticated(socket, payload.clone(), now, fx) {
                        return;
                    }
                    self.finish_authenticated(socket, payload, now, fx);
                }
                Err(e) => {
                    if device
                        && let AuthState::Device { challenge, .. } = &self.auth
                        && let Some(auth) = &self.config.device
                    {
                        auth.refused(&challenge.host_id, &e.code);
                    }
                    let refusal = device_refusal_kind(&e.code);
                    if device && matches!(refusal, Some(RefusalKind::Pending)) {
                        fx.push(Effect::Output(Output::DeviceWaiting {
                            approval_code: None,
                        }));
                    }
                    let fatal = matches!(
                        refusal,
                        Some(RefusalKind::Revoked | RefusalKind::Rejected | RefusalKind::RePair)
                    ) || e.code == "AUTH_INVALID_SECRET"
                        || [
                            WsErrorCode::Unauthorized,
                            WsErrorCode::ProtocolVersionMismatch,
                            WsErrorCode::InvalidClientIdentity,
                        ]
                        .iter()
                        .any(|c| c.as_str() == e.code);
                    let refused = LinkEvent::AuthRefused {
                        socket,
                        code: e.code,
                        message: e.message,
                        fatal,
                    };
                    self.link_step(refused, now, fx);
                }
            },
            Purpose::AuthStatus => self.auth_status_replied(socket, result, now, fx),
            Purpose::Ping | Purpose::Unwatch => {}
            Purpose::Subscribe(session_id) => self.subscribed(socket, session_id, result, fx),
            Purpose::Recover(session_id) => self.recovered(session_id, result, fx),
            Purpose::Watch(key) => {
                if let Err(error) = result {
                    self.watch_refused(key, error, now, fx);
                }
            }
            Purpose::Call(call) => {
                let still_running =
                    self.ledger.get(call).is_some_and(|c| {
                        c.command_id.is_some()
                            && !matches!(&c.kind, WsLedgerKind::Typed(WsRequestType::SendPrompt))
                    }) && matches!(&result, Ok(p) if is_in_progress_receipt(p.as_ref()));
                if still_running {
                    let retry_at = self.ledger.mark_in_progress(call, now);
                    fx.push(Effect::WakeAt(retry_at));
                } else if self.ledger.take(call).is_some() {
                    fx.push(Effect::Output(Output::Reply { call, result }));
                }
            }
            Purpose::RawCall(call, _) => {
                fx.push(Effect::Output(Output::Reply { call, result }));
            }
        }
    }

    /// Enroll a signed device and decide whether authentication may finish.
    /// False means the device is pending or was refused; the link must not go
    /// live on this socket.
    fn device_authenticated(
        &mut self,
        socket: Attempt,
        payload: Option<Value>,
        now: f64,
        fx: &mut Fx,
    ) -> bool {
        let AuthState::Device { challenge, .. } = self.auth.clone() else {
            return true;
        };
        let Some(raw) = payload else {
            return true;
        };
        let host_matches = raw
            .get("host")
            .and_then(|host| {
                Some((
                    host.get("id")?.as_str()?,
                    host.get("publicSpki")?.as_str()?,
                ))
            })
            .is_none_or(|(id, spki)| id == challenge.host_id && spki == challenge.public_spki);
        if !host_matches {
            self.link_step(
                LinkEvent::AuthRefused {
                    socket,
                    code: "HOST_KEY_CHANGED".into(),
                    message: "the authenticated host did not match its pinned key".into(),
                    fatal: true,
                },
                now,
                fx,
            );
            return false;
        }
        if let Some(device) = &self.config.device {
            device.enrolled(&challenge.host_id, &raw);
        }
        let approval = raw
            .get("device")
            .and_then(|device| device.get("approval"))
            .and_then(Value::as_str);
        if approval == Some("pending") {
            let approval_code = raw
                .get("approvalCode")
                .and_then(Value::as_str)
                .filter(|code| !code.is_empty())
                .map(str::to_owned);
            let next_poll = now + DEVICE_APPROVAL_POLL_S;
            self.pending_device_host = Some(challenge.host_id.clone());
            self.auth = AuthState::WaitingApproval {
                socket,
                host_id: challenge.host_id,
                next_poll,
            };
            fx.push(Effect::Output(Output::DeviceWaiting { approval_code }));
            fx.push(Effect::WakeAt(next_poll));
            return false;
        }
        true
    }

    /// The shared successful-authenticate path for legacy and approved signed devices.
    fn finish_authenticated(
        &mut self,
        socket: Attempt,
        payload: Option<Value>,
        now: f64,
        fx: &mut Fx,
    ) {
        let reply: AuthenticatedReply = payload
            .and_then(|p| serde_json::from_value::<AuthenticatedReplyWire>(p).ok())
            .unwrap_or_default()
            .into();
        // The link may refuse a reply past the handshake budget; report it only
        // once the socket went live. `Up` resubscribes with the negotiated mode.
        let before = std::mem::replace(&mut self.history, reply.history_mode);
        let mut up = Effects::none();
        self.link_step(LinkEvent::AuthOk(socket), now, &mut up);
        if self.link.live() == Some(socket) {
            self.pending_device_host = None;
            fx.push(Effect::Output(Output::Authenticated(reply)));
        } else {
            self.history = before;
        }
        fx.extend(up);
    }

    fn halt_device_approval(&mut self, socket: Attempt, code: &str, now: f64, fx: &mut Fx) {
        if let AuthState::WaitingApproval { host_id, .. } = &self.auth
            && let Some(device) = &self.config.device
        {
            device.refused(host_id, code);
        }
        self.link_step(
            LinkEvent::AuthRefused {
                socket,
                code: code.to_owned(),
                message: "device approval was refused".into(),
                fatal: true,
            },
            now,
            fx,
        );
    }

    /// Poll answers while a device is pending. Transport-shaped failures are not
    /// approval decisions: they keep the credential and polling continues.
    fn auth_status_replied(
        &mut self,
        socket: Attempt,
        result: Result<Option<Value>, WsError>,
        now: f64,
        fx: &mut Fx,
    ) {
        let AuthState::WaitingApproval { host_id, .. } = self.auth.clone() else {
            return;
        };
        match result {
            Ok(payload) => {
                let approval = payload
                    .as_ref()
                    .and_then(|p| p.get("approval"))
                    .and_then(Value::as_str);
                match approval {
                    Some("pending") => {
                        let next = now + DEVICE_APPROVAL_POLL_S;
                        self.auth = AuthState::WaitingApproval {
                            socket,
                            host_id,
                            next_poll: next,
                        };
                        fx.push(Effect::WakeAt(next));
                    }
                    Some("approved") => {
                        // React closes here: the next fresh socket authenticates with
                        // the enrolled credential and only then leaves the waiting gate.
                        fx.push(Effect::Close { socket });
                    }
                    _ => self.halt_device_approval(socket, "DEVICE_REJECTED", now, fx),
                }
            }
            Err(error) => {
                let terminal = device_refusal_kind(&error.code).is_some_and(|kind| {
                    matches!(kind, RefusalKind::Revoked | RefusalKind::Rejected | RefusalKind::RePair)
                });
                if terminal {
                    self.halt_device_approval(socket, &error.code, now, fx);
                } else {
                    let next = now + DEVICE_APPROVAL_POLL_S;
                    self.auth = AuthState::WaitingApproval {
                        socket,
                        host_id,
                        next_poll: next,
                    };
                    fx.push(Effect::WakeAt(next));
                }
            }
        }
    }

    fn subscribe(&mut self, socket: Attempt, session_id: &str, fx: &mut Fx) {
        self.forget_session(session_id);
        let Some(session) = self.sessions.get_mut(session_id) else {
            return;
        };
        let cursor = &session.cursor;
        if cursor.last_seq > 0 && cursor.log_epoch.is_none() {
            // A cursor without the epoch it was issued under cannot be checked.
            session.cursor = Cursor::default();
            self.recover(socket, session_id, Held::default(), fx);
            return;
        }
        let mut payload = json!({ "sessionId": session_id, "lastSeq": cursor.last_seq });
        if let Some(epoch) = &cursor.log_epoch {
            payload["logEpoch"] = json!(epoch);
        }
        session.sync = Sync::Subscribing(Held::default());
        self.send(
            socket,
            Purpose::Subscribe(session_id.to_owned()),
            WsRequestType::Subscribe,
            payload,
            None,
            fx,
        );
    }

    /// Install a snapshot, or on a live-only host restart from live events.
    fn recover(&mut self, socket: Attempt, session_id: &str, held: Held, fx: &mut Fx) {
        self.forget_session(session_id);
        let Some(session) = self.sessions.get_mut(session_id) else {
            return;
        };
        session.turns.clear();
        if self.history == Some(HistoryMode::LiveOnly) {
            session.cursor = Cursor::default();
            session.sync = Sync::Subscribing(held);
            let payload = json!({ "sessionId": session_id });
            self.send(
                socket,
                Purpose::Subscribe(session_id.to_owned()),
                WsRequestType::Subscribe,
                payload,
                None,
                fx,
            );
            fx.push(Effect::Output(Output::Degraded {
                session_id: session_id.to_owned(),
            }));
            return;
        }
        session.sync = Sync::Recovering(held);
        let payload = json!({ "sessionId": session_id });
        let purpose = Purpose::Recover(session_id.to_owned());
        self.send(
            socket,
            purpose,
            WsRequestType::RecoverSessionSnapshot,
            payload,
            None,
            fx,
        );
    }

    fn subscribed(
        &mut self,
        socket: Attempt,
        session_id: String,
        result: Result<Option<Value>, WsError>,
        fx: &mut Fx,
    ) {
        let Some(session) = self.sessions.get_mut(&session_id) else {
            return;
        };
        let held = match std::mem::replace(&mut session.sync, Sync::Offline) {
            Sync::Subscribing(held) => held,
            other => {
                session.sync = other;
                return;
            }
        };
        let payload = match result {
            Err(e) if e.code == WsErrorCode::Stale.as_str() => {
                log::info!("[client] session {session_id} cursor is stale; installing a snapshot", session_id = redact_session_id(&session_id));
                return self.recover(socket, &session_id, held, fx);
            }
            Err(error) => return self.lose(session_id, error, fx),
            Ok(payload) => payload,
        };
        let Some(reply) =
            payload.and_then(|p| serde_json::from_value::<SessionSubscribeReply>(p).ok())
        else {
            let error = WsError {
                code: "bad_reply".into(),
                message: "unreadable subscribe reply".into(),
                details: None,
            };
            return self.lose(session_id, error, fx);
        };
        let cursor = &mut session.cursor;
        if cursor.last_seq > 0
            && cursor
                .log_epoch
                .as_ref()
                .is_some_and(|e| *e != reply.log_epoch)
        {
            log::info!(
                "[client] session {session_id} log epoch changed under the cursor; installing a snapshot",
                session_id = redact_session_id(&session_id)
            );
            *cursor = Cursor::default();
            return self.recover(socket, &session_id, held, fx);
        }
        cursor.log_epoch = Some(reply.log_epoch.clone());
        cursor.head_seq = reply.head_seq;
        session.sync = Sync::Live;
        fx.push(Effect::Output(Output::Subscribed(reply)));
        self.release(&session_id, held, fx);
    }

    fn recovered(
        &mut self,
        session_id: String,
        result: Result<Option<Value>, WsError>,
        fx: &mut Fx,
    ) {
        let Some(session) = self.sessions.get_mut(&session_id) else {
            return;
        };
        let held = match std::mem::replace(&mut session.sync, Sync::Offline) {
            Sync::Recovering(held) => held,
            other => {
                session.sync = other;
                return;
            }
        };
        let snapshot = match result {
            Ok(payload) => payload.and_then(read_snapshot),
            Err(error) => return self.lose(session_id, error, fx),
        };
        let Some((snapshot, mut raw)) = snapshot else {
            let error = WsError {
                code: "bad_reply".into(),
                message: "unreadable snapshot".into(),
                details: None,
            };
            return self.lose(session_id, error, fx);
        };
        // A place in another log says nothing about this one, and the raw events of a log that was
        // not followed are history: a browser tab they opened can be long gone.
        let same_log = session.cursor.log_epoch.as_ref() == Some(&snapshot.log_epoch);
        let shown = if same_log { session.cursor.last_seq } else { 0 };
        if !same_log {
            raw.clear();
        }
        // The host keeps some raw events out of its log. Those are only among the held ones.
        for item in &held.items {
            if let HeldItem::Raw { seq, kind, payload } = item {
                raw.entry(*seq).or_insert_with(|| (kind.clone(), payload.clone()));
            }
        }
        let watermark = snapshot.watermark;
        session.cursor = Cursor {
            log_epoch: Some(snapshot.log_epoch.clone()),
            last_seq: snapshot.watermark,
            head_seq: snapshot.head_seq,
        };
        session.turns = snapshot
            .events
            .iter()
            .filter(|e| e.kind == WsEventType::PromptComplete)
            .filter_map(|e| e.payload.get("turnId").and_then(Value::as_str))
            .map(str::to_owned)
            .collect();
        session.sync = Sync::Live;
        // The snapshot holds typed events only. The raw ones nobody was shown go out before it:
        // once it is installed, everything up to its watermark counts as seen. `release` skips
        // them then.
        for (seq, (kind, payload)) in raw {
            if seq > shown && seq <= watermark {
                fx.push(Effect::Output(Output::RawEvent { sid: Some(session_id.clone()), seq, kind, payload }));
            }
        }
        fx.push(Effect::Output(Output::Snapshot(snapshot)));
        self.release(&session_id, held, fx);
    }

    fn lose(&mut self, session_id: String, error: WsError, fx: &mut Fx) {
        log::warn!("[client] session {session_id} refused: {}", error.code, session_id = redact_session_id(&session_id));
        self.sessions.remove(&session_id);
        fx.push(Effect::Output(Output::SessionLost { session_id, error }));
    }

    /// Judge what a sync held, in arrival order, against the cursor its reply set.
    fn release(&mut self, session_id: &str, held: Held, fx: &mut Fx) {
        if held.lost {
            self.session_item(session_id, HeldItem::Gap, fx);
        }
        for item in held.items {
            self.session_item(session_id, item, fx);
        }
    }

    fn event(&mut self, event: WsEvent, now: f64, fx: &mut Fx) {
        if event.kind == WsEventType::AuthRequired {
            return;
        }
        if event.kind == WsEventType::AuthChallenge {
            let Ok(challenge) = serde_json::from_value::<AuthChallenge>(event.payload) else {
                log::warn!("[client] unreadable authChallenge frame");
                return;
            };
            if let AuthState::WaitingChallenge { socket, .. } = self.auth
                && self.link.socket() == Some(socket)
                && self.config.device.is_some()
            {
                self.send_device_authenticate(socket, challenge, now, fx);
            }
            return;
        }
        match event.sid.clone() {
            Some(sid) if event.seq > 0 => self.session_item(&sid, HeldItem::Event(event), fx),
            _ => fx.push(Effect::Output(Output::Event(event))),
        }
    }

    /// Route one event or gap of a session through its sync state.
    fn session_item(&mut self, session_id: &str, item: HeldItem, fx: &mut Fx) {
        let Some(socket) = self.link.live() else {
            return;
        };
        let Some(session) = self.sessions.get_mut(session_id) else {
            return;
        };
        match &mut session.sync {
            Sync::Subscribing(held) | Sync::Recovering(held) => return held.push(item),
            Sync::Offline => return,
            Sync::Live => {}
        }
        let Some(seq) = item.seq() else {
            log::info!("[client] session {session_id} gap frame; installing a snapshot", session_id = redact_session_id(&session_id));
            return self.recover(socket, session_id, Held::default(), fx);
        };
        match session.cursor.judge(seq) {
            Verdict::Duplicate => {}
            Verdict::Gap => {
                log::info!(
                    "[client] session {session_id} seq {seq} after {}; installing a snapshot",
                    session.cursor.last_seq.max(session.cursor.head_seq),
                    session_id = redact_session_id(&session_id)
                );
                let mut held = Held::default();
                held.push(item);
                self.recover(socket, session_id, held, fx);
            }
            Verdict::Apply => {
                session.cursor.last_seq = seq;
                match item {
                    HeldItem::Event(event) => {
                        if event.kind == WsEventType::PromptComplete {
                            let turn = event
                                .payload
                                .get("turnId")
                                .and_then(Value::as_str)
                                .map(str::to_owned);
                            if let Some(turn) = turn
                                && !session.turns.insert(turn)
                            {
                                return;
                            }
                        }
                        fx.push(Effect::Output(Output::Event(event)));
                    }
                    HeldItem::Raw { seq, kind, payload } => fx.push(Effect::Output(Output::RawEvent {
                        sid: Some(session_id.to_owned()),
                        seq,
                        kind,
                        payload,
                    })),
                    HeldItem::Gap => {}
                }
            }
        }
    }
}

fn raw_frame(id: &str, kind: &str, payload: Value, command_id: Option<String>) -> Value {
    let mut frame = json!({ "id": id, "type": kind, "payload": payload });
    if let Some(command_id) = command_id {
        frame["command_id"] = json!(command_id);
    }
    frame
}

/// The host takes a prompt's `turnId` as its `commandId` and refuses any other.
fn prompt_command_id(kind: WsRequestType, payload: &Value, ledgered: bool) -> Option<String> {
    if !ledgered || kind != WsRequestType::SendPrompt {
        return None;
    }
    payload.get("turnId").and_then(Value::as_str).map(str::to_owned)
}

/// Whether a second run of the request does harm once the host has forgotten its command id. The
/// host knows the others without the id, refuses the second run, or ends up the same after it.
/// `lapse_tests.rs` holds the reason for each kind, and fails for one nobody decided on.
pub(crate) fn runs_twice_with_harm(kind: WsRequestType) -> bool {
    use WsRequestType::*;
    match kind {
        // The agent gets the input twice. A stop names its turn, so it can go out again.
        SteerPrompt => true,
        // The devices that connected with the new link are thrown out again.
        ListenersRotateToken => true,
        // A second one is there.
        AddClaudeAccount | AddCodexAccount | AddAntigravityAccount | SshDuplicateProfile => true,
        // It starts once more, after the first one is done.
        StartCodexAccountLogin | StartAntigravityAccountLogin | AuthenticateAgent | SshSessionOpen => true,
        // The sign-in it was for is long over, and a newer login would go.
        LogoutAgent => true,
        // By then another file can be at the path.
        SftpUpload | SftpDownload | SftpDelete | SftpRename => true,
        // A teammate does it twice, or is asked twice.
        CrewRoutineRunNow | CrewRoutineAsk | CrewIdeaStart | CrewMemberMemoryTidy => true,
        // A second one is there, or one that somebody removed since is back.
        CrewRoutineSave | CrewLookSave | CrewSkillWrite | CrewSkillGive | CrewMemberMemoryAdd => true,
        // What somebody decided since is taken back: what a teammate may do alone, what it reaches,
        // whether it works at all.
        CrewRuleSetEnabled | CrewRoutineApprove | CrewRoutineSetEnabled | CrewAddressForget => true,
        CrewFolderAdd | CrewFolderRemove | CrewProjectsSet | DeviceSetCanApprove | CrewSetPaused => true,
        CrewTopicUnmute => true,
        CrewMemberUpsert | CrewMemberLetGo | CrewGroupUpsert | CrewSkillSet | CrewSkillUndo => true,
        CrewMemberMemoryRemove | CrewMemberMemoryEverywhere | CrewRememberedSet => true,
        CrewMessengerConnect | CrewMessengerSet | CrewMessengerDisconnect => true,
        _ => false,
    }
}

/// A `shared/cas` write or delete carries its `commandId` in the payload, where the host's store
/// reads it (`StoreWritePayload.commandId`) and where the React client puts it; the envelope's
/// id alone is refused with `VALIDATION_ERROR`. The ledger's id is copied in, so a resend after
/// a dropped socket carries the same one. A payload that names its own id keeps it.
fn cas_payload(kind: WsRequestType, mut payload: Value, command_id: Option<&str>) -> Value {
    if !matches!(kind, WsRequestType::StoreWrite | WsRequestType::StoreDelete) {
        return payload;
    }
    let cas = payload.get("key").and_then(Value::as_str).is_some_and(|key| key.starts_with("shared/cas/"));
    if let (true, Some(id), Some(fields)) = (cas, command_id, payload.as_object_mut()) {
        fields.entry("commandId").or_insert_with(|| Value::from(id));
    }
    payload
}
