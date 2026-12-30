//! The lifecycle both sockets share: open, `authenticate`, stay live on host
//! frames, probe a silent host, and reconnect with jittered exponential
//! backoff. It mirrors the React client's timing policy
//! (`ws-transport-timing.ts`, `liveness.ts`).

use rune_core::machine::{Attempt, Effects, Seq};

/// Upgrade plus `authenticate` budget.
pub const HANDSHAKE_S: f64 = 10.0;
pub const BACKOFF_BASE_S: f64 = 0.5;
pub const BACKOFF_MAX_S: f64 = 8.0;
/// The delay is scaled by a uniform factor in `1 ± BACKOFF_JITTER`.
pub const BACKOFF_JITTER: f64 = 0.25;
/// A connection that stayed up this long reconnects at the base delay.
pub const STABLE_S: f64 = 20.0;
/// The `/ws` host writes a heartbeat every 10 s; this much silence starts a
/// probe. `/terminal/ws` has no heartbeat (see [`Liveness::CloseOnly`]).
pub const SILENCE_S: f64 = 25.0;
/// How long a probe `ping` may go unanswered before the socket is replaced.
pub const PROBE_S: f64 = 5.0;
/// Ticks on schedule are at most [`SILENCE_S`] apart while live. A longer gap
/// since the machine last ran means the client itself was stalled (a blocked
/// wasm main thread, a suspended process, a throttled hidden tab): frames may
/// be queued behind the timer, so the gap alone does not fail the link. The
/// late tick probes at once instead, and queued frames answer the probe.
pub const STALL_S: f64 = SILENCE_S + PROBE_S;
/// Keepalive `ping` cadence while live, under the host's 75 s idle timeout.
pub const PING_EVERY_S: f64 = 30.0;
/// The host's idle timeout for a socket that sent no `background` frame. A
/// hidden page can go quiet longer: Chrome's budget throttling, when the page
/// works in the background, stretched a 30 s ping to 76 s, and a frozen page
/// sends nothing until it thaws. A direct socket survived a 2-minute freeze on
/// the browser's protocol pongs; the relayed socket in #2983 did not.
pub const HOST_IDLE_S: f64 = 75.0;
/// WebSocket close code the host sends when it stops (`CLOSE_GOING_AWAY`).
pub const HOST_GOING_AWAY: u16 = 1001;

/// Where the connection is.
#[derive(Clone, Debug, PartialEq)]
pub enum Link {
    Idle,
    Opening {
        socket: Attempt,
        tries: u32,
        deadline: f64,
    },
    Authenticating {
        socket: Attempt,
        tries: u32,
        deadline: f64,
    },
    Live {
        socket: Attempt,
        tries: u32,
        since: f64,
        heard: f64,
        next_ping: f64,
        probe: Probe,
    },
    Backoff {
        tries: u32,
        due: f64,
    },
    /// The host refused this client for good (bad token, protocol mismatch).
    /// Only a new [`LinkEvent::Start`], or another address ([`LinkEvent::Redial`]), tries again.
    Halted {
        code: String,
        message: String,
    },
    /// The host closed the socket on purpose ([`HOST_GOING_AWAY`]). Nothing
    /// reconnects until [`LinkEvent::Start`] (a health probe, or the user).
    HostOffline,
}

/// Whether a silent host is being asked if it is still there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Probe {
    Quiet,
    /// `stalled`: a late tick started this probe. A later late tick honors its
    /// deadline, so a throttled tab with a dead socket still fails the link.
    Waiting {
        deadline: f64,
        stalled: bool,
    },
}

/// What the app shows about the connection.
#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    Connecting,
    Live,
    /// Waiting `delay_s` before attempt number `tries`.
    Reconnecting {
        tries: u32,
        delay_s: f64,
    },
    Halted {
        code: String,
        message: String,
    },
    /// The host stopped on purpose. The lamp can ask the user to retry.
    HostOffline,
    Stopped,
}

