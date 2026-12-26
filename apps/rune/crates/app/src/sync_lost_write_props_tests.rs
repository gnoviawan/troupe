//! Settings changed while replies get lost and links are replaced, against a host that merges
//! each field as `store/lww.rs` does: it keeps a field newer than the revision a write names.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use client::link::Status;
use client::ws::{Command, Output};
use proptest::prelude::*;
use proptest::test_runner::TestCaseError;
use serde_json::{Map, Value, json};
use troupe_protocol::ws::{WsError, WsRequestType};

use crate::State;
use crate::host::Host;
use crate::sync::Shared;

const FIELDS: [&str; 2] = ["editorAutoSaveDelayMs", "terminalFontSize"];
/// Only the other device changes this one.
const THEIRS: &str = "acpTurnTimeoutSecs";
const KEY: &str = "shared/lww/settings/app";

#[derive(Clone, Debug)]
enum Step {
    Change(usize),
    OtherDevice,
    /// The other device changes a field the user changes too.
    SameField(usize),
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
        1 => (0..FIELDS.len()).prop_map(Step::SameField),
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
    /// The newest value of each field, unless both devices changed it.
    expected: BTreeMap<&'static str, Value>,
    /// The revision of the other device's last change to a field the user changes too.
    contested: BTreeMap<&'static str, u64>,
    /// The other device's newest value of its own field.
    theirs: Option<Value>,
}

impl World {
    /// The host has a record with `stored` of the fields, or none.
    fn new(stored: Option<[bool; 3]>) -> Result<World, TestCaseError> {
        let mut host = Map::new();
        if let Some(stored) = stored {
            host = model::settings::defaults();
            let ours = FIELDS.iter().chain([&THEIRS]).zip(stored);
            ours.filter(|(_, stored)| !stored).for_each(|(field, _)| drop(host.remove(*field)));
        }
        let revision = u64::from(stored.is_some());
        let fields = host.keys().map(|field| (field.clone(), revision)).collect();
        let mut s = State::default();
        s.session.host = Some(Host::quiet());
        s.begin();
        let mut world = World { s, host, fields, revision, wire: VecDeque::new(), seen: 0, next: 15, expected: BTreeMap::new(), contested: BTreeMap::new(), theirs: None };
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

    /// `lww::merge`: returns whether the host holds something else than was sent.
    fn write(&mut self, value: &Value, base: u64) -> bool {
        let sent = value.as_object().expect("a record");
        let next = self.revision + 1;
        let all: BTreeSet<String> = self.host.keys().chain(sent.keys()).cloned().collect();
        for field in all {
            let newer = self.fields.get(&field).is_some_and(|revision| *revision > base);
            if self.host.get(&field) == sent.get(&field) || newer {
                continue;
            }
            // A field that isn't sent is a removed one.
            match sent.get(&field) {
                Some(value) => drop(self.host.insert(field.clone(), value.clone())),
                None => drop(self.host.remove(&field)),
            }
            self.fields.insert(field, next);
            self.revision = next;
        }
        self.host != *sent
    }

    fn carry_out(&mut self, call: &Call) -> Value {
        let merged = call.write.as_ref().is_some_and(|(value, base)| self.write(value, *base));
        let value = if self.revision == 0 { Value::Null } else { model::persistence::stored(Value::Object(self.host.clone())) };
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

    fn other_device(&mut self, field: &str) -> Value {
        self.next += 1;
        let value = json!(if field == FIELDS[1] { 8 + self.next % 20 } else { 1000 + self.next });
        self.revision += 1;
        self.host.insert(field.into(), value.clone());
        self.fields.insert(field.into(), self.revision);
        value
    }

    fn step(&mut self, step: &Step) {
        match step {
            Step::Change(field) => {
                self.next += 1;
                // Both fields take these: a delay in ms and a font size.
                let value = json!(if *field == 0 { 1000 + self.next } else { 8 + self.next % 20 });
                self.s.set_setting(FIELDS[*field], value.clone());
                // Until this client hears of another device's change to the field, the host keeps that.
                let known = self.s.session.sync.revisions.get(&Shared::AppSettings).copied().unwrap_or(0);
                if self.contested.get(FIELDS[*field]).is_none_or(|revision| *revision <= known) {
                    self.expected.insert(FIELDS[*field], value);
                }
                self.collect();
            }
            Step::OtherDevice => {
                let value = self.other_device(THEIRS);
                self.theirs = Some(value);
            }
            Step::SameField(field) => {
                self.other_device(FIELDS[*field]);
                self.expected.remove(FIELDS[*field]);
                self.contested.insert(FIELDS[*field], self.revision);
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
        if self.theirs.is_some() {
            prop_assert_eq!(self.host.get(THEIRS), self.theirs.as_ref(), "the other device's change");
        }
        Ok(())
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 512, ..ProptestConfig::default() })]

    /// Whether or not the host took a save whose reply was lost: the newest value of each
    /// setting is saved and stays on screen, another device's change is never undone, and the screen
    /// ends up showing what the host holds.
    #[test]
    fn settings_survive_lost_replies_and_replaced_links(
        stored in prop::option::weighted(0.8, any::<[bool; 3]>()),
        steps in prop::collection::vec(step(), 1..40),
    ) {
        let mut world = World::new(stored)?;
        for step in &steps {
            world.step(step);
        }
        world.settle()?;
        world.check()?;
        world.step(&Step::Change(0));
        world.settle()?;
        world.check()?;
        for field in FIELDS.iter().chain([&THEIRS]) {
            prop_assert_eq!(world.host.get(*field), Some(world.s.settings.get(field)), "{} on screen is what the host holds", field);
        }
    }
}
