//! `/ws` with automatic saved-host route choice wrapped around the ordinary
//! session machine.
//!
//! The wrapper races only probe sockets. Session subscriptions, cursors and
//! the command ledger never leave the inner [`WsClient`], so a route change
//! uses the same exactly-once resubscribe and command-id resend path as any
//! other reconnect. Until a credential payload factory exists the wrapper is
//! not constructed; the shared bearer token is never sent to an alternate
//! route.

use std::collections::BTreeMap;

use model::remote::{RaceEffect, RaceEvent, RouteRacer, SavedHostRoute};
use rune_core::machine::{Attempt, Effects};
use troupe_protocol::ws::{AcpRuntimePolicy, HistoryMode, Route};

use crate::machine::{Effect, Event, Machine, SocketEvent};
use crate::route_probe::{
    AuthenticatePayload, Output as ProbeOutput, ProbeConfig, ProbeSuccess, RouteProbe,
};
use crate::ws::{Command, Output, WsClient};

/// A probe refusal that no other route can fix: the host answered, and it refused this
/// device or client (React's `ROUTE_RACE_REFUSALS`). The signed `/ws` challenge refuses a
/// revoked key with `AUTH_REVOKED`, not `DEVICE_REVOKED` (#2983); racing on after it retried
/// every saved route forever.
#[must_use]
pub fn is_route_refusal(code: &str) -> bool {
    crate::device::device_refusal_kind(code).is_some()
        || matches!(
            code.to_ascii_uppercase().as_str(),
            "AUTH_INVALID_SECRET" | "PROTOCOL_VERSION_MISMATCH" | "UNAUTHORIZED" | "INVALID_CLIENT_IDENTITY"
        )
}

/// The halt code when this device no longer holds a credential for the host: the same
/// re-pair refusal the host sends for a key it does not know.
pub const CREDENTIAL_GONE: &str = "AUTH_UNKNOWN_CREDENTIAL";
const CREDENTIAL_GONE_MESSAGE: &str = "this device no longer holds a key for this computer; pair again";

/// Probe attempts live outside the small sequence the inner link uses, so a
/// late close of a cancelled probe can never look like the session socket.
const PROBE_ATTEMPT_BASE: u32 = 1 << 30;

/// A saved host's route race input. `authenticate_payload` is the credential
/// layer's seam; no legacy/shared bearer token is implicit here.
#[derive(Clone)]
pub struct RouteRaceConfig {
    pub host_id: String,
    pub public_spki: String,
    pub routes: Vec<SavedHostRoute>,
    pub page_protocol: Option<String>,
    pub last_successful_url: Option<String>,
    pub authenticate_payload: AuthenticatePayload,
}

impl std::fmt::Debug for RouteRaceConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RouteRaceConfig")
            .field("host_id", &self.host_id)
            .field("public_spki", &self.public_spki)
            .field("routes", &self.routes)
            .field("page_protocol", &self.page_protocol)
            .field("last_successful_url", &self.last_successful_url)
            .finish_non_exhaustive()
    }
}

/// The authenticated route the last race chose.
#[derive(Clone, Debug, PartialEq)]
pub struct RaceWinner {
    pub route: SavedHostRoute,
    pub host_id: String,
    pub public_spki: Option<String>,
    pub advertised_routes: Option<Vec<Route>>,
    pub history_mode: Option<HistoryMode>,
    pub runtime_policy: Option<AcpRuntimePolicy>,
}

struct Probe {
    machine: RouteProbe,
    route: SavedHostRoute,
}

struct Race {
    done: bool,
    standby: bool,
    racer: RouteRacer,
    probes: BTreeMap<Attempt, Probe>,
    urls: BTreeMap<String, Attempt>,
    inner_socket: Attempt,
    successes: BTreeMap<String, ProbeSuccess>,
}

enum Mode {
    Forward,
    Racing(Race),
}