#[derive(Clone, Debug, PartialEq)]
pub enum LinkEvent {
    Start,
    Stop,
    Opened(Attempt),
    Closed(Attempt),
    /// The host closed `socket` with [`HOST_GOING_AWAY`].
    HostGone(Attempt),
    /// Any frame from the host on `socket`.
    Heard(Attempt),
    AuthOk(Attempt),
    AuthRefused {
        socket: Attempt,
        code: String,
        message: String,
        fatal: bool,
    },
    Tick,
    /// The address to dial changed: a link that is dialing, waiting to dial or
    /// refused starts over now. A live link, or one that stopped, stays as it is.
    Redial,
    /// The page was hidden (`true`) or shown again (`false`).
    Visibility {
        hidden: bool,
    },
    /// The page shows again after `away_s` seconds, by the wall clock: a timer may have stood
    /// still while the device slept.
    Returned {
        away_s: f64,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub enum LinkEffect {
    Open(Attempt),
    Close(Attempt),
    /// Send the `authenticate` request on `socket`.
    Authenticate(Attempt),
    /// Send a `ping` request on `socket`.
    Ping(Attempt),
    /// Send the id-less `background` (or `foreground`) frame on `socket`. While
    /// a socket is backgrounded the host waits 5 minutes for a frame instead of
    /// [`HOST_IDLE_S`]; any other frame ends that, so a hidden page sends
    /// `background` again after each one.
    Lifecycle {
        socket: Attempt,
        background: bool,
    },
    WakeAt(f64),
    /// `socket` is authenticated: resubscribe everything.
    Up(Attempt),
    /// The live socket is gone: everything sent on it is unanswered.
    Down,
    Status(Status),
}

/// A page away for longer than this no longer trusts a socket it can't probe
/// (`VISIBILITY_STALE_THRESHOLD_MS`).
pub const AWAY_S: f64 = 30.0;

/// How a live socket is judged alive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Liveness {
    /// The host writes a heartbeat (`/ws`): silence starts a `ping` probe, and
    /// an unanswered probe replaces the socket.
    Heartbeat,
    /// The host writes nothing on a timer (`/terminal/ws`): only a close or a
    /// failed read or write ends the socket.
    CloseOnly,
}

/// The lifecycle state with its attempt counter and jitter source.
#[derive(Clone, Debug)]
pub struct LinkMachine {
    pub state: Link,
    liveness: Liveness,
    seq: Seq,
    rng: u64,
    /// When the machine last ran a step, to tell a client stall from host silence.
    stepped: f64,
    /// The page is hidden, so its timers may be throttled.
    hidden: bool,
}

impl LinkMachine {
    #[must_use]
    pub fn new(seed: u64, liveness: Liveness) -> Self {
        Self {
            state: Link::Idle,
            liveness,
            seq: Seq::default(),
            rng: seed | 1,
            stepped: 0.0,
            hidden: false,
        }
    }

    /// Whether the page is hidden.
    #[must_use]
    pub fn hidden(&self) -> bool {
        self.hidden
    }

    /// The socket a frame must arrive on to count, while one is open.
    #[must_use]
    pub fn socket(&self) -> Option<Attempt> {
        match self.state {
            Link::Opening { socket, .. }
            | Link::Authenticating { socket, .. }
            | Link::Live { socket, .. } => Some(socket),
            Link::Idle | Link::Backoff { .. } | Link::Halted { .. } | Link::HostOffline => None,
        }
    }

    /// The authenticated socket, if any.
    #[must_use]
    pub fn live(&self) -> Option<Attempt> {
        match self.state {
            Link::Live { socket, .. } => Some(socket),
            _ => None,
        }
    }

