//! The `/terminal/ws` machine: attach to terminals with their claims, replay
//! the output a client has not seen, and keep each terminal's byte stream
//! contiguous across reconnects.
//!
//! A terminal is attached with the claim its `spawn` (or `rotate_claim`,
//! `list_preserved`) issued and the cursor `(logEpoch, lastSeq)` of the bytes
//! already shown. Every authenticated socket re-attaches every terminal from
//! its cursor; the host's `replay` frame carries only the unseen chunks, or
//! `reset` when the cursor belongs to another log.

use std::collections::BTreeMap;

use rune_core::machine::{Attempt, Effects};
use serde_json::{Value, json};
use troupe_protocol::terminal::{
    TerminalAttachResult, TerminalOutputFormat, TerminalStateSnapshot, WebTerminalErrReply, WebTerminalErrorCode,
    WebTerminalEventPayload, WebTerminalFrame, WebTerminalOkReply, WebTerminalReply,
    WebTerminalRequest, WebTerminalRequestType,
};
use troupe_protocol::{False, True};

use crate::device::{RefusalKind, device_refusal_kind};
use crate::ledger::{Carrier, Ledger, is_in_progress_receipt};
use crate::link::{LinkEffect, LinkEvent, LinkMachine, Liveness, Status};
use crate::machine::{CallId, Config, Effect, Event, Machine, SocketEvent};
use crate::ws::DEVICE_CHALLENGE_WAIT_S;

#[path = "terminal_auth.rs"]
mod auth;
#[path = "terminal_frame.rs"]
mod frame;

#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    /// Attach with `claim`, showing nothing yet (`last_seq` 0) or resuming a
    /// stream the app already shows.
    Attach {
        terminal_id: String,
        claim: String,
        log_epoch: Option<String>,
        last_seq: u64,
    },
    Detach {
        terminal_id: String,
    },
    /// Send one request. Ledgered kinds: `spawn`, `write`, `kill`,
    /// `rotate_claim`, `revoke_claim`.
    Call {
        call: CallId,
        kind: WebTerminalRequestType,
        payload: Value,
        ledgered: bool,
    },
    /// Ask again after the host stopped (`Close` 1001). No-op in any other state.
    RetryHost,
    /// The `/ws` link reached the computer `host_id` at `base_url`: dial there from
    /// the next socket on, and sign for that computer only. A socket still
    /// connecting is given up for it; a live one stays. The first one starts a
    /// client that waits for it ([`TerminalClient::awaiting_route`]).
    Route {
        host_id: String,
        base_url: String,
    },
    /// The page shows again after `away_s` seconds: a socket that may have died unseen is
    /// replaced, and every terminal attaches again where it was.
    Returned {
        away_s: f64,
    },
}

/// A failed `/terminal/ws` request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TermError {
    pub code: String,
    pub message: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Output {
    Status(Status),
    /// The attach landed; `replayed` holds the chunks the app had not shown.
    /// With `reset` the app clears what it shows first.
    Replay {
        terminal_id: String,
        reset: bool,
        gap: bool,
        bytes: Vec<u8>,
        snapshot: TerminalStateSnapshot,
    },
    Attached(TerminalAttachResult),
    /// Live output, contiguous with everything before it.
    Data {
        terminal_id: String,
        seq: u64,
        bytes: Vec<u8>,
    },
    Event(WebTerminalEventPayload),
    /// The host refused the claim (a restarted host, a claim that was revoked
    /// or replaced). The machine forgets the terminal; an attach from
    /// `(log_epoch, last_seq)` goes on after what the app shows.
    Lost {
        terminal_id: String,
        log_epoch: Option<String>,
        last_seq: u64,
        error: TermError,
    },
    Reply {
        call: CallId,
        result: Result<Value, TermError>,
    },
}

type Fx = Effects<Effect<Output>>;

#[derive(Clone, Debug, PartialEq)]
enum Sync {
    Offline,
    Attaching,
    Live,
}

#[derive(Clone, Debug, PartialEq)]
struct Terminal {
    claim: String,
    log_epoch: Option<String>,
    last_seq: u64,
    sync: Sync,
    /// Output went missing after the replay of the attach on its way, so
    /// another one follows its answer.
    behind: bool,
}