/// The session machine plus route choice. With `race` `None` every input and
/// effect is the wrapped machine's, byte for byte, but for a relay address this
/// device has no key for: that one is refused before it is opened.
pub struct RacingWsClient {
    inner: WsClient,
    race: Option<RouteRaceConfig>,
    mode: Mode,
    next_probe: u32,
    standby: Option<Race>,
    standby_index: usize,
    standby_ready: Option<(SavedHostRoute, ProbeSuccess, Attempt)>,
    switch_policy: model::remote::RouteSwitchPolicy,
    winner: Option<RaceWinner>,
    /// Inner logical socket -> already-authenticated probe socket.
    adopted: BTreeMap<Attempt, Attempt>,
    /// The probe reply used to answer the inner machine's one authenticate send.
    adopted_auth: BTreeMap<Attempt, ProbeSuccess>,
    /// External probe socket -> active E2EE cipher session (for `RouteKind::Relay`).
    adopted_e2ee: BTreeMap<Attempt, crate::e2ee::E2eeSessionHandle>,
}

impl RacingWsClient {
    #[must_use]
    pub fn new(inner: WsClient, race: Option<RouteRaceConfig>) -> Self {
        Self {
            inner,
            race,
            mode: Mode::Forward,
            next_probe: 0,
            standby: None,
            standby_index: 0,
            standby_ready: None,
            switch_policy: Default::default(),
            winner: None,
            adopted: BTreeMap::new(),
            adopted_auth: BTreeMap::new(),
            adopted_e2ee: BTreeMap::new(),
        }
    }

    #[must_use]
    pub fn inner(&self) -> &WsClient {
        &self.inner
    }

    #[must_use]
    pub fn winner(&self) -> Option<&RaceWinner> {
        self.winner.as_ref()
    }

    /// The race input for the device's enrollment state now (#2844 review).
    /// While an unspent relay pairing code is this device's only way in, the
    /// race keeps to relay routes and answers them with the relay factory, the
    /// only one that may send the code. Once enrolled, every saved route races
    /// again with the ordinary factory, so a dropped relay falls back to a
    /// reachable LAN or tunnel route without rebuilding the client.
    #[must_use]
    pub fn current_race_config(&self) -> Option<RouteRaceConfig> {
        let mut config = self.race.clone()?;
        let inner = self.inner.config();
        if let Some(device) = inner.device.as_ref()
            && device.has_relay_pairing_for(&config.host_id)
            && !device.restore(&config.host_id)
        {
            config
                .routes
                .retain(|route| route.kind == troupe_protocol::ws::RouteKind::Relay);
            config.authenticate_payload = std::sync::Arc::new(device.relay_route_payload_factory(
                inner.client_instance_id.clone(),
                inner.device_id.clone(),
            ));
        }
        Some(config)
    }

    /// True when this device holds nothing that could answer the host's challenge: no key,
    /// Connect grant or pairing code. No route can authenticate until the user pairs again.
    fn credential_gone(&self, host_id: &str) -> bool {
        self.inner.config().device.as_ref().is_some_and(|device| !device.can_authenticate_route(host_id))
    }

    /// True when a link with no race would dial a relay without a key for the computer behind it.
    /// Only a race signs in over the relay's encrypted channel, and it needs that key.
    fn relay_without_key(&self) -> bool {
        crate::host_pin::relay_host_id(&self.inner.config().base_url).is_some_and(|host_id| self.credential_gone(&host_id))
    }

    /// Ends the link until the user pairs again. `socket` was never opened.
    fn refuse_without_key(&mut self, socket: Attempt, now: f64, fx: &mut Effects<Effect<Output>>) {
        let effects = self.inner.route_refused(socket, CREDENTIAL_GONE.to_owned(), CREDENTIAL_GONE_MESSAGE.to_owned(), now);
        self.inner_effects(effects, now, fx);
    }

    fn probe_attempt(&mut self) -> Attempt {
        self.next_probe = self.next_probe.wrapping_add(1);
        Attempt(PROBE_ATTEMPT_BASE.wrapping_add(self.next_probe))
    }

    fn start_race(
        &mut self,
        inner_socket: Attempt,
        now: f64,
        fx: &mut Effects<Effect<Output>>,
    ) {
        let Some(config) = self.current_race_config() else {
            return;
        };
        if self.credential_gone(&config.host_id) {
            self.mode = Mode::Forward;
            self.refuse_without_key(inner_socket, now, fx);
            return;
        }
        let now_ms = millis(now);
        let (racer, initial) = RouteRacer::start(
            &config.host_id,
            &config.routes,
            config.page_protocol.as_deref(),
            config.last_successful_url.as_deref(),
            now_ms,
        );
        let mut race = Race {
            done: false,
            standby: false,
            racer,
            probes: BTreeMap::new(),
            urls: BTreeMap::new(),
            inner_socket,
            successes: BTreeMap::new(),
        };
        for effect in initial {
            self.race_effect(&mut race, &config, effect, now, fx);
        }
        if race.done {
            self.mode = Mode::Forward;
        } else {
            self.mode = Mode::Racing(race);
        }
    }

