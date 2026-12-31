//! Model-based property for how a live link judges its host alive (#3012, P1.3an), from
//! 3eb0044f3 (#2920): a client stall (a blocked wasm main thread, a suspended process, a
//! throttled hidden tab) held host frames in the queue behind the timer. The late tick then
//! failed the link on a probe the queued frames would have answered. Now a late tick probes at
//! once, and a probe started by a late tick is honored by the next late tick, so a dead socket
//! still fails.
//!
//! Each case takes a link live at 0.2 s, sometimes on a hidden page, then steps a random run of
//! ticks, frames on the live socket, frames on a stale socket and visibility changes. Gaps run
//! up to 40 s, and some run up to 2 minutes, so ticks are often late; some steps land exactly
//! on the wake time the link last asked for, as a timer on schedule does. At every step the
//! machine must match a model of the documented rules in the pings it sends, whether it fails,
//! the wake time it asks for and the lifecycle frame it sends:
//! - a frame on the live socket ends any probe; a frame on another socket does nothing;
//! - a tick more than `STALL_S` after the last step probes at once, unless a late tick already
//!   started the probe that is waiting;
//! - a waiting probe past its deadline fails the link; otherwise `SILENCE_S` of silence starts
//!   one;
//! - a keepalive ping goes out every `PING_EVERY_S`;
//! - a page shown again tells the host and probes at once; a hidden one tells the host.
//!
//! Three consequences are also checked on the machine itself, without the model:
//! - a tick at or past a waiting probe's deadline fails the link, unless it is the late tick
//!   that restarts an ordinary probe;
//! - a failure needs a ping at least `PROBE_S` earlier, with no live-socket frame since;
//! - a late tick fails the link only after an earlier late tick since its last frame (the
//!   #2920 bug failed it on the first).
//!
//! Every ping and lifecycle frame must go to the live socket, and going live itself must ask to
//! wake at the silence deadline and, on a hidden page, send `background`.
//!
//! A `CloseOnly` link never pings, never fails on a tick and sends no lifecycle frame.

use proptest::prelude::*;
use rune_core::machine::{Attempt, Seq};

use crate::link::{
    Link, LinkEffect, LinkEvent, LinkMachine, Liveness, PING_EVERY_S, PROBE_S, Probe, SILENCE_S,
    STALL_S,
};

/// When the link goes live.
const LIVE_AT: f64 = 0.2;

#[derive(Clone, Copy, Debug)]
enum Kind {
    Tick,
    /// A frame on the live socket.
    Heard,
    /// A frame on a socket that is not the live one.
    Stale,
    /// The page is hidden (`true`) or shown.
    Visibility(bool),
}

/// What one step did.
#[derive(Clone, Debug, PartialEq)]
struct Seen {
    /// Pings on the live socket.
    pings: usize,
    failed: bool,
    wake: Option<f64>,
    lifecycle: Option<bool>,
    /// Pings and lifecycle frames aimed at any other socket.
    stray: usize,
}

fn kind() -> impl Strategy<Value = Kind> {
    prop_oneof![
        5 => Just(Kind::Tick),
        2 => Just(Kind::Heard),
        1 => Just(Kind::Stale),
        1 => any::<bool>().prop_map(Kind::Visibility),
    ]
}

/// How far the clock moves before a step: a gap in tenths of a second (so times add exactly
/// enough for the comparisons), or `None` for exactly the wake time the link last asked for,
/// which is when a timer on schedule fires.
fn gap() -> impl Strategy<Value = Option<f64>> {
    prop_oneof![
        8 => (0u32..=400).prop_map(Some),
        2 => (300u32..=1200).prop_map(Some),
        3 => Just(None),
    ]
    .prop_map(|tenths| tenths.map(|t| f64::from(t) / 10.0))
}

/// The time of the next step: `gap` after `now`, or the last asked-for wake when it is later.
fn advance(now: f64, gap: Option<f64>, wake: Option<f64>) -> f64 {
    match gap {
        Some(gap) => now + gap,
        None => wake.map_or(now, |wake| wake.max(now)),
    }
}

