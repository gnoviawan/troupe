//! The agent list changed on two devices, against a host that takes a list as a whole, as
//! `store/lww.rs` does: when another device changed it after the revision a write names, the
//! host keeps its own list and still answers with success.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use client::link::Status;
use client::ws::{Command, Output};
use proptest::prelude::*;
use proptest::test_runner::TestCaseError;
use serde_json::{Value, json};
use troupe_protocol::ws::{WsError, WsRequestType};

use crate::State;
use crate::host::Host;
use crate::settings_agents::Save;
use crate::sync::Shared;

/// This client changes the first three, the other device the last two.
const IDS: [&str; 5] = ["a", "b", "c", "x", "y"];
const OURS: usize = 3;
const KEY: &str = "shared/lww/acp/agents";

#[derive(Clone, Debug)]
enum Step {
    /// The user adds an agent, or changes its path.
    Set(usize),
    Remove(usize),
    OtherSets(usize),
    OtherRemoves(usize),
    /// The host carries out and answers the oldest call.
    Answer,
    /// The replies on the wire are lost, after this many of the calls were carried out.
    Lose { carried_out: usize, replaced: bool },
}

fn step() -> impl Strategy<Value = Step> {
    // Now and then the other device changes an agent this client changes too.
    let other = || prop_oneof![4 => OURS..IDS.len(), 1 => 0..OURS];
    prop_oneof![
        4 => (0..OURS).prop_map(Step::Set),
        2 => (0..OURS).prop_map(Step::Remove),
        2 => other().prop_map(Step::OtherSets),
        1 => other().prop_map(Step::OtherRemoves),
        4 => Just(Step::Answer),
        1 => (0..3usize, any::<bool>()).prop_map(|(carried_out, replaced)| Step::Lose { carried_out, replaced }),
    ]
}

struct Call {
    id: u64,
    /// The list and base revision of a write.
    write: Option<(Value, u64)>,
}

struct World {
    s: State,
    host: Vec<Value>,
    revision: u64,
    wire: VecDeque<Call>,
    seen: usize,
    next: u64,
    /// What each agent was last set to; `None` when it was removed.
    expected: BTreeMap<&'static str, Option<Value>>,
    /// Agents both devices changed: either value may win.
    contested: BTreeSet<&'static str>,
    /// Both devices changed an agent at some point.
    met: bool,
}

fn set(list: &mut Vec<Value>, id: &str, value: Option<Value>) {
    let at = list.iter().position(|config| config["id"] == id);
    match (at, value) {
        (Some(at), Some(value)) => list[at] = value,
        (Some(at), None) => drop(list.remove(at)),
        (None, Some(value)) => list.push(value),
        (None, None) => {}
    }
}

fn by_id(list: &[Value]) -> BTreeMap<String, Value> {
    list.iter().map(|config| (config["id"].as_str().expect("an id").to_owned(), config.clone())).collect()
}

impl World {
    fn new() -> Self {
        let mut s = State::default();
        s.session.host = Some(Host::quiet());
        s.begin();
        s.apply(Output::Status(Status::Live));
        s.read_agents();
        let mut world = World {
            s,
            host: Vec::new(),
            revision: 0,
            wire: VecDeque::new(),
            seen: 0,
            next: 0,
            expected: BTreeMap::new(),
            contested: BTreeSet::new(),
            met: false,
        };
        world.other(0, true);
        world.other(OURS, true);
        world.contested.clear();
        world.met = false;
        world.collect();
        world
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

    fn carry_out(&mut self, call: &Call) -> Value {
        let mut merged = false;
        if let Some((value, base)) = &call.write {
            let sent = value.as_array().expect("a list");
            if self.host != *sent && self.revision <= *base {
                self.host = sent.clone();
                self.revision += 1;
            }
            merged = self.host != *sent;
        }
        json!({ "revision": self.revision, "value": model::persistence::stored(Value::Array(self.host.clone())), "merged": merged })
    }

    fn answer(&mut self) {
        if let Some(call) = self.wire.pop_front() {
            let reply = self.carry_out(&call);
            self.s.apply(Output::Reply { call: call.id, result: Ok(Some(reply)) });
            self.collect();
        }
    }

    fn settle(&mut self) -> Result<(), TestCaseError> {
        for _ in 0..40 {
            if self.wire.is_empty() {
                return Ok(());
            }
            self.answer();
        }
        Err(TestCaseError::fail("it never comes to rest"))
    }

    fn config(&mut self, id: &str) -> Value {
        self.next += 1;
        json!({ "id": id, "name": id, "command": format!("/bin/{id}{}", self.next), "args": [], "env": {} })
    }

    fn note(&mut self, id: &'static str, value: Option<Value>, contested: bool) {
        if contested {
            self.contested.insert(id);
            self.met = true;
        }
        self.expected.insert(id, value);
    }

    fn other(&mut self, id: usize, sets: bool) {
        let value = sets.then(|| self.config(IDS[id]));
        set(&mut self.host, IDS[id], value.clone());
        self.revision += 1;
        self.note(IDS[id], value, id < OURS);
    }

    fn step(&mut self, step: &Step) {
        match step {
            Step::Set(id) | Step::Remove(id) => {
                // Settings offers no change before the list was read.
                if !self.s.shared_read(Shared::AcpAgents) {
                    return;
                }
                let id = IDS[*id];
                let value = matches!(step, Step::Set(_)).then(|| self.config(id));
                let mut list = self.s.raw_agents();
                set(&mut list, id, value.clone());
                let (of, name) = (id.to_owned(), id.to_owned());
                let save = if value.is_some() { Save::Path { id: of, name } } else { Save::Remove { id: of, name } };
                self.s.agents_save(save, list);
                self.note(id, value, false);
                self.collect();
            }
            Step::OtherSets(id) => self.other(*id, true),
            Step::OtherRemoves(id) => self.other(*id, false),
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
                self.s.read_agents();
                self.collect();
            }
        }
    }