    pub fn step(&mut self, event: LinkEvent, now: f64) -> Effects<LinkEffect> {
        let previous = std::mem::replace(&mut self.stepped, now);
        if let LinkEvent::Closed(s) = event {
            return if self.socket() == Some(s) {
                self.fail(now)
            } else {
                Effects::none()
            };
        }
        if let LinkEvent::HostGone(s) = event {
            return if self.socket() == Some(s) {
                self.host_offline()
            } else {
                Effects::none()
            };
        }
        match (&mut self.state, event) {
            (Link::Idle | Link::Halted { .. } | Link::HostOffline, LinkEvent::Start) => {
                self.open(0, now, true)
            }
            (_, LinkEvent::Start) => Effects::none(),
            (_, LinkEvent::Stop) => {
                let mut fx = Effects::none();
                if let Some(socket) = self.socket() {
                    fx.push(LinkEffect::Close(socket));
                }
                if self.live().is_some() {
                    fx.push(LinkEffect::Down);
                }
                self.state = Link::Idle;
                fx.push(LinkEffect::Status(Status::Stopped));
                fx
            }
            (
                Link::Opening {
                    socket,
                    tries,
                    deadline,
                },
                LinkEvent::Opened(s),
            ) if *socket == s => {
                let (socket, tries, deadline) = (*socket, *tries, *deadline);
                self.state = Link::Authenticating {
                    socket,
                    tries,
                    deadline,
                };
                Effects::one(LinkEffect::Authenticate(socket))
            }
            (
                Link::Live {
                    socket,
                    heard,
                    probe,
                    ..
                },
                LinkEvent::Heard(s),
            ) if *socket == s => {
                *heard = now;
                *probe = Probe::Quiet;
                Effects::none()
            }
            (
                Link::Authenticating {
                    socket,
                    tries,
                    deadline,
                },
                LinkEvent::AuthOk(s),
            ) if *socket == s => {
                if now >= *deadline {
                    log::info!("[client] handshake did not finish within {HANDSHAKE_S}s");
                    return self.fail(now);
                }
                let (socket, tries) = (*socket, *tries);
                let next_ping = now + PING_EVERY_S;
                self.state = Link::Live {
                    socket,
                    tries,
                    since: now,
                    heard: now,
                    next_ping,
                    probe: Probe::Quiet,
                };
                let mut fx = Effects::none();
                fx.push(LinkEffect::Status(Status::Live));
                fx.push(LinkEffect::Up(socket));
                if self.liveness == Liveness::Heartbeat {
                    if self.hidden {
                        fx.push(LinkEffect::Lifecycle {
                            socket,
                            background: true,
                        });
                    }
                    fx.push(LinkEffect::WakeAt(next_ping.min(now + SILENCE_S)));
                }
                fx
            }
            (
                Link::Authenticating { socket, .. },
                LinkEvent::AuthRefused {
                    socket: s,
                    code,
                    message,
                    fatal,
                },
            ) if *socket == s => {
                if !fatal {
                    return self.fail(now);
                }
                log::warn!("[client] host refused authenticate: {code}");
                self.state = Link::Halted {
                    code: code.clone(),
                    message: message.clone(),
                };
                Effects::two(
                    LinkEffect::Close(s),
                    LinkEffect::Status(Status::Halted { code, message }),
                )
            }
            (
                Link::Opening { socket, .. } | Link::Authenticating { socket, .. },
                LinkEvent::Redial,
            ) => {
                let mut fx = Effects::one(LinkEffect::Close(*socket));
                fx.extend(self.open(0, now, false));
                fx
            }
            (Link::Backoff { .. }, LinkEvent::Redial) => self.open(0, now, false),
            // The old address refused; the new one has not answered yet.
            (Link::Halted { .. }, LinkEvent::Redial) => self.open(0, now, true),
            (_, LinkEvent::Tick) => self.tick(now, previous),
            (_, LinkEvent::Visibility { hidden }) => self.visibility(hidden, now),
            // The network can have dropped the socket without a word, and there is no probe to
            // ask with. A heartbeat link asks (`visibility`).
            (Link::Live { .. }, LinkEvent::Returned { away_s })
                if self.liveness == Liveness::CloseOnly && away_s > AWAY_S =>
            {
                log::info!("[client] the page was away for {away_s:.0}s; replacing the socket");
                self.fail(now)
            }
            _ => Effects::none(),
        }
    }

    /// The page was hidden or shown. A live `/ws` socket tells the host, and a
    /// page shown again asks the host at once whether the socket outlived the
    /// throttled stretch, rather than waiting out [`SILENCE_S`].
    fn visibility(&mut self, hidden: bool, now: f64) -> Effects<LinkEffect> {
        if self.hidden == hidden {
            return Effects::none();
        }
        self.hidden = hidden;
        let heartbeat = self.liveness == Liveness::Heartbeat;
        let Link::Live { socket, probe, .. } = &mut self.state else {
            return Effects::none();
        };
        if !heartbeat {
            return Effects::none();
        }
        let socket = *socket;
        let mut fx = Effects::one(LinkEffect::Lifecycle {
            socket,
            background: hidden,
        });
        if !hidden && *probe == Probe::Quiet {
            let deadline = now + PROBE_S;
            *probe = Probe::Waiting {
                deadline,
                stalled: false,
            };
            fx.push(LinkEffect::Ping(socket));
            fx.push(LinkEffect::WakeAt(deadline));
        }
        fx
    }

