//! Model-based properties for the shared sidebar layout's sync (#3012, P1.2x).
//!
//! From 058ce8adb (#2957): while a write is out, an echo of this device's own write (or a
//! frame from another device) must not put an older arrangement over an edit not confirmed
//! yet, and a write acknowledged after a newer frame must not show the acknowledged value over
//! the newer one.
//!
//! A simulated host holds the stored record and handles the device's reads and
//! compare-and-set writes in any order. What it sends reaches the device in order on one
//! socket, as troupe-server sends it: a landed write's watch frame first, then its reply
//! (`src-tauri/src/web/ws/store.rs`). Another device can write at any point.

use std::collections::VecDeque;

use client::ws::{Command, Output};
use model::projects::Event as ProjectEvent;
use model::sidebar_layout::{self, Arrangement, Layout, Op, apply};
use proptest::prelude::*;
use proptest::sample::select;
use serde_json::{Value, json};
use troupe_protocol::ws::{WsError, WsRequestType, WsWatchName};

use super::KEY;
use crate::State;
use crate::tests::{loaded, read_reply};

const ORDERS: [[&str; 3]; 6] = [
    ["p-a", "p-b", "p-c"],
    ["p-a", "p-c", "p-b"],
    ["p-b", "p-a", "p-c"],
    ["p-b", "p-c", "p-a"],
    ["p-c", "p-a", "p-b"],
    ["p-c", "p-b", "p-a"],
];

fn order(o: [&str; 3]) -> Vec<String> {
    o.iter().map(|id| (*id).to_owned()).collect()
}

fn stored(layout: &Layout) -> Value {
    json!({ "_version": 1, "data": layout })
}

/// `layout` (or a new one) with its projects arranged in `ungrouped` order.
fn arranged(layout: Option<&Layout>, ungrouped: Vec<String>) -> Layout {
    let mut layout = layout.cloned().unwrap_or_default();
    apply(
        &mut layout,
        &Op::ArrangeProjects {
            arrangement: Arrangement {
                groups: vec![],
                ungrouped,
            },
        },
    );
    layout
}

/// The store's project order.
fn names(s: &State) -> Vec<String> {
    s.session
        .projects
        .store
        .projects
        .iter()
        .map(|p| p.id.clone())
        .collect()
}

/// The project order the stored value lists, `None` unless it places every one of `ids` (an
/// unplaced project lists in the order given, so its order would prove nothing).
fn host_order(value: &Value, ids: &[String]) -> Option<Vec<String>> {
    let layout = sidebar_layout::parse(&value["data"]);
    let placed = ids.iter().all(|id| {
        layout
            .projects
            .get(id)
            .is_some_and(|entry| entry.key.is_some())
    });
    placed.then(|| sidebar_layout::project_arrangement(&layout, ids).ungrouped)
}