#[derive(Clone, Debug, PartialEq)]
enum Purpose {
    Authenticate,
    Attach(String),
    Detach,
    Call(CallId),
}

pub struct TerminalClient {
    config: Config,
    /// The address the next dial moves `config` to ([`Command::Route`]).
    next_base: Option<String>,
    /// Nothing is dialed before the first [`Command::Route`].
    awaits_route: bool,
    link: LinkMachine,
    next_request: u64,
    inflight: BTreeMap<String, Purpose>,
    terminals: BTreeMap<String, Terminal>,
    ledger: Ledger<WebTerminalRequestType>,
    /// Host id of a Troupe Connect relay endpoint (`…/v1/relay/{hostId}`):
    /// the socket then runs the E2EE handshake and signed device auth.
    relay_host: Option<String>,
    relay: Option<RelayChannel>,
    /// The socket whose `authenticate` waits for the host's challenge: every relay socket,
    /// and a direct socket of a config with device auth.
    awaiting_challenge: Option<Attempt>,
    /// When a direct socket stops waiting for the challenge and sends the token instead.
    challenge_deadline: f64,
    /// A relay authenticate payload waiting for its WebCrypto signature.
    signing: Option<(Attempt, Value)>,
    /// The host the last `authenticate` was signed for with this device's key, so a
    /// device-trust refusal of it drops that host's key.
    signed_host: Option<String>,
}

/// #2844 review: a relay endpoint needs E2EE and signed device auth; a direct
/// endpoint keeps the plain token path, unchanged.
fn relay_host(config: &Config) -> Option<String> {
    crate::host_pin::relay_host_id(&config.base_url).filter(|_| config.device.is_some())
}

/// E2EE state of the relay socket (#2844 review): the host refuses plaintext
/// on a relay channel, so `/terminal/ws` over the relay is sealed exactly like
/// the `/ws` relay route (`route_probe`).
enum RelayChannel {
    AwaitHello(Attempt),
    Open(Attempt, crate::e2ee::E2eeSessionHandle),
}

impl RelayChannel {
    fn socket(&self) -> Attempt {
        match self {
            Self::AwaitHello(socket) | Self::Open(socket, _) => *socket,
        }
    }
}

impl Machine for TerminalClient {
    type Command = Command;
    type Output = Output;
    const PATH: &'static str = "/terminal/ws";

    fn step(&mut self, event: Event<Command>, now: f64) -> Fx {
        if self.relay_host.is_some() {
            return self.relay_step(event, now);
        }
        self.step_plain(event, now)
    }
}

impl TerminalClient {
    fn step_plain(&mut self, event: Event<Command>, now: f64) -> Fx {
        let mut fx = Effects::none();
        match event {
            Event::Start if self.awaits_route => {}
            Event::Start => self.link_step(LinkEvent::Start, now, &mut fx),
            Event::Stop => self.link_step(LinkEvent::Stop, now, &mut fx),
            Event::Tick => {
                self.challenge_wait_lapsed(now, &mut fx);
                self.link_step(LinkEvent::Tick, now, &mut fx);
                self.flush_calls(now, &mut fx);
            }
            Event::Socket(SocketEvent::Opened(s)) => {
                self.link_step(LinkEvent::Opened(s), now, &mut fx)
            }
            Event::Socket(SocketEvent::Closed { socket, code }) => {
                if self.awaiting_challenge == Some(socket) {
                    self.awaiting_challenge = None;
                }
                if code == Some(crate::link::HOST_GOING_AWAY) {
                    log::info!("[client] /terminal/ws closed because the host is going away");
                    self.link_step(LinkEvent::HostGone(socket), now, &mut fx);
                } else {
                    self.link_step(LinkEvent::Closed(socket), now, &mut fx);
                }
            }
            Event::Socket(SocketEvent::Text(s, text)) => {
                if self.link.socket() == Some(s) {
                    self.link_step(LinkEvent::Heard(s), now, &mut fx);
                    self.frame(&text, now, &mut fx);
                }
            }
            Event::Socket(SocketEvent::Signed { socket, signature }) => {
                self.relay_signed(socket, signature, now, &mut fx);
            }
            Event::Command(command) => self.command(command, now, &mut fx),
        }
        fx
    }

