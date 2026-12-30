//! `/terminal/ws` authentication: the relay E2EE hello, the host's signed device challenge
//! (relay and direct sockets) and the token fallback. A child of `terminal`, so it reaches the
//! client's fields.

use rune_core::machine::{Attempt, Effects};
use serde_json::Value;
use troupe_protocol::terminal::WebTerminalRequestType;
use troupe_protocol::version::WS_PROTOCOL_VERSION;
use troupe_protocol::ws::AcpAuthenticatePayload;

use super::{Fx, Purpose, TerminalClient};
use crate::machine::{Effect, Event, HostLocalCredential, SocketEvent};

impl TerminalClient {
    /// Close a relay socket the client gave up on and let the link reconnect.
    pub(super) fn relay_fail(&mut self, socket: Attempt, now: f64) -> Fx {
        self.relay = None;
        self.awaiting_challenge = None;
        self.signing = None;
        let mut out = Effects::none();
        out.push(Effect::Close { socket });
        let fx = self.step_plain(Event::Socket(SocketEvent::Closed { socket, code: None }), now);
        self.seal_into(fx, &mut out);
        out
    }

    /// The key of the computer behind the relay, once this device enrolled with it. The
    /// terminal never enrolls: the pairing code or grant is redeemed once, on `/ws`; until
    /// then no relay socket opens here.
    pub(super) fn relay_host_key(&self) -> Option<String> {
        let host_id = self.relay_host.as_deref()?;
        self.config.device.as_ref()?.enrolled_host_key(host_id)
    }

    /// Verify the host's signed `e2ee_hello` against the key this device enrolled with.
    pub(super) fn accept_relay_hello(
        &self,
        text: &str,
    ) -> Result<(crate::e2ee::E2eeSessionHandle, String), String> {
        let host_id = self.relay_host.as_deref().unwrap_or_default();
        let pinned = self.relay_host_key().ok_or("this device has not enrolled with the host yet")?;
        let hello = serde_json::from_str::<crate::e2ee::E2eeHelloFrame>(text)
            .map_err(|_| "invalid relay E2EE hello frame".to_owned())?;
        if hello.host_id != host_id {
            return Err("relay E2EE hello did not match the pinned host id".into());
        }
        let (session, reply) = crate::e2ee::accept_e2ee_hello(&hello, &pinned)?;
        let reply = serde_json::to_string(&reply).map_err(|e| e.to_string())?;
        Ok((crate::e2ee::E2eeSessionHandle::new(session), reply))
    }

    /// Answer the host's challenge on a relay socket with this device's credential.
    pub(super) fn relay_authenticate(
        &mut self,
        challenge: &troupe_protocol::ws::AuthChallenge,
        now: f64,
        fx: &mut Fx,
    ) {
        let Some(socket) = self.awaiting_challenge.take() else {
            return;
        };
        if self.link.socket() != Some(socket) {
            return;
        }
        let host_id = self.relay_host.clone().unwrap_or_default();
        let payload = match &self.config.device {
            Some(device) if challenge.host_id == host_id && device.restore(&host_id) => device
                .route_payload_factory(
                    self.config.client_instance_id.clone(),
                    self.config.device_id.clone(),
                )(challenge),
            _ => Err("no enrolled device credential for this host".to_owned()),
        };
        let payload = match payload {
            Ok(payload) => payload,
            Err(message) => {
                log::warn!("[client] /terminal/ws relay authentication unavailable: {message}");
                for effect in self.relay_fail(socket, now) {
                    fx.push(effect);
                }
                return;
            }
        };
        self.send_signed(socket, challenge, payload, now, fx);
    }

    /// Answer a direct socket's challenge: signed with this device's enrolled credential for
    /// the host when it has one, else the token payload, as before.
    pub(super) fn direct_authenticate(
        &mut self,
        challenge: &troupe_protocol::ws::AuthChallenge,
        now: f64,
        fx: &mut Fx,
    ) {
        let Some(socket) = self.awaiting_challenge.take() else {
            return;
        };
        if self.link.socket() != Some(socket) {
            return;
        }
        let pinned = crate::host_pin::admits(&self.config, &challenge.host_id, "/terminal/ws");
        let payload = match &self.config.device {
            Some(_) if !pinned => Err("the challenge names another host".to_owned()),
            Some(device) if device.restore(&challenge.host_id) => device
                .route_payload_factory(
                    self.config.client_instance_id.clone(),
                    self.config.device_id.clone(),
                )(challenge),
            _ => Err("no enrolled device credential for this host".to_owned()),
        };
        match payload {
            Ok(payload) => {
                log::info!("[client] /terminal/ws authenticating with the device credential for host {}", challenge.host_id);
                self.send_signed(socket, challenge, payload, now, fx);
            }
            Err(message) => {
                log::info!("[client] /terminal/ws uses the token: {message}");
                self.send_token_authenticate(socket, fx);
            }
        }
    }