/// The documented rules for a live `Heartbeat` link, stepped event by event until it fails.
struct Model {
    heard: f64,
    next_ping: f64,
    /// A waiting probe: its deadline, and whether a late tick started it.
    probe: Option<(f64, bool)>,
    hidden: bool,
    stepped: f64,
}

impl Model {
    fn step(&mut self, kind: Kind, now: f64) -> Seen {
        let previous = std::mem::replace(&mut self.stepped, now);
        let mut seen = Seen {
            pings: 0,
            failed: false,
            wake: None,
            lifecycle: None,
            stray: 0,
        };
        match kind {
            Kind::Heard => {
                self.heard = now;
                self.probe = None;
            }
            Kind::Stale => {}
            Kind::Visibility(hidden) => {
                if hidden != self.hidden {
                    self.hidden = hidden;
                    seen.lifecycle = Some(hidden);
                    if !hidden && self.probe.is_none() {
                        self.probe = Some((now + PROBE_S, false));
                        seen.pings = 1;
                        seen.wake = Some(now + PROBE_S);
                    }
                }
            }
            Kind::Tick => {
                if now - previous > STALL_S && !matches!(self.probe, Some((_, true))) {
                    self.probe = Some((now + PROBE_S, true));
                    seen.pings += 1;
                    self.next_ping = now + PING_EVERY_S;
                }
                match self.probe {
                    Some((deadline, _)) if now >= deadline => {
                        seen.failed = true;
                        return seen;
                    }
                    None if now - self.heard >= SILENCE_S => {
                        self.probe = Some((now + PROBE_S, false));
                        seen.pings += 1;
                    }
                    _ => {}
                }
                if now >= self.next_ping {
                    self.next_ping = now + PING_EVERY_S;
                    seen.pings += 1;
                }
                let due = self
                    .probe
                    .map_or(self.heard + SILENCE_S, |(deadline, _)| deadline);
                seen.wake = Some(due.min(self.next_ping));
            }
        }
        seen
    }
}

/// What the machine did on one step.
fn seen(effects: impl IntoIterator<Item = LinkEffect>, live: Attempt) -> Seen {
    let mut seen = Seen {
        pings: 0,
        failed: false,
        wake: None,
        lifecycle: None,
        stray: 0,
    };
    for effect in effects {
        match effect {
            LinkEffect::Ping(socket) if socket == live => seen.pings += 1,
            LinkEffect::Ping(_) => seen.stray += 1,
            LinkEffect::Down => seen.failed = true,
            LinkEffect::WakeAt(at) if !seen.failed => seen.wake = Some(at),
            LinkEffect::Lifecycle { socket, background } => {
                seen.stray += usize::from(socket != live);
                seen.lifecycle = Some(background);
            }
            _ => {}
        }
    }
    seen
}

/// A machine live at [`LIVE_AT`] on socket `.1`, hidden first when `hidden`.
/// Also what going live did.
fn live(liveness: Liveness, hidden: bool) -> (LinkMachine, Attempt, Seen) {
    let mut link = LinkMachine::new(7, liveness);
    if hidden {
        link.step(LinkEvent::Visibility { hidden: true }, 0.0);
    }
    link.step(LinkEvent::Start, 0.0);
    let socket = link.socket().expect("an opening socket");
    link.step(LinkEvent::Opened(socket), 0.1);
    let went_live = seen(link.step(LinkEvent::AuthOk(socket), LIVE_AT), socket);
    assert_eq!(link.live(), Some(socket));
    (link, socket, went_live)
}

/// The deadline of the probe the machine is waiting on, and whether a late tick started it.
fn waiting_probe(link: &LinkMachine) -> Option<(f64, bool)> {
    match link.state {
        Link::Live {
            probe: Probe::Waiting { deadline, stalled },
            ..
        } => Some((deadline, stalled)),
        _ => None,
    }
}

fn stale_socket(live: Attempt) -> Attempt {
    let mut seq = Seq::default();
    let mut other = seq.next();
    while other == live {
        other = seq.next();
    }
    other
}