    fn tick(&mut self, now: f64, previous: f64) -> Effects<LinkEffect> {
        match &mut self.state {
            Link::Opening { deadline, .. } | Link::Authenticating { deadline, .. }
                if now >= *deadline =>
            {
                log::info!("[client] handshake did not finish within {HANDSHAKE_S}s");
                self.fail(now)
            }
            Link::Backoff { tries, due } if now >= *due => {
                let tries = *tries;
                self.open(tries, now, false)
            }
            Link::Live {
                socket,
                heard,
                next_ping,
                probe,
                ..
            } if self.liveness == Liveness::Heartbeat => {
                let socket = *socket;
                let mut fx = Effects::none();
                let stalled = now - previous;
                if stalled > STALL_S && !matches!(*probe, Probe::Waiting { stalled: true, .. }) {
                    log::info!(
                        "[client] client did not run for {stalled:.0}s (stalled or throttled); probing the host now"
                    );
                    *probe = Probe::Waiting {
                        deadline: now + PROBE_S,
                        stalled: true,
                    };
                    fx.push(LinkEffect::Ping(socket));
                    *next_ping = now + PING_EVERY_S;
                }
                match *probe {
                    Probe::Waiting { deadline, .. } if now >= deadline => {
                        log::info!(
                            "[client] host silent for {:.0}s and the probe went unanswered",
                            now - *heard
                        );
                        return self.fail(now);
                    }
                    Probe::Quiet if now - *heard >= SILENCE_S => {
                        *probe = Probe::Waiting {
                            deadline: now + PROBE_S,
                            stalled: false,
                        };
                        fx.push(LinkEffect::Ping(socket));
                    }
                    _ => {}
                }
                if now >= *next_ping {
                    *next_ping = now + PING_EVERY_S;
                    fx.push(LinkEffect::Ping(socket));
                }
                let due = match *probe {
                    Probe::Waiting { deadline, .. } => deadline,
                    Probe::Quiet => *heard + SILENCE_S,
                };
                fx.push(LinkEffect::WakeAt(due.min(*next_ping)));
                fx
            }
            _ => Effects::none(),
        }
    }

    fn open(&mut self, tries: u32, now: f64, first: bool) -> Effects<LinkEffect> {
        let socket = self.seq.next();
        let deadline = now + HANDSHAKE_S;
        self.state = Link::Opening {
            socket,
            tries,
            deadline,
        };
        let mut fx = Effects::none();
        if first {
            fx.push(LinkEffect::Status(Status::Connecting));
        }
        fx.push(LinkEffect::Open(socket));
        fx.push(LinkEffect::WakeAt(deadline));
        fx
    }

    /// The host stopped on purpose: close the socket and wait. A backoff loop
    /// would only burn battery until someone starts the host again.
    fn host_offline(&mut self) -> Effects<LinkEffect> {
        let mut fx = Effects::none();
        if let Some(socket) = self.socket() {
            fx.push(LinkEffect::Close(socket));
        }
        if self.live().is_some() {
            fx.push(LinkEffect::Down);
        }
        self.state = Link::HostOffline;
        fx.push(LinkEffect::Status(Status::HostOffline));
        fx
    }

    /// The socket failed or was given up: close it and wait out the backoff.
    fn fail(&mut self, now: f64) -> Effects<LinkEffect> {
        let mut fx = Effects::none();
        if let Some(socket) = self.socket() {
            fx.push(LinkEffect::Close(socket));
        }
        let tries = match self.state {
            Link::Live { tries, since, .. } => {
                fx.push(LinkEffect::Down);
                if now - since >= STABLE_S { 0 } else { tries }
            }
            Link::Opening { tries, .. } | Link::Authenticating { tries, .. } => tries,
            Link::Idle | Link::Backoff { .. } | Link::Halted { .. } | Link::HostOffline => {
                return Effects::none();
            }
        };
        let delay_s = self.backoff(tries);
        let due = now + delay_s;
        self.state = Link::Backoff {
            tries: tries + 1,
            due,
        };
        fx.push(LinkEffect::Status(Status::Reconnecting {
            tries: tries + 1,
            delay_s,
        }));
        fx.push(LinkEffect::WakeAt(due));
        fx
    }

    /// `base * 2^tries` capped at the max, scaled by the jitter factor.
    fn backoff(&mut self, tries: u32) -> f64 {
        let raw = (BACKOFF_BASE_S * 2f64.powi(tries.min(16) as i32)).min(BACKOFF_MAX_S);
        raw * (1.0 + (self.unit() * 2.0 - 1.0) * BACKOFF_JITTER)
    }

    /// A uniform value in `[0, 1)` from xorshift64*.
    fn unit(&mut self) -> f64 {
        self.rng ^= self.rng >> 12;
        self.rng ^= self.rng << 25;
        self.rng ^= self.rng >> 27;
        let bits = self.rng.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 11;
        bits as f64 / (1u64 << 53) as f64
    }
}