    fn check(&self) -> Result<(), TestCaseError> {
        let host = by_id(&self.host);
        for (id, value) in self.expected.iter().filter(|(id, _)| !self.contested.contains(*id)) {
            prop_assert_eq!(host.get(*id), value.as_ref(), "agent {} on the host", id);
        }
        prop_assert!(!self.s.shared_writing(Shared::AcpAgents), "no save is left waiting");
        for toast in self.s.toasts.visible() {
            // Another device's version of the same agent may stand over a save.
            prop_assert!(self.met || toast.kind != ui::overlay::ToastKind::Error, "a save was called failed: {}", toast.title);
        }
        Ok(())
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 1024, ..ProptestConfig::default() })]

    /// The host ends up with the newest state of every agent, whichever device changed it and
    /// whichever replies were lost. A save is called done only when the host has it.
    #[test]
    fn agents_changed_on_two_devices_all_survive(steps in prop::collection::vec(step(), 1..40)) {
        let mut world = World::new();
        for step in &steps {
            world.step(step);
        }
        world.settle()?;
        world.check()?;
        // The next save, after another device's change this client hasn't heard of.
        world.other(OURS, true);
        world.step(&Step::Set(0));
        world.settle()?;
        world.contested.remove("a");
        world.check()?;
        prop_assert_eq!(by_id(&world.s.raw_agents()), by_id(&world.host), "the screen shows what the host holds");
    }
}

/// The other device adds an agent; then the user removes one here.
#[test]
fn a_removal_is_called_done_only_once_the_host_has_it() {
    let mut world = World::new();
    world.settle().unwrap();
    world.other(4, true);
    world.step(&Step::Remove(0));
    world.answer();
    assert!(world.s.toasts.visible().is_empty(), "the host kept its list: nothing is removed yet");
    world.settle().unwrap();
    assert_eq!(by_id(&world.host).into_keys().collect::<Vec<_>>(), ["x", "y"]);
    assert!(world.s.toasts.visible().iter().any(|t| t.title == "a removed"));
}

/// The other device adds an agent, the user removes one, and the host refuses the second write.
#[test]
fn a_failed_save_leaves_the_other_devices_agent_on_screen() {
    let mut world = World::new();
    world.settle().unwrap();
    world.other(4, true);
    world.step(&Step::Remove(0));
    world.answer();
    let call = world.wire.pop_front().expect("the change is written again");
    let error = WsError { code: "STORE".into(), message: "disk full".into(), details: None };
    world.s.apply(Output::Reply { call: call.id, result: Err(error) });
    assert_eq!(by_id(&world.s.raw_agents()), by_id(&world.host));
    assert!(world.s.toasts.visible().iter().any(|t| t.title.contains("disk full")));
}

/// The agent list is read again while a save is out, and shows another device's new agent. That
/// device removes it before the save arrives: the host then holds just what was sent, and the
/// next save must not bring the agent back.
#[test]
fn an_agent_seen_during_a_save_and_removed_since_stays_removed() {
    let mut world = World::new();
    world.settle().unwrap();
    // A new link reads the list; the save goes out before the answer.
    world.step(&Step::Lose { carried_out: 0, replaced: true });
    world.step(&Step::Remove(1));
    world.other(4, true);
    while world.wire.front().is_some_and(|call| call.write.is_none()) {
        world.answer();
    }
    world.step(&Step::Set(0));
    world.other(4, false);
    world.settle().unwrap();
    world.check().unwrap();
    assert_eq!(by_id(&world.s.raw_agents()), by_id(&world.host));
}