    /// [`Machine::step`] for a relay endpoint: run the E2EE handshake before the
    /// link sees the socket open, open every inbound frame and seal every
    /// outbound one. Nothing leaves a relay socket in plaintext but the
    /// handshake reply.
    fn relay_step(&mut self, event: Event<Command>, now: f64) -> Fx {
        let mut out = Effects::none();
        let event = match event {
            Event::Socket(SocketEvent::Opened(socket)) => {
                // A socket closed while it was connecting can still report that it opened.
                if self.link.socket() == Some(socket) {
                    self.relay = Some(RelayChannel::AwaitHello(socket));
                    self.awaiting_challenge = None;
                    self.signing = None;
                }
                return out;
            }
            Event::Socket(SocketEvent::Text(socket, text)) => {
                let (handshake, opened) = match &self.relay {
                    Some(RelayChannel::AwaitHello(current)) if *current == socket => (true, None),
                    Some(RelayChannel::Open(current, session)) if *current == socket => {
                        (false, Some(session.open_text(&text)))
                    }
                    _ => return out,
                };
                if handshake {
                    match self.accept_relay_hello(&text) {
                        Ok((session, reply)) => {
                            out.push(Effect::Send { socket, text: reply });
                            self.relay = Some(RelayChannel::Open(socket, session));
                            Event::Socket(SocketEvent::Opened(socket))
                        }
                        Err(message) => {
                            log::warn!("[client] /terminal/ws relay handshake refused: {message}");
                            return self.relay_fail(socket, now);
                        }
                    }
                } else {
                    match opened.unwrap_or_else(|| Err("no relay session".to_owned())) {
                        Ok(plain) => Event::Socket(SocketEvent::Text(socket, plain)),
                        Err(e) => {
                            log::warn!("[client] /terminal/ws relay frame could not be opened: {e}");
                            return self.relay_fail(socket, now);
                        }
                    }
                }
            }
            Event::Socket(SocketEvent::Closed { socket, code }) => {
                if self.relay.as_ref().is_some_and(|r| r.socket() == socket) {
                    self.relay = None;
                }
                if self.awaiting_challenge == Some(socket) {
                    self.awaiting_challenge = None;
                }
                Event::Socket(SocketEvent::Closed { socket, code })
            }
            other => other,
        };
        let fx = self.step_plain(event, now);
        self.seal_into(fx, &mut out);
        out
    }

    fn seal_into(&self, fx: Fx, out: &mut Fx) {
        for effect in fx {
            match effect {
                Effect::Send { socket, text } => match &self.relay {
                    Some(RelayChannel::Open(current, session)) if *current == socket => {
                        match session.seal_text(&text) {
                            Ok(sealed) => out.push(Effect::Send { socket, text: sealed }),
                            Err(e) => {
                                log::warn!("[client] /terminal/ws relay frame could not be sealed: {e}");
                                out.push(Effect::Close { socket });
                            }
                        }
                    }
                    _ => log::warn!("[client] /terminal/ws relay frame dropped: the channel is not encrypted"),
                },
                other => out.push(other),
            }
        }
    }
}

impl TerminalClient {
    #[must_use]
    pub fn new(config: Config) -> Self {
        Self {
            relay_host: relay_host(&config),
            next_base: None,
            awaits_route: false,
            link: LinkMachine::new(config.seed ^ 0x7465_726d, Liveness::CloseOnly),
            ledger: Ledger::new(&config, Carrier::Terminal),
            config,
            next_request: 0,
            inflight: BTreeMap::new(),
            terminals: BTreeMap::new(),
            relay: None,
            awaiting_challenge: None,
            challenge_deadline: 0.0,
            signing: None,
            signed_host: None,
        }
    }

    /// With `awaits`, dial nothing before the first [`Command::Route`]: until the `/ws` link has
    /// reached the computer, the address in the config is a guess.
    #[must_use]
    pub fn awaiting_route(self, awaits: bool) -> Self {
        Self { awaits_route: awaits, ..self }
    }

