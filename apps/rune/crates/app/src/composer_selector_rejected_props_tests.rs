//! Property for saving the option values an agent refused (#3012, P1.3ar). A save reads the
//! agent's stored record, merges the waiting refusals into it and writes it back. Two fixes are
//! covered:
//! - 688173d9c (#2745): a failed read counted as an empty record, so the save replaced the
//!   stored refusals with the waiting ones;
//! - 44fee5a3a (#2818): a failed write dropped the refusals it carried.
//!
//! The test plays the host's store for two agents. Each case runs a random mix of:
//! - an agent refusing a value, or a set whose outcome is unknown;
//! - a panel read;
//! - the store answering any call on the wire: done, failed, or the link lost before or after
//!   it was done;
//! - a new link.
//!
//! After every step, for each agent:
//! - a write never drops a stored pair, adds one that was not refused, or repeats a value;
//! - at most one save call (its read or its write) is on the wire, and a failed read sends no
//!   write;
//! - every refusal is hidden at once, and nothing else is;
//! - a refusal starts a save unless one is on the wire, and a panel read retries a failed one;
//! - with no save call on the wire, an unsaved refusal means the last one failed.
//!
//! At the end, a new link and a store that works save every refusal.

use std::collections::BTreeSet;

use client::ws::{Command, Output};
use model::persistence::unwrap_stored;
use proptest::prelude::*;
use serde_json::{Value, json};
use troupe_protocol::ws::{WsError, WsRequestType};

use super::{TrySet, rejected_key};
use crate::State;
use crate::composer::Host;

const CONFIGS: [&str; 2] = ["agent-1", "agent-2"];
const OPTIONS: [&str; 2] = ["style", "tone"];
const VALUES: [&str; 3] = ["a", "b", "c"];

type Pairs = BTreeSet<(String, String)>;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Answer {
    Done,
    /// Refused or never reached: nothing is stored.
    Failed,
    /// Done, but the reply is lost with the link.
    ReplyLost,
    /// The link is lost before anything is stored.
    Closed,
}

#[derive(Clone, Debug)]
enum Step {
    /// The agent answers a set of `value`: refused, or with an unknown outcome when `false`.
    Set {
        config: usize,
        option: usize,
        value: usize,
        refused: bool,
    },
    Load(usize),
    Answer(prop::sample::Index, Answer),
    Reconnect,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    /// The panel's read.
    Load,
    /// The save's read.
    Read,
    Write,
}

#[derive(Clone, Debug)]
struct OnWire {
    call: u64,
    config: usize,
    kind: Kind,
    /// What a write carries.
    data: Value,
}

fn step() -> impl Strategy<Value = Step> {
    let answer = prop_oneof![4 => Just(Answer::Done), 2 => Just(Answer::Failed), 1 => Just(Answer::ReplyLost), 1 => Just(Answer::Closed)];
    prop_oneof![
        4 => (0..CONFIGS.len(), 0..OPTIONS.len(), 0..VALUES.len(), prop::bool::weighted(0.85))
            .prop_map(|(config, option, value, refused)| Step::Set { config, option, value, refused }),
        1 => (0..CONFIGS.len()).prop_map(Step::Load),
        6 => (any::<prop::sample::Index>(), answer).prop_map(|(i, a)| Step::Answer(i, a)),
        1 => Just(Step::Reconnect),
    ]
}

/// A stored record's pairs, checked for repeated values.
fn pairs(record: &Value) -> Result<Pairs, TestCaseError> {
    let mut out = Pairs::new();
    for (option, values) in record.as_object().into_iter().flatten() {
        for value in values
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
        {
            prop_assert!(
                out.insert((option.clone(), value.to_owned())),
                "{} repeats {}",
                option,
                value
            );
        }
    }
    Ok(out)
}

fn error(code: &str) -> WsError {
    WsError {
        code: code.into(),
        message: "no".into(),
        details: None,
    }
}

struct World {
    state: State,
    /// The host's stored record per agent; `None` until the first write.
    stored: [Option<Value>; 2],
    /// What was stored before the case.
    initial: [Pairs; 2],
    refused: [Pairs; 2],
    /// Pairs a panel read has shown this client.
    shown: [Pairs; 2],
    wire: Vec<OnWire>,
    /// Commands already read from `sent`.
    seen: usize,
    /// Whether each agent's last answered save call failed.
    failed: [bool; 2],
    sets: u64,
}