    fn start_probe(
        &mut self,
        race: &mut Race,
        config: &RouteRaceConfig,
        route: SavedHostRoute,
        now: f64,
        fx: &mut Effects<Effect<Output>>,
    ) {
        let external = self.probe_attempt();
        let probe_config = ProbeConfig {
            base_url: route_base(&route, &config.host_id),
            expected_host_id: config.host_id.clone(),
            expected_public_spki: config.public_spki.clone(),
            authenticate_payload: config.authenticate_payload.clone(),
        };
        let machine = if route.kind == troupe_protocol::ws::RouteKind::Relay {
            RouteProbe::new_relay(probe_config)
        } else {
            RouteProbe::new(probe_config)
        };
        race.urls.insert(route.url.clone(), external);
        race.probes.insert(external, Probe { machine, route });
        let Some(probe) = race.probes.get_mut(&external) else {
            return;
        };
        let effects = probe.machine.step(Event::Start, now);
        self.probe_effects(race, external, effects, now, fx);
    }

    fn race_effect(
        &mut self,
        race: &mut Race,
        config: &RouteRaceConfig,
        effect: RaceEffect,
        now: f64,
        fx: &mut Effects<Effect<Output>>,
    ) {
        match effect {
            RaceEffect::StartProbe { route, .. } => self.start_probe(race, config, route, now, fx),
            RaceEffect::CancelProbe { url } => {
                if let Some(attempt) = race.urls.remove(&url) {
                    race.probes.remove(&attempt);
                    fx.push(Effect::Close { socket: attempt });
                }
            }
            RaceEffect::WakeAt(due_ms) => fx.push(Effect::WakeAt(due_ms as f64 / 1_000.0)),
            RaceEffect::Won { route } => {
                let success = race.successes.remove(&route.url);
                let winner_attempt = race.urls.get(&route.url).copied();
                let mut winner_e2ee = None;
                if let Some(attempt) = winner_attempt {
                    // The winner is already open and authenticated; it is not a loser.
                    if let Some(mut winning_probe) = race.probes.remove(&attempt) {
                        winner_e2ee = winning_probe.machine.take_e2ee_session();
                    }
                }
                for (attempt, _) in std::mem::take(&mut race.probes) {
                    fx.push(Effect::Close { socket: attempt });
                }
                race.urls.clear();
                let socket = race.inner_socket;
                race.done = true;
                if let (Some(success), Some(external)) = (success, winner_attempt) {
                    if let Some(e2ee) = winner_e2ee {
                        self.adopted_e2ee.insert(external, e2ee);
                    }
                    if race.standby {
                        self.switch_policy.note_unhealthy(&route.url);
                        self.switch_policy.note_healthy(&route.url, millis(now));
                        self.standby_ready = Some((route, success, external));
                        fx.push(Effect::WakeAt(now + 10.0));
                        return;
                    }
                    self.adopt_winner(socket, route, external, success, now, fx);
                } else {
                    self.inner_socket_closed(socket, now, fx);
                }
            }
            RaceEffect::Failed { message } => {
                for (attempt, _) in std::mem::take(&mut race.probes) {
                    fx.push(Effect::Close { socket: attempt });
                }
                race.urls.clear();
                log::info!("[client] saved-host route race failed: {message}");
                let socket = race.inner_socket;
                race.done = true;
                if !race.standby { self.inner_socket_closed(socket, now, fx); }
            }
        }
    }

    fn inner_socket_closed(&mut self, socket: Attempt, now: f64, fx: &mut Effects<Effect<Output>>) {
        let inner = self.inner.step(
            Event::Socket(SocketEvent::Closed { socket, code: None }),
            now,
        );
        self.inner_effects(inner, now, fx);
    }

