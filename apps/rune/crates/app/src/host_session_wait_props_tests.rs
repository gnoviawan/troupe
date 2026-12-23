//! Model-based property for holding workspace HTTP until `/ws` signs the device in (#3012,
//! P1.3ap), from a6ce3b203 (#2991): on open from Troupe Connect the device enrolls over `/ws`.
//! Requests sent before that sign-in carried no session, so the host refused them and panels
//! loaded empty. Now `SessionWait` holds them until the link is live. It lets them go if the
//! link stops trying, or once [`HOLD_LIMIT_S`] has passed since the hold's clock started.
//!
//! Each case runs a random sequence of requests (some of them bare health probes), `due`
//! queries and link outputs on a waiting `SessionWait`, and sometimes on one that isn't waiting.
//! The outputs are connecting, reconnecting, live, halted, host offline, stopped and non-status
//! outputs. Times step in tenths of a second, sometimes landing exactly on the deadline `due`
//! returned. At every step, what goes out, what `due` returns and whether it still waits must
//! match a model of the rules in the module docs. Two consequences are also checked on the
//! output alone:
//! - every request goes exactly once, in the order it was held, and nothing is left held after
//!   a final `Live`;
//! - a held request goes only on a `follow` that saw the link sign in or stop, or that came
//!   [`HOLD_LIMIT_S`] or more after the clock started.

use client::http::HttpRequest;
use client::link::Status;
use client::ws::Output;
use proptest::prelude::*;

use super::{HOLD_LIMIT_S, SessionWait};
use crate::host::Fetch;
use crate::host_plaintext::Held;

#[derive(Clone, Debug)]
enum Step {
    /// A workspace request, or a bare health probe when `true`.
    Hold(bool),
    Due,
    /// The link's outputs since the last step.
    Follow(Vec<Out>),
}

#[derive(Clone, Copy, Debug)]
enum Out {
    Connecting,
    Reconnecting,
    Live,
    Halted,
    HostOffline,
    Stopped,
    /// An output that is not a status.
    Other,
}

fn out() -> impl Strategy<Value = Out> {
    prop_oneof![
        3 => Just(Out::Connecting),
        3 => Just(Out::Reconnecting),
        1 => Just(Out::Live),
        1 => Just(Out::Halted),
        1 => Just(Out::HostOffline),
        1 => Just(Out::Stopped),
        3 => Just(Out::Other),
    ]
}

fn step() -> impl Strategy<Value = Step> {
    prop_oneof![
        4 => prop_oneof![5 => Just(false), 1 => Just(true)].prop_map(Step::Hold),
        2 => Just(Step::Due),
        4 => proptest::collection::vec(out(), 0..3).prop_map(Step::Follow),
    ]
}

/// How far the clock moves before a step: tenths of a second, or `None` for exactly the last
/// deadline `due` returned (when that is later).
fn gap() -> impl Strategy<Value = Option<u32>> {
    prop_oneof![4 => (0u32..=60).prop_map(Some), 1 => Just(None)]
}

fn output(out: Out) -> Output {
    Output::Status(match out {
        Out::Connecting => Status::Connecting,
        Out::Reconnecting => Status::Reconnecting {
            tries: 1,
            delay_s: 0.5,
        },
        Out::Live => Status::Live,
        Out::Halted => Status::Halted {
            code: "BAD".into(),
            message: "no".into(),
        },
        Out::HostOffline => Status::HostOffline,
        Out::Stopped => Status::Stopped,
        Out::Other => {
            return Output::Degraded {
                session_id: "s1".into(),
            };
        }
    })
}

fn held(id: usize, health: bool) -> Held {
    if health {
        // Only the exact path is a bare health probe, so probes share one id.
        Held::Request(HttpRequest::get("/health"), Fetch::HostHealth)
    } else {
        Held::Media(format!("/r{id}"))
    }
}

fn id_of(held: &Held) -> String {
    match held {
        Held::Request(request, _) | Held::Stream(request, _) => request.path.clone(),
        Held::Media(path) | Held::WebImage(path) => path.clone(),
    }
}

/// Whether the link signed in or stopped trying.
fn signs_in_or_stops(out: Out) -> bool {
    !matches!(out, Out::Connecting | Out::Reconnecting | Out::Other)
}