fn event(kind: Kind, socket: Attempt, stale: Attempt) -> LinkEvent {
    match kind {
        Kind::Tick => LinkEvent::Tick,
        Kind::Heard => LinkEvent::Heard(socket),
        Kind::Stale => LinkEvent::Heard(stale),
        Kind::Visibility(hidden) => LinkEvent::Visibility { hidden },
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    #[test]
    fn a_live_link_fails_exactly_as_the_liveness_rules_say(
        hidden in any::<bool>(),
        steps in proptest::collection::vec((gap(), kind()), 0..40),
    ) {
        let (mut link, socket, went_live) = live(Liveness::Heartbeat, hidden);
        let stale = stale_socket(socket);
        // Going live asks to wake at the silence deadline (before the first keepalive), and on
        // a hidden page tells the host.
        let first = Seen {
            pings: 0,
            failed: false,
            wake: Some(LIVE_AT + SILENCE_S.min(PING_EVERY_S)),
            lifecycle: hidden.then_some(true),
            stray: 0,
        };
        prop_assert_eq!(&went_live, &first);
        let mut model = Model {
            heard: LIVE_AT,
            next_ping: LIVE_AT + PING_EVERY_S,
            probe: None,
            hidden,
            stepped: LIVE_AT,
        };
        let mut now = LIVE_AT;
        // For the model-free checks: the last live-socket frame, the steps since it that sent a
        // ping, and whether a late tick came after it.
        let mut last_frame = LIVE_AT;
        let mut pings_since_frame: Vec<f64> = Vec::new();
        let mut late_since_frame = false;
        let mut wake = went_live.wake;
        for (i, (gap, kind)) in steps.iter().enumerate() {
            let previous = now;
            now = advance(now, *gap, wake);
            let probe = waiting_probe(&link);
            let got = seen(link.step(event(*kind, socket, stale), now), socket);
            let want = model.step(*kind, now);
            prop_assert_eq!(&got, &want, "step {} ({:?} at {}) of {:?}", i, kind, now, steps);

            let late = matches!(kind, Kind::Tick) && now - previous > STALL_S;
            if let (Kind::Tick, Some((deadline, stalled))) = (kind, probe)
                && deadline <= now
                && (!late || stalled)
            {
                prop_assert!(
                    got.failed,
                    "the probe due at {} went unanswered and the link is still up at {}: {:?}",
                    deadline, now, steps
                );
            }
            if got.failed {
                prop_assert!(
                    pings_since_frame.iter().any(|&at| at + PROBE_S <= now),
                    "failed at {} with no ping {} s old since the frame at {}: {:?}",
                    now, PROBE_S, last_frame, steps
                );
                prop_assert!(
                    !late || late_since_frame,
                    "the first late tick since the frame at {} failed the link at {}: {:?}",
                    last_frame, now, steps
                );
                prop_assert_eq!(link.live(), None);
                break;
            }
            prop_assert_eq!(link.live(), Some(socket));
            if matches!(kind, Kind::Heard) {
                last_frame = now;
                pings_since_frame.clear();
                late_since_frame = false;
            }
            if got.pings > 0 {
                pings_since_frame.push(now);
            }
            if got.wake.is_some() {
                wake = got.wake;
            }
            late_since_frame |= late;
        }
    }

    #[test]
    fn a_close_only_link_never_pings_or_fails_on_a_tick(
        hidden in any::<bool>(),
        steps in proptest::collection::vec((gap(), kind()), 0..40),
    ) {
        let (mut link, socket, went_live) = live(Liveness::CloseOnly, hidden);
        let stale = stale_socket(socket);
        prop_assert_eq!(
            went_live,
            Seen { pings: 0, failed: false, wake: None, lifecycle: None, stray: 0 }
        );
        let mut now = LIVE_AT;
        for (gap, kind) in &steps {
            now = advance(now, *gap, None);
            let got = seen(link.step(event(*kind, socket, stale), now), socket);
            prop_assert_eq!(
                got,
                Seen { pings: 0, failed: false, wake: None, lifecycle: None, stray: 0 },
                "{:?} at {}: {:?}", kind, now, steps
            );
            prop_assert_eq!(link.live(), Some(socket));
        }
    }
}