    fn retire_adopted(&mut self, inner_socket: Attempt, fx: &mut Effects<Effect<Output>>) {
        self.adopted_auth.remove(&inner_socket);
        if let Some(external) = self.adopted.remove(&inner_socket) {
            self.adopted_e2ee.remove(&external);
            if let Some(winner) = &self.winner {
                self.switch_policy.note_unhealthy(&winner.route.url);
            }
            fx.push(Effect::Close { socket: external });
        } else if self.race.is_none() {
            self.adopted_e2ee.remove(&inner_socket);
            fx.push(Effect::Close { socket: inner_socket });
        }
    }

    fn probe_effects(
        &mut self,
        race: &mut Race,
        external: Attempt,
        effects: Effects<Effect<ProbeOutput>>,
        now: f64,
        fx: &mut Effects<Effect<Output>>,
    ) {
        let mut outputs = Vec::new();
        for effect in effects {
            match effect {
                Effect::Open { url, .. } => fx.push(Effect::Open { socket: external, url }),
                Effect::Send { text, .. } => fx.push(Effect::Send { socket: external, text }),
                Effect::Sign { public_spki, transcript, await_commit, .. } => {
                    fx.push(Effect::Sign { socket: external, public_spki, transcript, await_commit })
                }
                Effect::Close { .. } => fx.push(Effect::Close { socket: external }),
                Effect::WakeAt(due) => fx.push(Effect::WakeAt(due)),
                Effect::Output(output) => outputs.push(output),
            }
        }
        for output in outputs {
            self.probe_output(race, external, output, now, fx);
        }
    }

    fn probe_output(
        &mut self,
        race: &mut Race,
        external: Attempt,
        output: ProbeOutput,
        now: f64,
        fx: &mut Effects<Effect<Output>>,
    ) {
        if !race.standby
            && let ProbeOutput::Failed(failure) = &output
            && let Some(code) = failure.code.clone().filter(|code| is_route_refusal(code)).or_else(|| {
                // A probe whose payload can no longer be built fails with no code; once another
                // carrier dropped the key, every route fails that way and the race would rerun
                // every minute (#2983 review).
                self.race.as_ref().filter(|config| self.credential_gone(&config.host_id)).map(|_| CREDENTIAL_GONE.to_owned())
            })
        {
            let code = code.as_str();
            race.done = true;
            for (attempt, _) in std::mem::take(&mut race.probes) {
                fx.push(Effect::Close { socket: attempt });
            }
            race.urls.clear();
            if let Some(device) = self.inner.config().device.as_ref()
                && let Some(config) = self.race.as_ref()
            {
                device.refused(&config.host_id, code);
            }
            let effects = self.inner.route_refused(race.inner_socket, code.to_owned(), failure.message.clone(), now);
            self.inner_effects(effects, now, fx);
            return;
        }
        let Some((url, event)) = race.probes.get(&external).map(|probe| {
            let url = probe.route.url.clone();
            let event = match &output {
                ProbeOutput::Authenticated(success) => RaceEvent::ProbeSucceeded {
                    url: url.clone(),
                    now: millis(now),
                    host_id: success.host_id.clone(),
                },
                ProbeOutput::Failed(failure) => RaceEvent::ProbeFailed {
                    url: url.clone(),
                    now: millis(now),
                    error: failure.message.clone(),
                },
            };
            (url, event)
        }) else {
            return;
        };
        let failed = matches!(&output, ProbeOutput::Failed(_));
        if let ProbeOutput::Authenticated(success) = output {
            race.successes.insert(url.clone(), success);
        }
        if failed {
            race.probes.remove(&external);
        }
        let Some(config) = self.current_race_config() else {
            return;
        };
        let effects = race.racer.step(event);
        for effect in effects {
            self.race_effect(race, &config, effect, now, fx);
        }
    }

