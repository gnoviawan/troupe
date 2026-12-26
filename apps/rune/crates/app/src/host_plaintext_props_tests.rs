//! Model-based property for the relay plaintext gate (#3012, P1.3aq), from 226b8e55e (#2761):
//! after an owner turned E2EE-only off, signed in to Troupe Connect again or revoked a device,
//! Rune's relay route stayed stuck. The edge's `E2EE_ONLY` refusal never lapsed. A 401 probe
//! read as "admission unknown". A probe back-off taken under an old Connect session outlived
//! it. The gate now lets the refusal lapse after 30 s, answers `UNAUTHORIZED` during a back-off
//! that followed a 401, and lifts the back-off when the Connect session changes.
//!
//! Each case runs random steps on a fresh gate. The clock moves in milliseconds, and sometimes
//! lands exactly on the next pending deadline or 1 ms before it. A retry step (the clock to the
//! next deadline, a request, its probe answering, mostly inconclusively) chains probe back-offs,
//! and a stretch of up to eight inconclusive retries reaches their cap. Another step has the relay
//! refuse on a route reply while a probe is out, which may answer after the refusal lapsed.
//! The steps are:
//! - requests, some of them bare health probes;
//! - answers to the current probe and to a superseded one;
//! - any route reply;
//! - verdicts set directly or from the fleet list;
//! - Connect session changes.
//!
//! The answers are 2xx, `E2EE_ONLY`, 401, 503 and no reply. At every step, the gate must match
//! a model of the documented rules in the admit decision (send, refuse with which code, or hold
//! and whether to probe), what it hands back, its verdict and its probe generation. The model
//! writes the TTLs (30 s) and the probe back-off (2 s doubling to 60 s) as literals.
//!
//! One consequence is also checked on the output alone: no workspace request is sent while an
//! `E2EE_ONLY` refusal from the relay stands, that is within 30 s of it with nothing since that
//! allowed the route. A route set `Allowed` is no relay, so such a refusal there comes from a
//! relay that the link left, and changes nothing.

use client::http::{HttpError, HttpRequest};
use proptest::prelude::*;
use serde_json::{Value, json};

use super::{Admit, Held, PlaintextGate, PlaintextHttp};
use crate::host::Fetch;

const TTL_MS: f64 = 30_000.0;
const BACKOFF_MIN_MS: f64 = 2_000.0;
const BACKOFF_MAX_MS: f64 = 60_000.0;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Answer {
    Ok,
    E2eeOnly,
    Unauthorized,
    Offline,
    NoReply,
}

#[derive(Clone, Copy, Debug)]
enum Step {
    /// A workspace request, or a bare health probe when `true`.
    Admit(bool),
    /// The current probe answers.
    Settle(Answer),
    /// A superseded probe answers.
    Stale(Answer),
    /// Any reply on the route.
    Learn(Answer),
    Set(PlaintextHttp),
    Fleet(PlaintextHttp),
    SessionChanged,
}

fn answer() -> impl Strategy<Value = Answer> {
    prop_oneof![
        Just(Answer::Ok),
        Just(Answer::E2eeOnly),
        Just(Answer::Unauthorized),
        Just(Answer::Offline),
        Just(Answer::NoReply),
    ]
}

fn verdict() -> impl Strategy<Value = PlaintextHttp> {
    prop_oneof![
        Just(PlaintextHttp::Allowed),
        Just(PlaintextHttp::Refused),
        Just(PlaintextHttp::Unknown),
    ]
}

fn step() -> impl Strategy<Value = Step> {
    prop_oneof![
        6 => prop_oneof![5 => Just(false), 1 => Just(true)].prop_map(Step::Admit),
        3 => answer().prop_map(Step::Settle),
        1 => answer().prop_map(Step::Stale),
        2 => answer().prop_map(Step::Learn),
        1 => verdict().prop_map(Step::Set),
        2 => verdict().prop_map(Step::Fleet),
        1 => Just(Step::SessionChanged),
    ]
}

/// How far the clock moves before a step.
#[derive(Clone, Copy, Debug)]
enum Gap {
    Ms(u32),
    /// Exactly to the next pending deadline.
    At,
    /// To 1 ms before the next pending deadline.
    Before,
}

fn gap() -> impl Strategy<Value = Gap> {
    prop_oneof![
        5 => (0u32..=40_000).prop_map(Gap::Ms),
        2 => Just(Gap::At),
        2 => Just(Gap::Before),
    ]
}