#[derive(Clone, Debug)]
enum Step {
    /// This device reorders its projects.
    Reorder([&'static str; 3]),
    /// The host handles one of the device's outstanding calls (an index into them).
    Handle(usize),
    /// The device receives the oldest message the host sent and it hasn't received.
    Deliver,
    /// Another device writes this order over what the host holds.
    Foreign([&'static str; 3]),
}

fn step(foreign: bool) -> impl Strategy<Value = Step> {
    let mut steps = vec![
        select(&ORDERS[..]).prop_map(Step::Reorder).boxed(),
        (0..4usize).prop_map(Step::Handle).boxed(),
        Just(Step::Deliver).boxed(),
    ];
    if foreign {
        steps.push(select(&ORDERS[..]).prop_map(Step::Foreign).boxed());
    }
    proptest::strategy::Union::new(steps)
}

/// The host: the stored value (`Null` while absent), the calls not handled yet, and what it
/// sent that the device hasn't received yet, oldest first.
struct Host {
    value: Value,
    seen: usize,
    outstanding: Vec<(u64, WsRequestType, Value)>,
    inbox: VecDeque<Output>,
}

impl Host {
    fn new(value: Value) -> Self {
        Host {
            value,
            seen: 0,
            outstanding: Vec::new(),
            inbox: VecDeque::new(),
        }
    }

    /// Picks up the layout calls the device sent since the last look.
    fn collect(&mut self, s: &State) {
        for c in &s.session.sync.sent[self.seen..] {
            if let Command::Call {
                call,
                kind,
                payload,
                ..
            } = c
                && payload["key"] == KEY
            {
                self.outstanding.push((*call, *kind, payload.clone()));
            }
        }
        self.seen = s.session.sync.sent.len();
    }

    /// The key now holds `value`: the watch frame goes out.
    fn set(&mut self, value: Value) {
        self.value = value;
        let delta = if self.value.is_null() {
            json!({ "exists": false })
        } else {
            json!({ "exists": true, "value": self.value })
        };
        self.inbox.push_back(Output::WatchDelta {
            watch: WsWatchName::Store,
            scope: KEY.into(),
            delta,
        });
    }

    /// Handles the `i`-th outstanding call as the host would.
    fn handle(&mut self, i: usize) {
        if self.outstanding.is_empty() {
            return;
        }
        let (call, kind, payload) = self.outstanding.remove(i % self.outstanding.len());
        let reply = match kind {
            WsRequestType::StoreRead => read_reply(call, self.value.clone()),
            WsRequestType::StoreWrite if payload["expected"] == self.value => {
                self.set(payload["value"].clone());
                Output::Reply {
                    call,
                    result: Ok(Some(json!({ "revision": 4, "value": payload["value"] }))),
                }
            }
            WsRequestType::StoreWrite => Output::Reply {
                call,
                result: Err(WsError {
                    code: "STORE_CAS_FAILED".into(),
                    message: "expected value mismatch".into(),
                    details: None,
                }),
            },
            other => panic!("unexpected layout call {other:?}"),
        };
        self.inbox.push_back(reply);
    }

    fn deliver(&mut self, s: &mut State) {
        if let Some(output) = self.inbox.pop_front() {
            s.apply(output);
        }
        self.collect(s);
    }

    /// Handles every call and delivers everything, oldest first, until nothing is left.
    /// `check` runs after each delivery.
    fn drain(
        &mut self,
        s: &mut State,
        mut check: impl FnMut(&State) -> Result<(), TestCaseError>,
    ) -> Result<(), TestCaseError> {
        for _ in 0..64 {
            self.collect(s);
            if self.inbox.is_empty() && self.outstanding.is_empty() {
                return Ok(());
            }
            while !self.outstanding.is_empty() {
                self.handle(0);
            }
            while !self.inbox.is_empty() {
                self.deliver(s);
                check(s)?;
            }
        }
        panic!("the sync never went quiet");
    }
}

/// A loaded device that received the watch's first frame: the host's record, or none.
fn linked(initial: Option<[&'static str; 3]>) -> (State, Host) {
    let mut s = loaded();
    let value = initial.map(|o| stored(&arranged(None, order(o))));
    let state = match &value {
        Some(value) => json!({ "exists": true, "value": value }),
        None => json!({ "exists": false }),
    };
    s.apply(Output::WatchState {
        watch: WsWatchName::Store,
        scope: KEY.into(),
        state,
    });
    // The host sees every layout call from the start, the import among them.
    let mut host = Host::new(value.unwrap_or(Value::Null));
    host.collect(&s);
    (s, host)
}

proptest! {
    /// With no other device writing, the device always shows its own latest order, whatever
    /// the order its calls are handled in and its own writes echo back, and once the host goes
    /// quiet it holds that order too.
    #[test]
    fn own_echoes_never_put_an_older_order_over_the_latest_edit(
        initial in proptest::option::of(select(&ORDERS[..])),
        steps in proptest::collection::vec(step(false), 0..24),
    ) {
        let (mut s, mut host) = linked(initial);
        let mut latest = names(&s);
        for (n, step) in steps.iter().enumerate() {
            match step {
                Step::Reorder(o) => {
                    latest = order(*o);
                    s.projects_step(ProjectEvent::ReorderProjects(latest.clone()));
                    host.collect(&s);
                }
                Step::Handle(i) => host.handle(*i),
                Step::Deliver => host.deliver(&mut s),
                Step::Foreign(_) => unreachable!(),
            }
            prop_assert_eq!(names(&s), latest.clone(), "after step {} {:?} of {:?}", n, step, steps);
        }
        host.drain(&mut s, |s| {
            prop_assert_eq!(names(s), latest.clone(), "while the host went quiet, after {:?}", steps);
            Ok(())
        })?;
        prop_assert_eq!(names(&s), latest.clone(), "after the host went quiet");
        prop_assert_eq!(host_order(&host.value, &latest), Some(latest));
    }

    /// With another device writing too, once the host goes quiet the device shows what the
    /// host holds.
    #[test]
    fn the_device_shows_what_the_host_holds_once_quiet(
        initial in proptest::option::of(select(&ORDERS[..])),
        steps in proptest::collection::vec(step(true), 0..24),
    ) {
        let (mut s, mut host) = linked(initial);
        for step in &steps {
            match step {
                Step::Reorder(o) => {
                    s.projects_step(ProjectEvent::ReorderProjects(order(*o)));
                    host.collect(&s);
                }
                Step::Handle(i) => host.handle(*i),
                Step::Deliver => host.deliver(&mut s),
                Step::Foreign(o) => {
                    let current = (!host.value.is_null()).then(|| sidebar_layout::parse(&host.value["data"]));
                    host.set(stored(&arranged(current.as_ref(), order(*o))));
                }
            }
        }
        host.drain(&mut s, |_| Ok(()))?;
        let shown = names(&s);
        prop_assert!(!host.value.is_null(), "the host holds a record");
        // Every project the host places shows: a dropped one would pass the order check below.
        let mut placed: Vec<String> = sidebar_layout::parse(&host.value["data"])
            .projects
            .iter()
            .filter(|(_, entry)| entry.key.is_some())
            .map(|(id, _)| id.clone())
            .collect();
        placed.sort();
        let mut sorted_shown = shown.clone();
        sorted_shown.sort();
        prop_assert_eq!(placed, sorted_shown, "steps {:?}", steps);
        prop_assert_eq!(host_order(&host.value, &shown), Some(shown.clone()), "steps {:?}", steps);
    }
}