    /// A direct socket's challenge did not come in time: an older host, so the token goes.
    pub(super) fn challenge_wait_lapsed(&mut self, now: f64, fx: &mut Fx) {
        if self.relay_host.is_some() || now < self.challenge_deadline {
            return;
        }
        let Some(socket) = self.awaiting_challenge.take() else {
            return;
        };
        if self.link.socket() == Some(socket) {
            log::info!("[client] /terminal/ws got no device challenge; authenticating with the token");
            self.send_token_authenticate(socket, fx);
        }
    }

    pub(super) fn send_token_authenticate(&mut self, socket: Attempt, fx: &mut Fx) {
        self.signed_host = None;
        let payload = AcpAuthenticatePayload {
            token: self.config.token.clone(),
            protocol_version: WS_PROTOCOL_VERSION,
            device_id: self.config.device_id.clone(),
            client_instance_id: self.config.client_instance_id.clone(),
            host_local_token: self.config.host_local.as_ref().and_then(HostLocalCredential::read),
        };
        let payload = serde_json::to_value(payload).unwrap_or(Value::Null);
        self.send(socket, Purpose::Authenticate, WebTerminalRequestType::Authenticate, payload, None, fx);
    }

    /// Send a signed authenticate, after the browser's WebCrypto signature when it is pending.
    pub(super) fn send_signed(
        &mut self,
        socket: Attempt,
        challenge: &troupe_protocol::ws::AuthChallenge,
        payload: Value,
        now: f64,
        fx: &mut Fx,
    ) {
        self.signed_host = Some(challenge.host_id.clone());
        if payload.get("signature").and_then(Value::as_str)
            == Some(crate::device::WEBCRYPTO_SIGNATURE_PENDING)
        {
            let secret = payload.get("credential").and_then(Value::as_str);
            let public_spki = payload.get("publicSpki").and_then(Value::as_str);
            let Some((secret, public_spki)) = secret.zip(public_spki) else {
                for effect in self.relay_fail(socket, now) {
                    fx.push(effect);
                }
                return;
            };
            fx.push(Effect::Sign {
                socket,
                public_spki: public_spki.to_owned(),
                transcript: crate::device::transcript(challenge, secret, public_spki),
                await_commit: false,
            });
            self.signing = Some((socket, payload));
            return;
        }
        self.send(socket, Purpose::Authenticate, WebTerminalRequestType::Authenticate, payload, None, fx);
    }

    #[cfg(test)]
    pub(crate) fn pending_signature_for_test(&self) -> Option<Attempt> {
        self.signing.as_ref().map(|(socket, _)| *socket)
    }

    #[cfg(test)]
    pub(crate) fn seed_pending_signature_for_test(&mut self, socket: Attempt, payload: Value) {
        self.signing = Some((socket, payload));
    }

    pub(super) fn relay_signed(&mut self, socket: Attempt, signature: Option<String>, now: f64, fx: &mut Fx) {
        // #2844 review: a stale result (an earlier attempt's late signature)
        // leaves the current attempt's pending payload in place.
        if self.signing.as_ref().map(|(pending, _)| *pending) != Some(socket)
            || self.link.socket() != Some(socket)
        {
            return;
        }
        let Some((_, mut payload)) = self.signing.take() else {
            return;
        };
        let Some(signature) = signature
            .filter(|sig| !sig.is_empty() && sig != crate::device::WEBCRYPTO_SIGNATURE_PENDING)
        else {
            log::warn!("[client] /terminal/ws device signing failed");
            for effect in self.relay_fail(socket, now) {
                fx.push(effect);
            }
            return;
        };
        payload["signature"] = Value::String(signature);
        self.send(socket, Purpose::Authenticate, WebTerminalRequestType::Authenticate, payload, None, fx);
    }
}