    /// The claim held for a terminal (it changes on `rotate_claim`).
    #[must_use]
    pub fn claim(&self, terminal_id: &str) -> Option<&str> {
        self.terminals.get(terminal_id).map(|t| t.claim.as_str())
    }

    fn link_step(&mut self, event: LinkEvent, now: f64, fx: &mut Fx) {
        for effect in self.link.step(event, now) {
            match effect {
                LinkEffect::Open(socket) => {
                    if let Some(base_url) = self.next_base.take() {
                        self.config.base_url = base_url;
                        self.relay_host = relay_host(&self.config);
                        self.relay = None;
                        self.awaiting_challenge = None;
                        self.signing = None;
                    }
                    if self.relay_host.is_some() && self.relay_host_key().is_none() {
                        // The relay counts each socket against this device's address, so none
                        // opens: the link waits out its backoff as if this one was refused.
                        if matches!(self.link.state, crate::link::Link::Opening { tries: 0, .. }) {
                            log::info!("[client] /terminal/ws stays off the relay until /ws enrolls this device");
                        }
                        self.link_step(LinkEvent::Closed(socket), now, fx);
                        continue;
                    }
                    fx.push(Effect::Open {
                        socket,
                        url: self.config.socket_url(Self::PATH),
                    });
                }
                LinkEffect::Close(socket) => fx.push(Effect::Close { socket }),
                LinkEffect::Authenticate(socket) if self.relay_host.is_some() => {
                    // The host's challenge follows the handshake; it is answered
                    // with this device's credential (`relay_authenticate`).
                    self.awaiting_challenge = Some(socket);
                }
                LinkEffect::Authenticate(socket) if self.config.device.is_some() => {
                    // As on `/ws`: a device-auth config answers the host's challenge
                    // with its enrolled credential (`direct_authenticate`), and falls
                    // back to the token when no challenge comes.
                    self.awaiting_challenge = Some(socket);
                    self.challenge_deadline = now + DEVICE_CHALLENGE_WAIT_S;
                    fx.push(Effect::WakeAt(self.challenge_deadline));
                }
                LinkEffect::Authenticate(socket) => self.send_token_authenticate(socket, fx),
                // `Liveness::CloseOnly` never probes or signals: the protocol has neither.
                LinkEffect::Ping(_) | LinkEffect::Lifecycle { .. } => {}
                LinkEffect::WakeAt(due) => fx.push(Effect::WakeAt(due)),
                LinkEffect::Up(socket) => {
                    let ids: Vec<String> = self.terminals.keys().cloned().collect();
                    for id in ids {
                        self.attach(socket, &id, fx);
                    }
                    self.flush_calls(now, fx);
                }
                LinkEffect::Down => {
                    self.inflight.clear();
                    for t in self.terminals.values_mut() {
                        t.sync = Sync::Offline;
                    }
                    for (call, c) in self.ledger.down() {
                        let message = format!("the socket closed before {:?} was answered", c.kind);
                        let error = TermError {
                            code: "NETWORK_ERROR".into(),
                            message,
                        };
                        fx.push(Effect::Output(Output::Reply {
                            call,
                            result: Err(error),
                        }));
                    }
                }
                LinkEffect::Status(status) => fx.push(Effect::Output(Output::Status(status))),
            }
        }
    }

    fn send(
        &mut self,
        socket: Attempt,
        purpose: Purpose,
        kind: WebTerminalRequestType,
        payload: Value,
        command_id: Option<String>,
        fx: &mut Fx,
    ) -> String {
        self.next_request += 1;
        let id = format!("t{}", self.next_request);
        let request = WebTerminalRequest {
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
            Err(e) => log::error!("[client] could not encode terminal {kind:?}: {e}"),
        }
        id
    }