    fn probe_event(
        &mut self,
        race: &mut Race,
        external: Attempt,
        event: SocketEvent,
        now: f64,
        fx: &mut Effects<Effect<Output>>,
    ) {
        if !race.probes.contains_key(&external) {
            return;
        }
        let internal = match event {
            SocketEvent::Opened(_) => SocketEvent::Opened(Attempt(1)),
            SocketEvent::Text(_, text) => SocketEvent::Text(Attempt(1), text),
            SocketEvent::Signed { signature, .. } => {
                SocketEvent::Signed { socket: Attempt(1), signature }
            }
            SocketEvent::Closed { code, .. } => SocketEvent::Closed { socket: Attempt(1), code },
        };
        let Some(probe) = race.probes.get_mut(&external) else {
            return;
        };
        let effects = probe.machine.step(Event::Socket(internal), now);
        self.probe_effects(race, external, effects, now, fx);
    }

    fn adopted_send(
        &mut self,
        inner_socket: Attempt,
        external: Attempt,
        text: String,
        now: f64,
        fx: &mut Effects<Effect<Output>>,
    ) {
        let is_authenticate = serde_json::from_str::<serde_json::Value>(&text)
            .ok()
            .is_some_and(|frame| frame.get("type").and_then(serde_json::Value::as_str) == Some("authenticate"));
        if !is_authenticate {
            let outbound = if let Some(e2ee) = self.adopted_e2ee.get(&external) {
                match e2ee.seal_text(&text) {
                    Ok(sealed) => sealed,
                    Err(_) => {
                        self.retire_adopted(inner_socket, fx);
                        self.inner_socket_closed(inner_socket, now, fx);
                        return;
                    }
                }
            } else {
                text
            };
            fx.push(Effect::Send { socket: external, text: outbound });
            return;
        }
        let Some(success) = self.adopted_auth.remove(&inner_socket) else {
            self.retire_adopted(inner_socket, fx);
            self.inner_socket_closed(inner_socket, now, fx);
            return;
        };
        let Ok(frame) = serde_json::from_str::<serde_json::Value>(&text) else {
            self.retire_adopted(inner_socket, fx);
            self.inner_socket_closed(inner_socket, now, fx);
            return;
        };
        let Some(id) = frame.get("id").and_then(serde_json::Value::as_str) else {
            self.retire_adopted(inner_socket, fx);
            self.inner_socket_closed(inner_socket, now, fx);
            return;
        };
        // The probe already authenticated this exact socket as the pinned host.
        // Answer the inner machine's handshake locally rather than sending its
        // legacy bearer-token payload to the alternate route.
        let reply = serde_json::json!({
            "id": id,
            "ok": true,
            "payload": authenticated_payload(&success),
        });
        let inner = self.inner.step(
            Event::Socket(SocketEvent::Text(inner_socket, reply.to_string())),
            now,
        );
        self.inner_effects(inner, now, fx);
    }

    /// The backend reports an adopted socket by its probe attempt; the inner
    /// machine knows it by the attempt its intercepted open carried.
    fn adopted_input(
        &mut self,
        event: Event<Command>,
        fx: &mut Effects<Effect<Output>>,
    ) -> (Event<Command>, Option<Attempt>) {
        let inverse = |adopted: &BTreeMap<Attempt, Attempt>, attempt: Attempt| {
            adopted
                .iter()
                .find(|(_, external)| **external == attempt)
                .map(|(inner, _)| *inner)
        };
        match event {
            Event::Socket(SocketEvent::Opened(attempt)) => {
                if let Some(inner) = inverse(&self.adopted, attempt) {
                    (Event::Socket(SocketEvent::Opened(inner)), Some(inner))
                } else {
                    (Event::Socket(SocketEvent::Opened(attempt)), None)
                }
            }
            Event::Socket(SocketEvent::Text(attempt, text)) => {
                if let Some(inner) = inverse(&self.adopted, attempt) {
                    if let Some(e2ee) = self.adopted_e2ee.get(&attempt) {
                        return match e2ee.open_text(&text) {
                            Ok(plain) => (Event::Socket(SocketEvent::Text(inner, plain)), Some(inner)),
                            Err(err) => {
                                log::warn!(
                                    "[client] relay E2EE frame decryption failed ({err:?}); closing socket"
                                );
                                self.retire_adopted(inner, fx);
                                (
                                    Event::Socket(SocketEvent::Closed { socket: inner, code: Some(1008) }),
                                    Some(inner),
                                )
                            }
                        };
                    }
                    (Event::Socket(SocketEvent::Text(inner, text)), Some(inner))
                } else {
                    (Event::Socket(SocketEvent::Text(attempt, text)), None)
                }
            }
            Event::Socket(SocketEvent::Signed { socket, signature }) => {
                if let Some(inner) = inverse(&self.adopted, socket) {
                    (Event::Socket(SocketEvent::Signed { socket: inner, signature }), Some(inner))
                } else {
                    (Event::Socket(SocketEvent::Signed { socket, signature }), None)
                }
            }
            Event::Socket(SocketEvent::Closed { socket, code }) => {
                self.adopted_e2ee.remove(&socket);
                if let Some(inner) = inverse(&self.adopted, socket) {
                    if let Some(winner) = &self.winner {
                        self.switch_policy.note_unhealthy(&winner.route.url);
                    }
                    (Event::Socket(SocketEvent::Closed { socket: inner, code }), Some(inner))
                } else {
                    (Event::Socket(SocketEvent::Closed { socket, code }), None)
                }
            }
            event => (event, None),
        }
    }

