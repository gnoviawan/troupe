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
/// effect is the wrapped machine's, byte for byte.
pub struct RacingWsClient {
    inner: WsClient,
    race: Option<RouteRaceConfig>,
    mode: Mode,
    next_probe: u32,
    winner: Option<RaceWinner>,
}

impl RacingWsClient {
    #[must_use]
    pub fn new(inner: WsClient, race: Option<RouteRaceConfig>) -> Self {
        Self {
            inner,
            race,
            mode: Mode::Forward,
            next_probe: 0,
            winner: None,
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
        let Some(config) = self.race.clone() else {
            return;
        };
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
        let machine = RouteProbe::new(ProbeConfig {
            base_url: route.url.clone(),
            expected_host_id: config.host_id.clone(),
            expected_public_spki: config.public_spki.clone(),
            authenticate_payload: config.authenticate_payload.clone(),
        });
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
                self.winner = success.map(|success| RaceWinner {
                    route: route.clone(),
                    host_id: success.host_id,
                    public_spki: success.public_spki,
                    advertised_routes: success.advertised_routes,
                    history_mode: success.history_mode,
                    runtime_policy: success.runtime_policy,
                });
                for (attempt, _) in std::mem::take(&mut race.probes) {
                    fx.push(Effect::Close { socket: attempt });
                }
                race.urls.clear();
                let socket = race.inner_socket;
                let url = RouteProbe::socket_url(&route.url);
                race.done = true;
                if let Some(url) = url {
                    fx.push(Effect::Open { socket, url });
                } else {
                    self.inner_socket_closed(socket, now, fx);
                }
            }
            RaceEffect::Failed { message } => {
                log::info!("[client] saved-host route race failed: {message}");
                let socket = race.inner_socket;
                race.done = true;
                self.inner_socket_closed(socket, now, fx);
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
        let Some(config) = self.race.clone() else {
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
            SocketEvent::Closed { code, .. } => SocketEvent::Closed { socket: Attempt(1), code },
        };
        let Some(probe) = race.probes.get_mut(&external) else {
            return;
        };
        let effects = probe.machine.step(Event::Socket(internal), now);
        self.probe_effects(race, external, effects, now, fx);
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
                    self.start_race(socket, now, fx);
                }
                effect => fx.push(effect),
            }
        }
    }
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
                    let attempt = match socket_event {
                        SocketEvent::Opened(attempt) => Some(attempt),
                        SocketEvent::Text(attempt, _) => Some(attempt),
                        SocketEvent::Closed { socket, .. } => Some(socket),
                    };
                    if let Some(attempt) = attempt
                        && race.probes.contains_key(&attempt)
                    {
                        self.probe_event(&mut race, attempt, socket_event, now, &mut fx);
                    }
                    if !race.done {
                        self.mode = Mode::Racing(race);
                    }
                    return fx;
                }
                Event::Tick => {
                    if let Some(config) = self.race.clone() {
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
        let inner = self.inner.step(event, now);
        self.inner_effects(inner, now, &mut fx);
        fx
    }
}

fn millis(now: f64) -> u64 {
    (now.max(0.0) * 1_000.0) as u64
}

#[cfg(test)]
#[path = "raced_ws_tests.rs"]
mod tests;