/// The health probes in `ids` when `health`, else the workspace requests, in order.
fn probes(ids: &[String], health: bool) -> Vec<String> {
    ids.iter()
        .filter(|id| id.starts_with("/health") == health)
        .cloned()
        .collect()
}

/// The documented rules.
#[derive(Default)]
struct Model {
    waiting: bool,
    held: Vec<String>,
    since: Option<f64>,
}

impl Model {
    fn start_clock(&mut self, now: f64) {
        if self.waiting && self.since.is_none() && !self.held.is_empty() {
            self.since = Some(now);
        }
    }

    fn release(&mut self) -> Vec<String> {
        self.waiting = false;
        self.since = None;
        std::mem::take(&mut self.held)
    }

    /// What goes out now, and what `due` returned (for a `Due` step).
    fn step(
        &mut self,
        step: &Step,
        id: &str,
        health: bool,
        now: f64,
    ) -> (Vec<String>, Option<f64>) {
        match step {
            Step::Hold(_) if !self.waiting || health => (vec![id.to_owned()], None),
            Step::Hold(_) => {
                self.held.push(id.to_owned());
                (Vec::new(), None)
            }
            Step::Due => {
                self.start_clock(now);
                (Vec::new(), self.since.map(|since| since + HOLD_LIMIT_S))
            }
            Step::Follow(outs) => {
                if !self.waiting {
                    return (Vec::new(), None);
                }
                self.start_clock(now);
                let settled = outs.iter().any(|out| signs_in_or_stops(*out));
                if settled || self.since.is_some_and(|since| since + HOLD_LIMIT_S <= now) {
                    return (self.release(), None);
                }
                (Vec::new(), None)
            }
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    #[test]
    fn held_requests_go_once_in_order_when_the_rules_say(
        waiting in prop_oneof![5 => Just(true), 1 => Just(false)],
        steps in proptest::collection::vec((gap(), step()), 0..30),
    ) {
        let mut wait = SessionWait { waiting, ..SessionWait::default() };
        let mut model = Model { waiting, ..Model::default() };
        let mut now = 0.0;
        let mut deadline: Option<f64> = None;
        let mut sent: Vec<String> = Vec::new();
        let mut asked: Vec<String> = Vec::new();
        for (i, (gap, step)) in steps.iter().enumerate() {
            now = match gap {
                Some(tenths) => now + f64::from(*tenths) / 10.0,
                None => deadline.map_or(now, |d: f64| d.max(now)),
            };
            let health = matches!(step, Step::Hold(true));
            let id = id_of(&held(i, health));
            let since = wait.since;
            let (got, due): (Vec<String>, Option<f64>) = match step {
                Step::Hold(health) => {
                    asked.push(id.clone());
                    let back = wait.hold(held(i, *health));
                    (back.iter().map(id_of).collect(), None)
                }
                Step::Due => (Vec::new(), wait.due(now)),
                Step::Follow(outs) => {
                    let outputs: Vec<Output> = outs.iter().copied().map(output).collect();
                    (wait.follow(&outputs, now).iter().map(id_of).collect(), None)
                }
            };
            let want = model.step(step, &id, health, now);
            let at = format!("step {i} ({step:?} at {now}) of {steps:?}");
            prop_assert_eq!(&(got.clone(), due), &want, "{}", at);
            prop_assert_eq!(wait.waiting, model.waiting, "{}", at);
            if due.is_some() {
                deadline = due;
            }

            // Model-free: a held request goes only when the link signed in or stopped, or the
            // hold has run its limit.
            if let Step::Follow(outs) = step
                && !got.is_empty()
            {
                let settled = outs.iter().any(|o| signs_in_or_stops(*o));
                let clock = since.or(Some(now));
                let timed_out = clock.is_some_and(|since| since + HOLD_LIMIT_S <= now);
                prop_assert!(settled || timed_out, "released early: {}", at);
            }
            sent.extend(got);
        }
        // A final sign-in lets everything still held go: every request went once, in order.
        sent.extend(wait.follow(&[Output::Status(Status::Live)], now).iter().map(id_of));
        prop_assert_eq!(probes(&sent, false), probes(&asked, false), "{:?}", steps);
        prop_assert_eq!(probes(&sent, true), probes(&asked, true), "{:?}", steps);
    }
}