    fn standby_step(&mut self, event: &Event<Command>, now: f64, fx: &mut Effects<Effect<Output>>) {
        if matches!(event, Event::Stop) {
            if let Some(race) = self.standby.take() {
                for attempt in race.probes.keys() { fx.push(Effect::Close { socket: *attempt }); }
            }
            if let Some((_, _, socket)) = self.standby_ready.take() {
                self.adopted_e2ee.remove(&socket);
                fx.push(Effect::Close { socket });
            }
            return;
        }
        if let Event::Socket(SocketEvent::Closed { socket, .. }) = event
            && self.standby_ready.as_ref().is_some_and(|(_, _, attempt)| attempt == socket)
            && let Some((route, _, _)) = self.standby_ready.take()
        {
            self.switch_policy.note_unhealthy(&route.url);
            fx.push(Effect::WakeAt(now));
        }
        if let Some(mut race) = self.standby.take() {
            match event {
                Event::Socket(e) => {
                    let attempt = socket_event_attempt(e);
                    self.probe_event(&mut race, attempt, e.clone(), now, fx);
                }
                Event::Tick => {
                    if let Some(config) = self.current_race_config() {
                        for effect in race.racer.step(RaceEvent::Tick { now: millis(now) }) {
                            self.race_effect(&mut race, &config, effect, now, fx);
                        }
                    }
                }
                _ => {}
            }
            if !race.done { self.standby = Some(race); }
        }
        if !matches!(event, Event::Tick) { return; }
        if let Some((route, _, _)) = &self.standby_ready {
            let failed = self.inner.link().live().is_none();
            if self.winner.as_ref().is_some_and(|winner| self.switch_policy.should_switch(&winner.route, route, failed, millis(now))) {
                self.switch_policy.note_voluntary_switch(millis(now));
                if let Some(socket) = self.inner.link().live() {
                    self.retire_adopted(socket, fx);
                    self.inner_socket_closed(socket, now, fx);
                }
            }
            return;
        }
        if self.standby.is_some()
            || !self.winner.as_ref().is_some_and(|w| {
                matches!(
                    w.route.kind,
                    troupe_protocol::ws::RouteKind::Tunnel
                        | troupe_protocol::ws::RouteKind::Custom
                        | troupe_protocol::ws::RouteKind::Relay
                )
            })
        {
            return;
        }
        let Some(config) = self.current_race_config() else { return };
        let routes: Vec<_> = model::remote::plan_route_race(&config.routes, config.page_protocol.as_deref(), None).candidates.into_iter().filter(|p| !p.delayed).map(|p| p.route).collect();
        if routes.is_empty() { return; }
        let route = routes[self.standby_index % routes.len()].clone();
        self.standby_index += 1;
        let (racer, effects) = RouteRacer::start(&config.host_id, &[route], config.page_protocol.as_deref(), None, millis(now));
        let mut race = Race { done: false, standby: true, racer, probes: BTreeMap::new(), urls: BTreeMap::new(), inner_socket: Attempt(0), successes: BTreeMap::new() };
        for effect in effects { self.race_effect(&mut race, &config, effect, now, fx); }
        self.standby = Some(race);
    }