/// A probe's answer when a request is retried: mostly inconclusive, so back-offs chain up to
/// their cap.
fn retry_answer() -> impl Strategy<Value = Answer> {
    prop_oneof![
        3 => Just(Answer::NoReply),
        2 => Just(Answer::Offline),
        2 => Just(Answer::Unauthorized),
        1 => Just(Answer::Ok),
        1 => Just(Answer::E2eeOnly),
    ]
}

/// The run: random steps, where a retry is the clock moving to the next deadline, a request,
/// and its probe answering.
fn run_steps() -> impl Strategy<Value = Vec<(Gap, Step)>> {
    // A probe this slow answers when the refusal has just lapsed, or later.
    let slow = prop_oneof![2 => Just(None), 1 => (30_000u32..=35_000).prop_map(Some)];
    let one = prop_oneof![
        3 => (gap(), step()).prop_map(|s| vec![s]),
        1 => retry_answer().prop_map(|answer| {
            vec![(Gap::At, Step::Admit(false)), (Gap::Ms(0), Step::Settle(answer))]
        }),
        // A route reply that refuses while a probe is out, then the probe's own answer (sometimes
        // after the refusal has lapsed), a fleet list and a request.
        1 => (0u32..=2_000, slow, answer(), verdict()).prop_map(|(ms, slow, answer, fleet)| {
            vec![
                (Gap::At, Step::Admit(false)),
                (Gap::Ms(ms), Step::Learn(Answer::E2eeOnly)),
                (Gap::Ms(slow.unwrap_or(ms)), Step::Settle(answer)),
                (Gap::Ms(ms), Step::Fleet(fleet)),
                (Gap::Ms(ms), Step::Admit(false)),
            ]
        }),
        // A stretch of inconclusive probes, long enough to reach the back-off's cap.
        1 => proptest::collection::vec(
            prop_oneof![Just(Answer::NoReply), Just(Answer::Offline), Just(Answer::Unauthorized)],
            2..9,
        )
        .prop_map(|answers| {
            answers
                .into_iter()
                .flat_map(|answer| {
                    [(Gap::At, Step::Admit(false)), (Gap::Ms(0), Step::Settle(answer))]
                })
                .collect()
        }),
    ];
    proptest::collection::vec(one, 0..30).prop_map(|runs| runs.concat())
}

fn result(answer: Answer) -> Result<Value, HttpError> {
    let refused = |status: u16, code: &str| {
        Err(HttpError::Refused {
            status,
            code: code.to_owned(),
            message: String::new(),
        })
    };
    match answer {
        Answer::Ok => Ok(json!({ "status": "ok" })),
        Answer::E2eeOnly => refused(403, "E2EE_ONLY"),
        Answer::Unauthorized => refused(401, "UNAUTHORIZED"),
        Answer::Offline => refused(503, "HOST_OFFLINE"),
        Answer::NoReply => Err(HttpError::Network("connection refused".to_owned())),
    }
}