impl World {
    fn new(initial: [Option<Value>; 2]) -> Result<Self, TestCaseError> {
        let mut state = State::default();
        for (i, config) in CONFIGS.iter().enumerate() {
            state
                .session
                .composer
                .namespaces
                .insert(format!("chat-{i}"), format!("config:{config}"));
        }
        let seen = state.session.sync.sent.len();
        let of = |v: &Option<Value>| v.as_ref().map_or(Ok(Pairs::new()), pairs);
        Ok(Self {
            state,
            initial: [of(&initial[0])?, of(&initial[1])?],
            stored: initial,
            refused: Default::default(),
            shown: Default::default(),
            wire: Vec::new(),
            seen,
            failed: [false; 2],
            sets: 0,
        })
    }

    /// Take the store calls sent since the last look. With `load`, the first read is the panel's.
    fn collect(&mut self, load: bool) -> Vec<Kind> {
        let keys = CONFIGS.map(|c| self.state.device_key(&rejected_key(c)));
        let mut new = Vec::new();
        for command in &self.state.session.sync.sent[self.seen..] {
            let Command::Call {
                call,
                kind,
                payload,
                ..
            } = command
            else {
                continue;
            };
            let Some(config) = keys.iter().position(|k| payload["key"] == **k) else {
                continue;
            };
            let kind = match kind {
                WsRequestType::StoreRead if load && new.is_empty() => Kind::Load,
                WsRequestType::StoreRead => Kind::Read,
                WsRequestType::StoreWrite => Kind::Write,
                _ => continue,
            };
            new.push(kind);
            self.wire.push(OnWire {
                call: *call,
                config,
                kind,
                data: payload["value"].clone(),
            });
        }
        self.seen = self.state.session.sync.sent.len();
        new
    }

    fn answer(&mut self, at: usize, answer: Answer) -> Result<(), TestCaseError> {
        let OnWire {
            call,
            config,
            kind,
            data,
        } = self.wire.remove(at);
        let stored = &mut self.stored[config];
        if kind == Kind::Write && matches!(answer, Answer::Done | Answer::ReplyLost) {
            let before = stored.as_ref().map_or(Ok(Pairs::new()), pairs)?;
            let record = unwrap_stored(data);
            let after = pairs(&record)?;
            prop_assert!(
                after.is_superset(&before),
                "a write dropped stored pairs: {:?} to {:?}",
                before,
                after
            );
            let known: Pairs = self.initial[config]
                .union(&self.refused[config])
                .cloned()
                .collect();
            prop_assert!(
                after.is_subset(&known),
                "a write stored pairs nobody refused: {:?}",
                after
            );
            *stored = Some(record);
        }
        let result = match (answer, kind) {
            (Answer::Done, Kind::Write) => Ok(Some(json!({ "revision": 2 }))),
            (Answer::Done, _) => Ok(Some(match stored {
                Some(record) => {
                    json!({ "revision": 2, "value": { "_version": 1, "data": record } })
                }
                None => json!({ "revision": 0, "value": null }),
            })),
            (Answer::Failed, _) => Err(error("STORE_FAILED")),
            (Answer::ReplyLost | Answer::Closed, _) => Err(error("closed")),
        };
        if kind == Kind::Load && answer == Answer::Done {
            let seen = stored.as_ref().map_or(Ok(Pairs::new()), pairs)?;
            self.shown[config].extend(seen);
        }
        if kind != Kind::Load {
            self.failed[config] = answer != Answer::Done;
        }
        self.state.apply(Output::Reply { call, result });
        let new = self.collect(false);
        let want: &[Kind] = match (kind, answer) {
            (Kind::Read, Answer::Done) => &[Kind::Write],
            // A write that landed is followed by a read only when more refusals wait.
            (Kind::Write, Answer::Done) if new == [Kind::Read] => &[Kind::Read],
            _ => &[],
        };
        prop_assert_eq!(&new[..], want, "after {:?} answered {:?}", kind, answer);
        Ok(())
    }