    /// Move the session to `route`, whose probe socket `external` is signed in. The app hears
    /// the address before the session goes live on it.
    fn adopt_winner(
        &mut self,
        socket: Attempt,
        route: SavedHostRoute,
        external: Attempt,
        success: ProbeSuccess,
        now: f64,
        fx: &mut Effects<Effect<Output>>,
    ) {
        fx.push(Effect::Output(Output::Route {
            host_id: success.host_id.clone(),
            base_url: route_base(&route, &success.host_id),
        }));
        self.winner = Some(RaceWinner {
            route,
            host_id: success.host_id.clone(),
            public_spki: success.public_spki.clone(),
            advertised_routes: success.advertised_routes.clone(),
            history_mode: success.history_mode,
            runtime_policy: success.runtime_policy.clone(),
        });
        self.adopt_success(socket, external, success, now, fx);
    }

    /// Adopt an already-authenticated probe socket as the inner machine's socket.
    /// A signed-device inner machine otherwise waits two seconds for a challenge
    /// that will never arrive on this socket. Give it the pinned host challenge
    /// shape locally; its signed authenticate is still intercepted and answered
    /// locally, so no authentication material is transmitted twice.
    fn adopt_success(
        &mut self,
        socket: Attempt,
        external: Attempt,
        success: ProbeSuccess,
        now: f64,
        fx: &mut Effects<Effect<Output>>,
    ) {
        self.adopted.insert(socket, external);
        self.adopted_auth.insert(socket, success.clone());
        // #2844 review: a probe that enrolled this device (a relay pairing code or
        // grant, redeemed inside the verified E2EE channel) hands its credential to
        // the device first. The inner machine then signs the local challenge with
        // that credential, instead of refusing for want of one, and handles the
        // reply (approval code included) like any enrollment.
        if success.credential.is_some()
            && let Some(device) = self.inner.config().device.as_ref()
        {
            device.enrolled(&success.host_id, &authenticated_payload(&success));
        }
        let inner = self.inner.step(Event::Socket(SocketEvent::Opened(socket)), now);
        self.inner_effects(inner, now, fx);
        if !self.adopted_auth.contains_key(&socket) {
            return;
        }
        let challenge = serde_json::json!({
            "sid": null,
            "seq": 0,
            "type": "authChallenge",
            "payload": {
                "version": 2,
                "hostId": success.host_id,
                "publicSpki": success.host.public_spki,
                "nonce": "route-adoption",
                "expiresAt": 4_000_000_000_u64,
                "carrier": "ws",
            }
        });
        let inner = self.inner.step(
            Event::Socket(SocketEvent::Text(socket, challenge.to_string())),
            now,
        );
        self.inner_effects(inner, now, fx);
    }

    fn inner_effects(
        &mut self,
        effects: Effects<Effect<Output>>,
        now: f64,
        fx: &mut Effects<Effect<Output>>,
    ) {
        for effect in effects {
            match effect {
                Effect::Open { socket, url } if self.race.is_some() => {
                    log::info!("[client] racing saved-host routes instead of opening {url}");
                    if let Some((route, success, external)) = self.standby_ready.take() {
                        self.adopt_winner(socket, route, external, success, now, fx);
                    } else { self.start_race(socket, now, fx); }
                }
                Effect::Open { socket, url } if self.relay_without_key() => {
                    log::info!("[client] not opening {url}: this device holds no key for that computer");
                    self.refuse_without_key(socket, now, fx);
                }
                Effect::Send { socket, text } => {
                    if let Some(external) = self.adopted.get(&socket).copied() {
                        self.adopted_send(socket, external, text, now, fx);
                    } else {
                        fx.push(Effect::Send { socket, text });
                    }
                }
                Effect::Close { socket } => self.retire_adopted(socket, fx),
                effect => fx.push(effect),
            }
        }
    }
}

/// The address `route` of host `host_id` is reached at.
fn route_base(route: &SavedHostRoute, host_id: &str) -> String {
    model::remote::route_endpoint_base(route, host_id).unwrap_or_else(|| route.url.clone())
}

fn socket_event_attempt(event: &SocketEvent) -> Attempt {
    match event {
        SocketEvent::Opened(attempt) | SocketEvent::Text(attempt, _) => *attempt,
        SocketEvent::Signed { socket, .. } | SocketEvent::Closed { socket, .. } => *socket,
    }
}