/// Both devices change one agent, and the reply to the save here is lost: the other device's
/// version stays, also when it was read while the save was out, and nothing is called removed.
#[test]
fn another_devices_version_of_an_agent_stands_over_a_lost_save() {
    for (read_between, save) in [(false, Step::Remove(0)), (true, Step::Remove(0)), (true, Step::Set(0))] {
        let mut world = World::new();
        world.settle().unwrap();
        world.step(&Step::Lose { carried_out: 0, replaced: true });
        world.step(&save);
        world.other(0, true);
        let theirs = by_id(&world.host);
        let reads = world.wire.iter().filter(|call| call.write.is_none()).count();
        for _ in 0..if read_between { reads } else { 0 } {
            world.answer();
        }
        world.step(&Step::Lose { carried_out: 9, replaced: false });
        world.settle().unwrap();
        assert_eq!(by_id(&world.host), theirs, "{save:?}, read between: {read_between}");
        assert_eq!(by_id(&world.s.raw_agents()), theirs);
        let titles: Vec<String> = world.s.toasts.visible().iter().map(|t| t.title.clone()).collect();
        assert!(titles.iter().any(|t| t.starts_with("Another device changed this agent")), "{titles:?}");
        assert!(!titles.iter().any(|t| t == "a removed"), "{titles:?}");
    }
}

/// The other device's version stood over one agent of a lost save, and the host refuses the write
/// of the rest. The next save of that same agent is called done.
#[test]
fn another_devices_version_is_not_mentioned_for_a_later_save() {
    let mut world = World::new();
    world.settle().unwrap();
    world.step(&Step::Set(0));
    world.step(&Step::Set(1));
    world.other(0, true);
    world.step(&Step::Lose { carried_out: 0, replaced: false });
    while world.wire.front().is_some_and(|call| call.write.is_none()) {
        world.answer();
    }
    let call = world.wire.pop_front().expect("the other agent is written again");
    assert!(world.s.session.sync.agents_superseded.contains("a"));
    let error = WsError { code: "STORE".into(), message: "disk full".into(), details: None };
    world.s.apply(Output::Reply { call: call.id, result: Err(error) });
    world.step(&Step::Set(0));
    world.settle().unwrap();
    let titles: Vec<String> = world.s.toasts.visible().iter().map(|t| t.title.clone()).collect();
    assert!(titles.iter().any(|t| t == "a path updated"), "{titles:?}");
    assert!(!titles.iter().any(|t| t.starts_with("Another device")), "{titles:?}");
}

/// The reply to a save is lost while a second one waits. The other device's version stands over
/// the first; the second is done, and says so.
#[test]
fn only_the_save_that_gave_way_is_called_failed() {
    let mut world = World::new();
    world.settle().unwrap();
    world.step(&Step::Set(1));
    world.settle().unwrap();
    world.s.toasts = Default::default();
    world.step(&Step::Remove(0));
    world.step(&Step::Remove(1));
    world.other(0, true);
    world.step(&Step::Lose { carried_out: 0, replaced: false });
    world.settle().unwrap();
    let titles: Vec<String> = world.s.toasts.visible().iter().map(|t| t.title.clone()).collect();
    assert_eq!(by_id(&world.host).into_keys().collect::<Vec<_>>(), ["a", "x"]);
    assert!(titles.iter().any(|t| t == "b removed"), "{titles:?}");
    assert!(!titles.iter().any(|t| t == "a removed"), "{titles:?}");
    assert!(titles.iter().any(|t| t.starts_with("Another device changed")), "{titles:?}");
}

/// A settings save and an agent save lose their replies together, and the settings are settled
/// first: the agent save still knows what it was made from.
#[test]
fn a_lost_settings_save_leaves_the_agent_save_alone() {
    let mut world = World::new();
    world.settle().unwrap();
    world.step(&Step::Set(0));
    let sent = world.s.session.sync.agents_sent.clone();
    assert!(sent.is_some());
    let sync = &mut world.s.session.sync;
    sync.lost_writes.insert(Shared::AppSettings);
    sync.writing.insert(Shared::AppSettings, json!({ "terminalFontSize": 12 }));
    world.s.own_change_over_read(Shared::AppSettings, 3, Some(&json!({ "terminalFontSize": 12 })));
    assert_eq!(world.s.session.sync.agents_sent, sent);
}