    fn command(&mut self, command: Command, now: f64, fx: &mut Fx) {
        match command {
            Command::Attach {
                terminal_id,
                claim,
                log_epoch,
                last_seq,
            } => {
                let terminal = Terminal {
                    claim,
                    log_epoch,
                    last_seq,
                    sync: Sync::Offline,
                    behind: false,
                };
                self.terminals.insert(terminal_id.clone(), terminal);
                if let Some(socket) = self.link.live() {
                    self.attach(socket, &terminal_id, fx);
                }
            }
            Command::Detach { terminal_id } => {
                self.forget_attach(&terminal_id);
                if self.terminals.remove(&terminal_id).is_some()
                    && let Some(socket) = self.link.live()
                {
                    let payload = json!({ "terminalId": terminal_id });
                    self.send(
                        socket,
                        Purpose::Detach,
                        WebTerminalRequestType::Detach,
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
                if !self.ledger.add(call, kind, payload, ledgered) {
                    log::error!("[client] call handle {call} is already in use");
                    let error = TermError {
                        code: "DUPLICATE_CALL".into(),
                        message: format!("call handle {call} is already in use"),
                    };
                    let result = Err(error);
                    return fx.push(Effect::Output(Output::Reply { call, result }));
                }
                self.flush_calls(now, fx);
            }
            Command::RetryHost => {
                if matches!(self.link.state, crate::link::Link::HostOffline) {
                    self.link_step(LinkEvent::Start, now, fx);
                }
            }
            Command::Returned { away_s } => {
                self.link_step(LinkEvent::Returned { away_s }, now, fx);
            }
            Command::Route { host_id, base_url } => {
                self.config.expected_host_id = Some(host_id);
                if std::mem::take(&mut self.awaits_route) {
                    self.next_base = Some(base_url);
                    return self.link_step(LinkEvent::Start, now, fx);
                }
                let dials = self.next_base.as_ref().unwrap_or(&self.config.base_url);
                if *dials == base_url {
                    return;
                }
                log::info!("[client] /terminal/ws dials {base_url} from the next socket on");
                self.next_base = Some(base_url);
                self.link_step(LinkEvent::Redial, now, fx);
            }
        }
    }

    fn flush_calls(&mut self, now: f64, fx: &mut Fx) {
        let Some(socket) = self.link.live() else {
            return;
        };
        // Only a write does harm when it runs twice.
        for (call, _) in self.ledger.lapsed(|kind| *kind == WebTerminalRequestType::Write) {
            log::warn!("[client] input was not sent again: the host may have forgotten that it had it");
            let error = TermError {
                code: WebTerminalErrorCode::OutcomeUnknown.as_str().into(),
                message: "Troupe was offline too long to know whether your last input arrived. Check the terminal before you type it again.".into(),
            };
            fx.push(Effect::Output(Output::Reply { call, result: Err(error) }));
        }
        for call in self.ledger.due(now) {
            let Some(c) = self.ledger.get(call) else {
                continue;
            };
            let (kind, payload, command_id) = (c.kind, c.payload.clone(), c.command_id.clone());
            let request = self.send(socket, Purpose::Call(call), kind, payload, command_id, fx);
            self.ledger.mark_sent(call, request);
        }
    }

    fn attach(&mut self, socket: Attempt, terminal_id: &str, fx: &mut Fx) {
        let Some(t) = self.terminals.get_mut(terminal_id) else {
            return;
        };
        // One at a time: each is answered with up to 256 KiB.
        if t.sync == Sync::Attaching {
            t.behind = true;
            return;
        }
        t.sync = Sync::Attaching;
        t.behind = false;
        // An older host ignores `output` and sends numbers, which are read as well.
        let mut payload = json!({ "terminalId": terminal_id, "claim": t.claim, "lastSeq": t.last_seq,
            "output": TerminalOutputFormat::Base64.as_str() });
        if t.last_seq > 0
            && let Some(epoch) = &t.log_epoch
        {
            payload["logEpoch"] = json!(epoch);
        }
        self.forget_attach(terminal_id);
        let purpose = Purpose::Attach(terminal_id.to_owned());
        self.send(
            socket,
            purpose,
            WebTerminalRequestType::Attach,
            payload,
            None,
            fx,
        );
    }

    /// A newer attach or a detach replaces any attach still in flight, so its
    /// late reply is ignored.
    fn forget_attach(&mut self, terminal_id: &str) {
        self.inflight
            .retain(|_, p| !matches!(p, Purpose::Attach(id) if id == terminal_id));
    }

    fn frame(&mut self, text: &str, now: f64, fx: &mut Fx) {
        let frame = match frame::read(text) {
            Ok(frame) => frame,
            Err(e) => {
                let value = serde_json::from_str::<Value>(text).unwrap_or_default();
                if let Some(reply) = self.unreadable_reply(&value) {
                    return self.reply(reply, now, fx);
                }
                log::warn!(
                    "[client] unreadable /terminal/ws frame ({} bytes): {e}",
                    text.len()
                );
                return;
            }
        };
        match frame {
            WebTerminalFrame::AuthChallenge(challenge) => {
                if self.relay_host.is_some() {
                    self.relay_authenticate(&challenge.payload, now, fx);
                } else {
                    self.direct_authenticate(&challenge.payload, now, fx);
                }
            }
            WebTerminalFrame::Reply(reply) => self.reply(reply, now, fx),
            WebTerminalFrame::Replay(replay) => {
                let Some(t) = self.terminals.get_mut(&replay.terminal_id) else {
                    return;
                };
                let floor = if replay.reset { 0 } else { t.last_seq };
                let bytes: Vec<u8> = replay
                    .chunks
                    .iter()
                    .filter(|c| c.seq > floor)
                    .flat_map(|c| c.data.iter().copied())
                    .collect();
                t.log_epoch = Some(replay.log_epoch);
                t.last_seq = replay.latest_seq;
                // It holds whatever was missing until now.
                t.behind = false;
                if replay.gap {
                    log::info!("[client] terminal {} replay has a gap", replay.terminal_id);
                }
                fx.push(Effect::Output(Output::Replay {
                    terminal_id: replay.terminal_id,
                    reset: replay.reset,
                    gap: replay.gap,
                    bytes,
                    snapshot: replay.snapshot,
                }));
            }
            WebTerminalFrame::Data(data) => {
                let Some(t) = self.terminals.get_mut(&data.terminal_id) else {
                    return;
                };
                if data.seq <= t.last_seq {
                    return;
                }
                if data.seq != t.last_seq + 1 {
                    log::info!(
                        "[client] terminal {} seq {} after {}; re-attaching",
                        data.terminal_id,
                        data.seq,
                        t.last_seq
                    );
                    if let Some(socket) = self.link.live() {
                        self.attach(socket, &data.terminal_id, fx);
                    }
                    return;
                }
                t.last_seq = data.seq;
                fx.push(Effect::Output(Output::Data {
                    terminal_id: data.terminal_id,
                    seq: data.seq,
                    bytes: data.data,
                }));
            }
            WebTerminalFrame::Gap(gap) => {
                log::info!(
                    "[client] terminal {} lost output after {}; re-attaching",
                    gap.terminal_id,
                    gap.last_seq
                );
                if let Some(socket) = self.link.live()
                    && self.terminals.contains_key(&gap.terminal_id)
                {
                    self.attach(socket, &gap.terminal_id, fx);
                }
            }
            WebTerminalFrame::Event(event) => fx.push(Effect::Output(Output::Event(event.payload))),
        }
    }

    /// What ends a request whose reply `WebTerminalReply` cannot read, as on `/ws`
    /// (`WsClient::unreadable_reply`). One that says it went well did, whatever it left out.
    /// Without a code of its own nobody knows whether the request ran. A frame with a `type` is
    /// not a reply.
    fn unreadable_reply(&self, value: &Value) -> Option<WebTerminalReply> {
        let id = value.get("id").and_then(Value::as_str)?;
        if value.get("type").is_some() || !self.inflight.contains_key(id) {
            return None;
        }
        let id = id.to_owned();
        if value.get("success") == Some(&Value::Bool(true)) {
            log::warn!("[client] the terminal reply to {id} brings no data");
            return Some(WebTerminalReply::Ok(WebTerminalOkReply { id, success: True, data: Value::Null }));
        }
        let said = |key: &str| value.get(key).and_then(Value::as_str);
        let code = said("code").unwrap_or(WebTerminalErrorCode::OutcomeUnknown.as_str()).to_owned();
        let error = said("error")
            .unwrap_or("This app could not read the host's answer. Check whether it took effect.")
            .to_owned();
        log::warn!("[client] unreadable terminal reply to {id}, settled as {code}");
        Some(WebTerminalReply::Err(WebTerminalErrReply { id, success: False, error, code }))
    }

    fn reply(&mut self, reply: WebTerminalReply, now: f64, fx: &mut Fx) {
        let (id, result) = match reply {
            WebTerminalReply::Ok(ok) => (ok.id, Ok(ok.data)),
            WebTerminalReply::Err(err) => (
                err.id,
                Err(TermError {
                    code: err.code,
                    message: err.error,
                }),
            ),
        };
        let Some(purpose) = self.inflight.remove(&id) else {
            return;
        };
        let Some(socket) = self.link.socket() else {
            return;
        };
        match purpose {
            Purpose::Authenticate => match result {
                Ok(_) => self.link_step(LinkEvent::AuthOk(socket), now, fx),
                Err(e) => {
                    // A revoked, rejected or unknown key never authenticates again: drop it and
                    // stop, instead of retrying every few seconds (#2983).
                    let trust_refused = matches!(
                        device_refusal_kind(&e.code),
                        Some(RefusalKind::Revoked | RefusalKind::Rejected | RefusalKind::RePair)
                    );
                    if trust_refused
                        && let (Some(device), Some(host_id)) = (&self.config.device, &self.signed_host)
                    {
                        device.refused(host_id, &e.code);
                    }
                    let fatal = trust_refused
                        || [
                            WebTerminalErrorCode::Unauthorized,
                            WebTerminalErrorCode::ProtocolVersionMismatch,
                            WebTerminalErrorCode::InvalidClientIdentity,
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
            Purpose::Detach => {}
            Purpose::Attach(terminal_id) => match result {
                Ok(data) => {
                    let Some(t) = self.terminals.get_mut(&terminal_id) else {
                        return;
                    };
                    t.sync = Sync::Live;
                    let behind = t.behind;
                    match serde_json::from_value::<TerminalAttachResult>(data) {
                        Ok(attached) => fx.push(Effect::Output(Output::Attached(attached))),
                        Err(e) => {
                            log::warn!("[client] unreadable attach reply for {terminal_id}: {e}")
                        }
                    }
                    if behind {
                        self.attach(socket, &terminal_id, fx);
                    }
                }
                Err(error) => {
                    log::warn!("[client] attach {terminal_id} refused: {}", error.code);
                    let t = self.terminals.remove(&terminal_id);
                    let (log_epoch, last_seq) = t.map_or((None, 0), |t| (t.log_epoch, t.last_seq));
                    fx.push(Effect::Output(Output::Lost { terminal_id, log_epoch, last_seq, error }));
                }
            },
            Purpose::Call(call) => {
                let ledgered = self
                    .ledger
                    .get(call)
                    .is_some_and(|c| c.command_id.is_some());
                if ledgered && matches!(&result, Ok(data) if is_in_progress_receipt(Some(data))) {
                    let retry_at = self.ledger.mark_in_progress(call, now);
                    fx.push(Effect::WakeAt(retry_at));
                    return;
                }
                let Some(c) = self.ledger.take(call) else {
                    return;
                };
                if c.kind == WebTerminalRequestType::RotateClaim
                    && let Ok(data) = &result
                {
                    self.adopt_claim(&c.payload, data);
                }
                fx.push(Effect::Output(Output::Reply { call, result }));
            }
        }
    }

    /// A rotated claim replaces the one presented on the next re-attach.
    fn adopt_claim(&mut self, request: &Value, data: &Value) {
        let terminal_id = request.get("terminalId").and_then(Value::as_str);
        let claim = data.get("claim").and_then(Value::as_str);
        if let (Some(terminal_id), Some(claim)) = (terminal_id, claim)
            && let Some(t) = self.terminals.get_mut(terminal_id)
        {
            t.claim = claim.to_owned();
        }
    }
}
