//! One-shot authenticated `/ws` route probe.
//!
//! The probe is a socket machine, so the native and browser backends carry it
//! exactly as they carry the main `/ws` machine. It deliberately does not use
//! the legacy `auth_required` trigger: authentication material leaves the
//! client only after the host's registry-validated `authChallenge` names the
//! pinned host id and public key.

use std::sync::Arc;

use rune_core::machine::{Attempt, Effects, Seq};
use serde_json::Value;
use troupe_protocol::ws::{
    AcpRuntimePolicy, AuthChallenge, AuthDevice, AuthHost, HistoryMode, Route, WsEvent, WsEventType,
    WsReply, WsRequest, WsRequestType,
};

use crate::machine::{Effect, Event, Machine, SocketEvent};

/// Authentication material for one pinned challenge. The credential unit owns
/// the implementation; this transport never fills one in from the shared token.
pub type AuthenticatePayload = Arc<dyn Fn(&AuthChallenge) -> Result<Value, String> + Send + Sync>;

/// What one probe needs. `expected_public_spki` empty means the probe pins the
/// host id alone, matching the credential layer's pre-key-pinning callers.
#[derive(Clone)]
pub struct ProbeConfig {
    /// Normalized `http(s)://host[:port]` base URL.
    pub base_url: String,
    pub expected_host_id: String,
    pub expected_public_spki: String,
    pub authenticate_payload: AuthenticatePayload,
}

impl std::fmt::Debug for ProbeConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProbeConfig")
            .field("base_url", &self.base_url)
            .field("expected_host_id", &self.expected_host_id)
            .field("expected_public_spki", &self.expected_public_spki)
            .finish_non_exhaustive()
    }
}

/// The authenticated winner data a route racer needs before handing the socket on.
#[derive(Clone, PartialEq)]
pub struct ProbeSuccess {
    pub socket: Attempt,
    pub host: AuthHost,
    pub host_id: String,
    pub public_spki: Option<String>,
    pub protocol_version: Option<u32>,
    pub advertised_routes: Option<Vec<Route>>,
    pub history_mode: Option<HistoryMode>,
    pub runtime_policy: Option<AcpRuntimePolicy>,
    /// The registry device this route authenticated as, so route adoption can
    /// still tell the app which paired-device row is "This device".
    pub device: Option<AuthDevice>,
    /// Newly enrolled device credential returned when authenticating with a
    /// one-time pairing code or Troupe Connect grant. Redacted in `Debug`.
    pub credential: Option<String>,
    /// The six-digit comparison code an approval-required host returns with a pending
    /// enrollment (`approvalCode`). Redacted in `Debug`.
    pub approval_code: Option<String>,
}

impl std::fmt::Debug for ProbeSuccess {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProbeSuccess")
            .field("socket", &self.socket)
            .field("host", &self.host)
            .field("host_id", &self.host_id)
            .field("public_spki", &self.public_spki)
            .field("protocol_version", &self.protocol_version)
            .field("advertised_routes", &self.advertised_routes)
            .field("history_mode", &self.history_mode)
            .field("runtime_policy", &self.runtime_policy)
            .field("device", &self.device)
            .field("credential", &self.credential.as_ref().map(|_| "[REDACTED]"))
            .field("approval_code", &self.approval_code.as_ref().map(|_| "[REDACTED]"))
            .finish()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProbeFailure {
    pub code: Option<String>,
    pub message: String,
}

impl ProbeFailure {
    fn new(message: impl Into<String>) -> Self {
        Self { code: None, message: message.into() }
    }