pub(crate) fn authenticated_payload(success: &ProbeSuccess) -> serde_json::Value {
    let mut payload = serde_json::Map::new();
    if let Ok(host) = serde_json::to_value(&success.host) {
        payload.insert("host".into(), host);
    }
    if let Some(routes) = &success.advertised_routes
        && let Ok(routes) = serde_json::to_value(routes)
    {
        payload.insert("routes".into(), routes);
    }
    if let Some(history_mode) = &success.history_mode
        && let Ok(history_mode) = serde_json::to_value(history_mode)
    {
        payload.insert("historyMode".into(), history_mode);
    }
    if let Some(runtime_policy) = &success.runtime_policy
        && let Ok(runtime_policy) = serde_json::to_value(runtime_policy)
    {
        payload.insert("runtimePolicy".into(), runtime_policy);
    }
    if let Some(protocol_version) = success.protocol_version {
        payload.insert("protocolVersion".into(), protocol_version.into());
    }
    if let Some(device) = &success.device
        && let Ok(device) = serde_json::to_value(device)
    {
        payload.insert("device".into(), device);
    }
    if let Some(credential) = &success.credential {
        payload.insert("credential".into(), credential.clone().into());
    }
    if let Some(code) = &success.approval_code {
        payload.insert("approvalCode".into(), code.clone().into());
    }
    serde_json::Value::Object(payload)
}

impl Machine for RacingWsClient {
    type Command = Command;
    type Output = Output;
    const PATH: &'static str = WsClient::PATH;

    fn step(&mut self, event: Event<Command>, now: f64) -> Effects<Effect<Output>> {
        let mut fx = Effects::none();
        if matches!(self.mode, Mode::Racing(_)) {
            let mut race = match std::mem::replace(&mut self.mode, Mode::Forward) {
                Mode::Racing(race) => race,
                Mode::Forward => unreachable!("mode checked as racing"),
            };
            match event.clone() {
                Event::Socket(socket_event) => {
                    let attempt = socket_event_attempt(&socket_event);
                    if race.probes.contains_key(&attempt) {
                        self.probe_event(&mut race, attempt, socket_event, now, &mut fx);
                    } else if self.standby.is_some() {
                        self.standby_step(&Event::Socket(socket_event), now, &mut fx);
                    } else if attempt >= Attempt(PROBE_ATTEMPT_BASE) {
                        self.adopted_e2ee.remove(&attempt);
                    }
                    if !race.done {
                        self.mode = Mode::Racing(race);
                    }
                    return fx;
                }
                Event::Tick => {
                    if let Some(config) = self.current_race_config() {
                        let effects = race.racer.step(RaceEvent::Tick { now: millis(now) });
                        for effect in effects {
                            self.race_effect(&mut race, &config, effect, now, &mut fx);
                        }
                    }
                    if !race.done {
                        self.mode = Mode::Racing(race);
                    }
                    return fx;
                }
                Event::Start => {
                    self.mode = Mode::Racing(race);
                    return fx;
                }
                Event::Stop => {
                    for (attempt, _) in std::mem::take(&mut race.probes) {
                        fx.push(Effect::Close { socket: attempt });
                    }
                    race.urls.clear();
                    race.done = true;
                }
                Event::Command(_) => {
                    self.mode = Mode::Racing(race);
                }
            }
        }
        self.standby_step(&event, now, &mut fx);
        if let Event::Socket(ref se) = event {
            let attempt = socket_event_attempt(se);
            if attempt >= Attempt(PROBE_ATTEMPT_BASE)
                && !self.adopted.values().any(|ext| *ext == attempt)
            {
                self.adopted_e2ee.remove(&attempt);
                return fx;
            }
        }
        let closed = matches!(event, Event::Socket(SocketEvent::Closed { .. }));
        let (event, adopted) = self.adopted_input(event, &mut fx);
        let inner = self.inner.step(event, now);
        self.inner_effects(inner, now, &mut fx);
        if closed && let Some(inner) = adopted {
            self.adopted.remove(&inner);
            self.adopted_auth.remove(&inner);
        }
        fx
    }
}

fn millis(now: f64) -> u64 {
    (now.max(0.0) * 1_000.0) as u64
}

#[cfg(test)]
#[path = "raced_ws_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "raced_ws_props_tests.rs"]
mod props_tests;
