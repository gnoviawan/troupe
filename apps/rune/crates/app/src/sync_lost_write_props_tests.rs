//! Settings changed while replies get lost and links are replaced, against a host that merges
//! each field as `store/lww.rs` does: it keeps a field newer than the revision a write names.

use std::collections::{BTreeMap, VecDeque};

use client::link::Status;
use client::ws::{Command, Output};
use proptest::prelude::*;
use proptest::test_runner::TestCaseError;
use serde_json::{Map, Value, json};
use troupe_protocol::ws::{WsError, WsRequestType};

use crate::State;
use crate::host::Host;

const FIELDS: [&str; 2] = ["editorAutoSaveDelayMs", "terminalFontSize"];
/// Only the other device changes this one.
const THEIRS: &str = "acpTurnTimeoutSecs";
const KEY: &str = "shared/lww/settings/app";

#[derive(Clone, Debug)]
enum Step {
    Change(usize),
    OtherDevice,
    /// The host carries out and answers the oldest call.
    Answer,
    /// The replies on the wire are lost, after this many of the calls were carried out: the
    /// socket drops, or the link is replaced as well.
    Lose { carried_out: usize, replaced: bool },
}

fn step() -> impl Strategy<Value = Step> {
    prop_oneof![
        5 => (0..FIELDS.len()).prop_map(Step::Change),
        1 => Just(Step::OtherDevice),
        4 => Just(Step::Answer),
        2 => (0..3usize, any::<bool>()).prop_map(|(carried_out, replaced)| Step::Lose { carried_out, replaced }),
    ]
}

struct Call {
    id: u64,
    /// The value and base revision of a write.
    write: Option<(Value, u64)>,
}

struct World {
    s: State,
    host: Map<String, Value>,
    fields: BTreeMap<String, u64>,
    revision: u64,
    wire: VecDeque<Call>,
    seen: usize,
    next: u64,
    /// The newest value the user gave each field.
    expected: BTreeMap<&'static str, Value>,
    theirs: Value,
}

impl World {
    fn new() -> Result<World, TestCaseError> {
        let host = model::settings::defaults();
        let fields = host.keys().map(|field| (field.clone(), 1)).collect();
        let theirs = host[THEIRS].clone();
        let mut s = State::default();
        s.session.host = Some(Host::quiet());
        s.begin();
        let mut world = World { s, host, fields, revision: 1, wire: VecDeque::new(), seen: 0, next: 15, expected: BTreeMap::new(), theirs };
        world.collect();
        world.settle()?;
        Ok(world)
    }

    fn collect(&mut self) {
        for command in &self.s.session.sync.sent[self.seen..] {
            let Command::Call { call, kind, payload, .. } = command else { continue };
            if payload["key"] != KEY {
                continue;
            }
            let write = (*kind == WsRequestType::StoreWrite)
                .then(|| (model::persistence::unwrap_stored(payload["value"].clone()), payload["baseRevision"].as_u64().expect("a base")));
            self.wire.push_back(Call { id: *call, write });
        }
        self.seen = self.s.session.sync.sent.len();
    }

    /// `lww::merge`: returns whether the host kept something else.
    fn write(&mut self, value: &Value, base: u64) -> bool {
        let next = self.revision + 1;
        let mut kept = false;
        for (field, value) in value.as_object().expect("a record") {
            if self.host.get(field) == Some(value) {
                continue;
            }
            if self.fields.get(field).is_some_and(|revision| *revision > base) {
                kept = true;
                continue;
            }
            self.host.insert(field.clone(), value.clone());
            self.fields.insert(field.clone(), next);
            self.revision = next;
        }
        kept
    }

    fn carry_out(&mut self, call: &Call) -> Value {
        let merged = call.write.as_ref().is_some_and(|(value, base)| self.write(value, *base));
        let value = model::persistence::stored(Value::Object(self.host.clone()));
        json!({ "revision": self.revision, "value": value, "merged": merged })
    }

    fn answer(&mut self) {
        if let Some(call) = self.wire.pop_front() {
            let reply = self.carry_out(&call);
            self.s.apply(Output::Reply { call: call.id, result: Ok(Some(reply)) });
            self.collect();
        }
    }

    fn settle(&mut self) -> Result<(), TestCaseError> {
        for _ in 0..30 {
            if self.wire.is_empty() {
                return Ok(());
            }
            self.answer();
        }
        Err(TestCaseError::fail("it never comes to rest"))
    }

    fn step(&mut self, step: &Step) {
        match step {
            Step::Change(field) => {
                self.next += 1;
                // Both fields take these: a delay in ms and a font size.
                let value = json!(if *field == 0 { 1000 + self.next } else { 8 + self.next % 20 });
                self.s.set_setting(FIELDS[*field], value.clone());
                self.expected.insert(FIELDS[*field], value);
                self.collect();
            }
            Step::OtherDevice => {
                self.next += 1;
                self.theirs = json!(self.next);
                self.revision += 1;
                self.host.insert(THEIRS.into(), self.theirs.clone());
                self.fields.insert(THEIRS.into(), self.revision);
            }
            Step::Answer => self.answer(),
            Step::Lose { carried_out, replaced } => {
                let lost: Vec<Call> = std::mem::take(&mut self.wire).into();
                for call in lost.iter().take(*carried_out) {
                    self.carry_out(call);
                }
                if *replaced {
                    self.s.connect(Host::quiet());
                } else {
                    for call in &lost {
                        let error = WsError { code: crate::sync::CLOSED.into(), message: String::new(), details: None };
                        self.s.apply(Output::Reply { call: call.id, result: Err(error) });
                    }
                }
                self.s.apply(Output::Status(Status::Live));
                self.collect();
            }
        }
    }

    fn check(&self) -> Result<(), TestCaseError> {
        for (field, value) in &self.expected {
            prop_assert_eq!(&self.host[*field], value, "{} on the host", field);
            prop_assert_eq!(self.s.settings.get(field), value, "{} on screen", field);
        }
        prop_assert_eq!(&self.host[THEIRS], &self.theirs, "the other device's change");
        Ok(())
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 512, ..ProptestConfig::default() })]

    /// Whether or not the host took a save whose reply was lost: the newest value of each
    /// setting is saved and stays on screen, and another device's change is never undone.
    #[test]
    fn settings_survive_lost_replies_and_replaced_links(steps in prop::collection::vec(step(), 1..40)) {
        let mut world = World::new()?;
        for step in &steps {
            world.step(step);
        }
        world.settle()?;
        world.check()?;
        world.step(&Step::Change(0));
        world.settle()?;
        world.check()?;
        prop_assert_eq!(world.expected.contains_key(FIELDS[0]), true);
    }
}