    fn refused(code: String, message: String) -> Self {
        Self { code: Some(code), message }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Output {
    Authenticated(ProbeSuccess),
    Failed(ProbeFailure),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    Abort,
}

#[derive(Clone, Debug, PartialEq)]
enum State {
    Idle,
    WaitingE2eeHello { socket: Attempt },
    WaitingChallenge { socket: Attempt },
    WaitingSignature { socket: Attempt, payload: Value },
    WaitingReply { socket: Attempt, request: String },
    Done,
}

/// One pinned route probe. A successful probe intentionally keeps its socket
/// open; the caller owns closing or adopting it. Every failure closes it.
pub struct RouteProbe {
    config: ProbeConfig,
    relay_e2ee: bool,
    e2ee: Option<crate::e2ee::E2eeSessionHandle>,
    state: State,
    seq: Seq,
}

impl RouteProbe {
    #[must_use]
    pub fn new(config: ProbeConfig) -> Self {
        Self {
            config,
            relay_e2ee: false,
            e2ee: None,
            state: State::Idle,
            seq: Seq::default(),
        }
    }

    /// One pinned route probe over a blind E2EE relay (`RouteKind::Relay`).
    #[must_use]
    pub fn new_relay(config: ProbeConfig) -> Self {
        Self {
            config,
            relay_e2ee: true,
            e2ee: None,
            state: State::Idle,
            seq: Seq::default(),
        }
    }

    /// Extracts the active E2EE session handle after a successful relay probe.
    pub fn take_e2ee_session(&mut self) -> Option<crate::e2ee::E2eeSessionHandle> {
        self.e2ee.take()
    }

    /// The multiplexed socket URL of a normalized saved route base URL.
    #[must_use]
    pub fn socket_url(base_url: &str) -> Option<String> {
        let base = crate::Config {
            base_url: base_url.trim_end_matches('/').to_owned(),
            token: None,
            device_id: String::new(),
            client_instance_id: String::new(),
            seed: 1,
            expected_host_id: None,
            host_local: None,
            device: None,
        };
        let url = base.socket_url("/ws");
        (url.starts_with("ws://") || url.starts_with("wss://")).then_some(url)
    }

    fn fail(&mut self, socket: Attempt, failure: ProbeFailure) -> Effects<Effect<Output>> {
        self.state = State::Done;
        Effects::two(Effect::Close { socket }, Effect::Output(Output::Failed(failure)))
    }

    fn pinned_challenge(&self, challenge: &AuthChallenge) -> bool {
        challenge.host_id == self.config.expected_host_id
            && (self.config.expected_public_spki.is_empty()
                || challenge.public_spki == self.config.expected_public_spki)
    }

    fn send_authenticate(&mut self, socket: Attempt, payload: Value) -> Effects<Effect<Output>> {
        let request = WsRequest {
            id: "route-probe-authenticate".to_owned(),
            kind: WsRequestType::Authenticate,
            payload,
            command_id: None,
        };
        let Ok(plain) = serde_json::to_string(&request) else {
            return self.fail(socket, ProbeFailure::new("route authenticate payload could not be encoded"));
        };
        let text = if let Some(e2ee) = &self.e2ee {
            match e2ee.seal_text(&plain) {
                Ok(sealed) => sealed,
                Err(message) => return self.fail(socket, ProbeFailure::new(message)),
            }
        } else {
            plain
        };
        self.state = State::WaitingReply { socket, request: request.id };
        Effects::one(Effect::Send { socket, text })
    }

    fn challenge(&mut self, socket: Attempt, challenge: AuthChallenge) -> Effects<Effect<Output>> {
        if !self.pinned_challenge(&challenge) {
            return self.fail(
                socket,
                ProbeFailure::new("route auth challenge did not match the pinned host identity"),
            );
        }
        let payload = match (self.config.authenticate_payload)(&challenge) {
            Ok(payload) => payload,
            Err(message) => return self.fail(socket, ProbeFailure::new(message)),
        };
        if payload.get("signature").and_then(Value::as_str)
            == Some(crate::device::WEBCRYPTO_SIGNATURE_PENDING)
        {
            let secret = ["credential", "pairingCode", "connectGrant", "token"]
                .iter()
                .find_map(|key| payload.get(*key).and_then(Value::as_str));
            let public_spki = payload.get("publicSpki").and_then(Value::as_str);
            let Some((secret, public_spki)) = secret.zip(public_spki) else {
                return self.fail(
                    socket,
                    ProbeFailure::new("route authenticate payload is missing signing material"),
                );
            };
            let transcript = crate::device::transcript(&challenge, secret, public_spki);
            let public_spki = public_spki.to_owned();
            let await_commit = crate::device::enrolls_new_key(&payload);
            self.state = State::WaitingSignature { socket, payload };
            return Effects::one(Effect::Sign {
                socket,
                public_spki,
                transcript,
                await_commit,
            });
        }
        self.send_authenticate(socket, payload)
    }

    fn signed(&mut self, socket: Attempt, signature: Option<String>) -> Effects<Effect<Output>> {
        let State::WaitingSignature { socket: current, mut payload } = self.state.clone() else {
            return Effects::none();
        };
        if current != socket {
            return Effects::none();
        }
        let Some(sig) = signature
            .filter(|sig| !sig.is_empty() && sig != crate::device::WEBCRYPTO_SIGNATURE_PENDING)
        else {
            return self.fail(socket, ProbeFailure::new("browser device signing failed"));
        };
        payload["signature"] = Value::String(sig);
        self.send_authenticate(socket, payload)
    }

    fn authenticated(&mut self, socket: Attempt, payload: Option<Value>) -> Effects<Effect<Output>> {
        let Some(payload) = payload else {
            return self.fail(socket, ProbeFailure::new("authenticated route did not report a host id"));
        };
        let host = payload
            .get("host")
            .cloned()
            .and_then(|host| serde_json::from_value::<AuthHost>(host).ok());
        let Some(host) = host else {
            return self.fail(socket, ProbeFailure::new("authenticated route did not report a host id"));
        };
        if host.id != self.config.expected_host_id {
            return self.fail(socket, ProbeFailure::new("authenticated route reported a different host id"));
        };
        if !self.config.expected_public_spki.is_empty()
            && host.public_spki != self.config.expected_public_spki
        {
            return self.fail(socket, ProbeFailure::new("authenticated route reported a different host public key"));
        }
        let advertised_routes = payload
            .get("routes")
            .cloned()
            .and_then(|routes| serde_json::from_value::<Vec<Route>>(routes).ok());
        let history_mode = payload
            .get("historyMode")
            .cloned()
            .and_then(|mode| serde_json::from_value::<HistoryMode>(mode).ok());
        let runtime_policy = payload
            .get("runtimePolicy")
            .cloned()
            .and_then(|policy| serde_json::from_value::<AcpRuntimePolicy>(policy).ok());
        let protocol_version = payload.get("protocolVersion").and_then(Value::as_u64).map(|version| version as u32);
        let device = payload
            .get("device")
            .cloned()
            .and_then(|device| serde_json::from_value::<AuthDevice>(device).ok());
        let credential = payload
            .get("credential")
            .and_then(Value::as_str)
            .filter(|cred| !cred.is_empty())
            .map(str::to_owned);
        let approval_code = payload
            .get("approvalCode")
            .and_then(Value::as_str)
            .filter(|code| !code.is_empty())
            .map(str::to_owned);
        self.state = State::Done;
        Effects::one(Effect::Output(Output::Authenticated(ProbeSuccess {
            socket,
            host_id: host.id.clone(),
            public_spki: Some(host.public_spki.clone()),
            host,
            protocol_version,
            advertised_routes,
            history_mode,
            runtime_policy,
            device,
            credential,
            approval_code,
        })))
    }

    fn text(&mut self, socket: Attempt, raw_text: &str) -> Effects<Effect<Output>> {
        if let State::WaitingE2eeHello { socket: current } = self.state
            && current == socket
        {
            let Ok(hello) = serde_json::from_str::<crate::e2ee::E2eeHelloFrame>(raw_text) else {
                return self.fail(socket, ProbeFailure::new("invalid relay E2EE hello frame"));
            };
            if hello.host_id != self.config.expected_host_id {
                return self.fail(
                    socket,
                    ProbeFailure::new("relay E2EE hello did not match the pinned host id"),
                );
            }
            let (session, reply) =
                match crate::e2ee::accept_e2ee_hello(&hello, &self.config.expected_public_spki) {
                    Ok(pair) => pair,
                    Err(message) => return self.fail(socket, ProbeFailure::new(message)),
                };
            let Ok(reply_json) = serde_json::to_string(&reply) else {
                return self.fail(socket, ProbeFailure::new("failed to encode E2EE client reply"));
            };
            self.e2ee = Some(crate::e2ee::E2eeSessionHandle::new(session));
            self.state = State::WaitingChallenge { socket };
            return Effects::one(Effect::Send { socket, text: reply_json });
        }

        let decrypted;
        let text = if let Some(e2ee) = &self.e2ee {
            match e2ee.open_text(raw_text) {
                Ok(plain) => {
                    decrypted = plain;
                    decrypted.as_str()
                }
                Err(message) => return self.fail(socket, ProbeFailure::new(message)),
            }
        } else {
            raw_text
        };

        match self.state.clone() {
            State::WaitingChallenge { socket: current } if current == socket => {
                // Pre-auth frames may arrive singly or inside one `events` batch. Only
                // `authChallenge` triggers authentication; `auth_required` never does.
                let value: Value = match serde_json::from_str(text) {
                    Ok(value) => value,
                    Err(_) => return Effects::none(),
                };
                let events: Vec<Value> = if value.get("type").and_then(Value::as_str) == Some("events") {
                    value
                        .get("events")
                        .and_then(Value::as_array)
                        .cloned()
                        .unwrap_or_default()
                } else {
                    vec![value]
                };
                for item in events {
                    let Ok(event) = serde_json::from_value::<WsEvent>(item) else {
                        continue;
                    };
                    if event.kind != WsEventType::AuthChallenge {
                        continue;
                    }
                    return match serde_json::from_value::<AuthChallenge>(event.payload) {
                        Ok(challenge) => self.challenge(socket, challenge),
                        Err(_) => self.fail(
                            socket,
                            ProbeFailure::new("route auth challenge did not match the pinned host identity"),
                        ),
                    };
                }
                Effects::none()
            }
            State::WaitingReply { socket: current, request } if current == socket => {
                let reply = serde_json::from_str::<WsReply>(text).ok().and_then(|reply| match reply {
                    WsReply::Ok(ok) if ok.id == request => Some(Ok(ok.payload)),
                    WsReply::Err(err) if err.id == request => Some(Err(err.err)),
                    _ => None,
                });
                match reply {
                    Some(Ok(payload)) => self.authenticated(socket, payload),
                    Some(Err(error)) => self.fail(socket, ProbeFailure::refused(error.code, error.message)),
                    None => Effects::none(),
                }
            }
            _ => Effects::none(),
        }
    }
}

impl Machine for RouteProbe {
    type Command = Command;
    type Output = Output;
    const PATH: &'static str = "/ws";

    fn step(&mut self, event: Event<Command>, _now: f64) -> Effects<Effect<Output>> {
        match event {
            Event::Start => {
                if self.state != State::Idle {
                    return Effects::none();
                }
                let Some(url) = Self::socket_url(&self.config.base_url) else {
                    self.state = State::Done;
                    return Effects::one(Effect::Output(Output::Failed(ProbeFailure::new("invalid route URL"))));
                };
                let socket = self.seq.next();
                self.state = if self.relay_e2ee {
                    State::WaitingE2eeHello { socket }
                } else {
                    State::WaitingChallenge { socket }
                };
                Effects::one(Effect::Open { socket, url })
            }
            Event::Stop | Event::Command(Command::Abort) => {
                let mut fx = Effects::none();
                let socket = match &self.state {
                    State::WaitingE2eeHello { socket }
                    | State::WaitingChallenge { socket }
                    | State::WaitingSignature { socket, .. }
                    | State::WaitingReply { socket, .. } => Some(*socket),
                    _ => None,
                };
                if let Some(socket) = socket {
                    fx.push(Effect::Close { socket });
                }
                self.state = State::Done;
                fx
            }
            Event::Socket(SocketEvent::Opened(_)) => Effects::none(),
            Event::Socket(SocketEvent::Text(socket, text)) => self.text(socket, &text),
            Event::Socket(SocketEvent::Signed { socket, signature }) => {
                self.signed(socket, signature)
            }
            Event::Socket(SocketEvent::Closed { socket, .. }) => match self.state {
                State::WaitingE2eeHello { socket: current }
                | State::WaitingChallenge { socket: current }
                | State::WaitingSignature { socket: current, .. }
                | State::WaitingReply { socket: current, .. }
                    if current == socket =>
                {
                    self.state = State::Done;
                    Effects::one(Effect::Output(Output::Failed(ProbeFailure::new(
                        "route socket closed before authentication",
                    ))))
                }
                _ => Effects::none(),
            },
            Event::Tick => Effects::none(),
        }
    }
}

#[cfg(test)]
#[path = "route_probe_tests.rs"]
mod tests;