    fn step(&mut self, step: &Step) -> Result<(), TestCaseError> {
        match step {
            Step::Set {
                config,
                option,
                value,
                refused,
            } => {
                self.sets += 1;
                let call = 1_000_000 + self.sets;
                let pair = (OPTIONS[*option].to_owned(), VALUES[*value].to_owned());
                let set = TrySet {
                    config_id: CONFIGS[*config].to_owned(),
                    option_id: pair.0.clone(),
                    value: pair.1.clone(),
                };
                self.state
                    .session
                    .composer
                    .selector
                    .rejected
                    .sets
                    .insert(call, set);
                let idle = !self.saving(*config);
                let code = if *refused { "INVALID_PARAMS" } else { "closed" };
                self.state.selector_set_settled(call, &Err(error(code)));
                let new = self.collect(false);
                if *refused {
                    self.refused[*config].insert(pair);
                }
                // A refusal starts a save unless one is on the wire; an unknown outcome never does.
                let want: &[Kind] = if *refused && idle { &[Kind::Read] } else { &[] };
                prop_assert_eq!(
                    &new[..],
                    want,
                    "after a set, refused: {}, idle: {}",
                    refused,
                    idle
                );
            }
            Step::Load(config) => {
                // The panel tries a save that failed again, unless one is on the wire.
                let retry = self.failed[*config] && !self.saving(*config);
                self.state
                    .load_rejected(&Host::Chat(format!("chat-{config}")));
                let want: &[Kind] = if retry {
                    &[Kind::Load, Kind::Read]
                } else {
                    &[Kind::Load]
                };
                prop_assert_eq!(
                    &self.collect(true)[..],
                    want,
                    "after a panel read, retry: {}",
                    retry
                );
            }
            Step::Answer(..) if self.wire.is_empty() => {}
            Step::Answer(at, answer) => self.answer(at.index(self.wire.len()), *answer)?,
            Step::Reconnect => {
                self.state.selector_reconnected();
                self.collect(false);
            }
        }
        self.check()
    }

    /// Whether a save call of agent `config` is on the wire.
    fn saving(&self, config: usize) -> bool {
        self.wire
            .iter()
            .any(|c| c.config == config && c.kind != Kind::Load)
    }

    fn check(&self) -> Result<(), TestCaseError> {
        for (i, config) in CONFIGS.iter().enumerate() {
            let saving = self
                .wire
                .iter()
                .filter(|c| c.config == i && c.kind != Kind::Load)
                .count();
            prop_assert!(
                saving <= 1,
                "{} save calls on the wire for {}",
                saving,
                config
            );
            let hidden = self
                .state
                .session
                .composer
                .selector
                .rejected
                .of(Some(config));
            let want: Pairs = self.refused[i].union(&self.shown[i]).cloned().collect();
            prop_assert_eq!(hidden, want, "the values hidden for {}", config);
            if saving == 0 && !self.failed[i] {
                self.saved(i)?;
            }
        }
        Ok(())
    }

    /// Every refusal of agent `i` is stored.
    fn saved(&self, i: usize) -> Result<(), TestCaseError> {
        let stored = self.stored[i].as_ref().map_or(Ok(Pairs::new()), pairs)?;
        prop_assert!(
            stored.is_superset(&self.refused[i]),
            "unsaved for {}: {:?} of {:?}",
            CONFIGS[i],
            stored,
            self.refused[i]
        );
        Ok(())
    }
}

/// A record stored before the case: absent, or some refused values.
fn initial() -> impl Strategy<Value = Option<Value>> {
    let values = || proptest::sample::subsequence(VALUES.to_vec(), 0..=VALUES.len());
    prop_oneof![
        1 => Just(None),
        3 => (values(), values()).prop_map(|(style, mode)| Some(json!({ "style": style, "mode": mode }))),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn refusals_survive_failed_saves_and_never_replace_the_stored_record(
        stored in [initial(), initial()],
        steps in proptest::collection::vec(step(), 0..40),
    ) {
        let mut world = World::new(stored)?;
        for step in &steps {
            world.step(step)?;
        }
        // A new link and a store that works: everything lands within a few calls.
        world.step(&Step::Reconnect)?;
        // Each agent needs at most the save on the wire and one more, two calls each.
        let mut left = world.wire.len() + 4 * CONFIGS.len();
        while !world.wire.is_empty() {
            prop_assert!(left > 0, "the saves never settle");
            left -= 1;
            world.answer(0, Answer::Done)?;
            world.check()?;
        }
        // A save that failed just before the new link was tried again above.
        world.step(&Step::Reconnect)?;
        prop_assert!(world.wire.is_empty(), "a save is still owed: {:?}", world.wire);
        world.saved(0)?;
        world.saved(1)?;
    }
}