fn request(id: usize, health: bool) -> Held {
    if health {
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

/// What one step did.
#[derive(Clone, Debug, PartialEq)]
enum Did {
    Send,
    Refuse(String),
    Hold {
        probe: bool,
    },
    /// Requests handed back (a settle, a set, or a fleet update that changed something).
    Released(Vec<String>),
    /// A fleet update that changed nothing.
    Unchanged,
    Nothing,
}

/// The documented rules.
struct Model {
    verdict: PlaintextHttp,
    is_direct: bool,
    held: Vec<String>,
    probing: bool,
    allowed_until: Option<f64>,
    backoff_until: Option<f64>,
    backoff_delay: f64,
    refused_by_edge: bool,
    refused_until: Option<f64>,
    backoff_unauthorized: bool,
    generation: u64,
}

impl Model {
    fn new() -> Self {
        Self {
            verdict: PlaintextHttp::Allowed,
            is_direct: false,
            held: Vec::new(),
            probing: false,
            allowed_until: None,
            backoff_until: None,
            backoff_delay: 0.0,
            refused_by_edge: false,
            refused_until: None,
            backoff_unauthorized: false,
            generation: 0,
        }
    }

    /// The earliest pending deadline at or after `now`.
    fn next_deadline(&self, now: f64) -> Option<f64> {
        [self.allowed_until, self.backoff_until, self.refused_until]
            .into_iter()
            .flatten()
            .filter(|at| *at >= now)
            .min_by(f64::total_cmp)
    }

    fn clear_backoff(&mut self) {
        self.backoff_until = None;
        self.backoff_delay = 0.0;
        self.backoff_unauthorized = false;
    }

    fn set(&mut self, verdict: PlaintextHttp) -> Vec<String> {
        self.verdict = verdict;
        self.is_direct = verdict == PlaintextHttp::Allowed;
        self.refused_by_edge = false;
        self.refused_until = None;
        self.allowed_until = None;
        self.generation += 1;
        self.probing = false;
        self.clear_backoff();
        std::mem::take(&mut self.held)
    }

    fn learn(&mut self, answer: Answer, now: f64) {
        if answer == Answer::E2eeOnly && !self.is_direct {
            self.verdict = PlaintextHttp::Refused;
            self.refused_by_edge = true;
            self.refused_until = Some(now + TTL_MS);
            self.allowed_until = None;
        }
    }

    fn settle(&mut self, answer: Answer, now: f64) -> Vec<String> {
        self.probing = false;
        self.allowed_until = None;
        match answer {
            Answer::Ok | Answer::E2eeOnly => {
                let refused = answer == Answer::E2eeOnly;
                self.verdict = if refused {
                    PlaintextHttp::Refused
                } else {
                    PlaintextHttp::Allowed
                };
                self.refused_by_edge = refused;
                self.refused_until = refused.then_some(now + TTL_MS);
                self.clear_backoff();
                if !refused {
                    self.allowed_until = Some(now + TTL_MS);
                }
            }
            _ => {
                if !(self.refused_by_edge && self.refused_until.is_some_and(|until| now < until)) {
                    self.verdict = PlaintextHttp::Unknown;
                }
                self.backoff_delay = if self.backoff_delay > 0.0 {
                    (self.backoff_delay * 2.0).min(BACKOFF_MAX_MS)
                } else {
                    BACKOFF_MIN_MS
                };
                self.backoff_until = Some(now + self.backoff_delay);
                self.backoff_unauthorized = answer == Answer::Unauthorized;
            }
        }
        std::mem::take(&mut self.held)
    }

    fn step(&mut self, step: Step, id: &str, now: f64) -> Did {
        match step {
            Step::Admit(true) => Did::Send,
            Step::Admit(false) => {
                if self.verdict == PlaintextHttp::Allowed
                    && self.allowed_until.is_some_and(|until| now >= until)
                {
                    self.verdict = PlaintextHttp::Unknown;
                    self.allowed_until = None;
                }
                if self.verdict == PlaintextHttp::Refused
                    && self.refused_by_edge
                    && self.refused_until.is_some_and(|until| now >= until)
                {
                    self.verdict = PlaintextHttp::Unknown;
                    self.refused_by_edge = false;
                    self.refused_until = None;
                }
                match self.verdict {
                    PlaintextHttp::Allowed => Did::Send,
                    PlaintextHttp::Refused => Did::Refuse("E2EE_ONLY".to_owned()),
                    PlaintextHttp::Unknown
                        if !self.probing && self.backoff_until.is_some_and(|until| now < until) =>
                    {
                        Did::Refuse(
                            if self.backoff_unauthorized {
                                "UNAUTHORIZED"
                            } else {
                                "RELAY_ADMISSION_UNKNOWN"
                            }
                            .to_owned(),
                        )
                    }
                    PlaintextHttp::Unknown => {
                        self.held.push(id.to_owned());
                        let probe = !self.probing;
                        if probe {
                            self.generation += 1;
                        }
                        self.probing = true;
                        Did::Hold { probe }
                    }
                }
            }
            Step::Settle(answer) if self.probing => Did::Released(self.settle(answer, now)),
            Step::Settle(answer) | Step::Stale(answer) => {
                self.learn(answer, now);
                Did::Released(Vec::new())
            }
            Step::Learn(answer) => {
                self.learn(answer, now);
                Did::Nothing
            }
            Step::Set(verdict) => Did::Released(self.set(verdict)),
            Step::Fleet(verdict) => {
                let unchanged = verdict == self.verdict
                    || (self.verdict == PlaintextHttp::Refused && self.refused_by_edge)
                    || (verdict != PlaintextHttp::Refused
                        && self.verdict == PlaintextHttp::Allowed);
                if unchanged {
                    Did::Unchanged
                } else {
                    Did::Released(self.set(verdict))
                }
            }
            Step::SessionChanged => {
                self.clear_backoff();
                Did::Nothing
            }
        }
    }
}

/// Run `step` on the gate.
fn run(gate: &mut PlaintextGate, step: Step, i: usize, now: f64) -> Did {
    match step {
        Step::Admit(health) => match gate.admit_at(request(i, health), now) {
            Admit::Send(_) => Did::Send,
            Admit::Refuse(_, HttpError::Refused { code, .. }) => Did::Refuse(code),
            Admit::Refuse(_, other) => Did::Refuse(format!("{other:?}")),
            Admit::Hold { probe } => Did::Hold { probe },
        },
        Step::Settle(answer) => {
            let generation = gate.probe_generation();
            Did::Released(
                gate.settle_probe_at(generation, &result(answer), now)
                    .iter()
                    .map(id_of)
                    .collect(),
            )
        }
        Step::Stale(answer) => {
            let generation = gate.probe_generation().wrapping_sub(1);
            Did::Released(
                gate.settle_probe_at(generation, &result(answer), now)
                    .iter()
                    .map(id_of)
                    .collect(),
            )
        }
        Step::Learn(answer) => {
            gate.learn_at(&result(answer), now);
            Did::Nothing
        }
        Step::Set(verdict) => Did::Released(gate.set(verdict).iter().map(id_of).collect()),
        Step::Fleet(verdict) => match gate.fleet_update(verdict) {
            Some(held) => Did::Released(held.iter().map(id_of).collect()),
            None => Did::Unchanged,
        },
        Step::SessionChanged => {
            gate.connect_session_changed();
            Did::Nothing
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    #[test]
    fn the_gate_admits_refuses_and_probes_as_the_rules_say(
        steps in run_steps(),
    ) {
        let mut gate = PlaintextGate::default();
        let mut model = Model::new();
        let mut now = 0.0;
        // For the model-free check: when the relay last refused plaintext, while it stands.
        let mut refused_at: Option<f64> = None;
        for (i, (gap, step)) in steps.iter().enumerate() {
            now = match gap {
                Gap::Ms(ms) => now + f64::from(*ms),
                Gap::At => model.next_deadline(now).unwrap_or(now),
                Gap::Before => model.next_deadline(now + 1.0).map_or(now, |at| at - 1.0),
            };
            let id = id_of(&request(i, matches!(step, Step::Admit(true))));
            let did = run(&mut gate, *step, i, now);
            let want = model.step(*step, &id, now);
            let at = format!("step {i} ({step:?} at {now}) of {steps:?}");
            prop_assert_eq!(&did, &want, "{}", at);
            prop_assert_eq!(gate.verdict(), model.verdict, "{}", at);
            prop_assert_eq!(gate.probe_generation(), model.generation, "{}", at);

            if matches!(step, Step::Admit(false)) && did == Did::Send {
                prop_assert!(
                    refused_at.is_none_or(|at| at + TTL_MS <= now),
                    "a workspace request went out under the relay's refusal from {:?}: {}",
                    refused_at, at
                );
            }
            match step {
                Step::Learn(Answer::E2eeOnly)
                | Step::Stale(Answer::E2eeOnly)
                | Step::Settle(Answer::E2eeOnly)
                    if !model.is_direct =>
                {
                    refused_at = Some(now);
                }
                Step::Settle(Answer::Ok) if gate.verdict() == PlaintextHttp::Allowed => {
                    refused_at = None;
                }
                Step::Set(_) => refused_at = None,
                _ => {}
            }
        }
    }
}

/// A refusal the relay just gave must outlast an inconclusive answer to an older probe, and
/// the fleet list must not lift it (#3417).
#[test]
fn an_inconclusive_probe_keeps_a_fresh_relay_refusal() {
    let mut gate = PlaintextGate::default();
    gate.set(PlaintextHttp::Unknown);
    assert!(matches!(
        gate.admit_at(request(0, false), 0.0),
        Admit::Hold { probe: true }
    ));
    // Another reply on the route carries the refusal while the probe is out.
    gate.learn_at(&result(Answer::E2eeOnly), 0.0);
    let generation = gate.probe_generation();
    gate.settle_probe_at(generation, &result(Answer::Offline), 1.0);
    gate.fleet_update(PlaintextHttp::Allowed);
    match gate.admit_at(request(1, false), 2.0) {
        Admit::Refuse(_, HttpError::Refused { code, .. }) => assert_eq!(code, "E2EE_ONLY"),
        other => panic!("the relay's refusal did not stand: {other:?}"),
    }
}
