//! The lists a screen follows (projects, terminals, a settings key) against the host that sends
//! them. A watch sends the whole state once and then one change at a time, and a slow connection
//! loses changes. The rule: whatever is lost, refused, reconnected or restarted, the app only ever
//! shows a state the host really had, and in the end the one it has now. If it broke, a list would
//! stay old, or miss one entry, until the page is loaded again.
//!
//! [`World`] plays the host as `src-tauri/src/web/watch/hub.rs` does: each subscription counts its
//! frames, a change that finds the queue full is dropped, and a marker follows when there is room.
//! A task of its own queues the marker, so a later change can overtake it.

use std::collections::{BTreeMap, VecDeque};

use proptest::prelude::*;
use proptest::test_runner::TestCaseError;
use rune_core::machine::Attempt;
use serde_json::{Value, json};
use troupe_protocol::ws::WsWatchName;

use crate::machine::{Effect, Event, Machine, SocketEvent};
use crate::reconnect_tests::config;
use crate::ws::{Command, Output, WsClient};

const WATCHES: [(WsWatchName, &str); 2] = [(WsWatchName::Projects, ""), (WsWatchName::Store, "k")];

/// What a list holds, by key.
type Shown = BTreeMap<u8, u8>;

#[derive(Clone, Debug)]
enum Step {
    /// The state behind a watch changes on the host.
    Change(usize, u8, u8),
    /// The next frame reaches the client. A marker takes the room that is left, or is late.
    Deliver { late: bool },
    /// The host takes the client's next request, or is too busy for it.
    Serve { busy: bool },
    /// This many seconds pass.
    Wait(u8),
    Reconnect,
    /// The host serves anew, over the same connection. What changed meanwhile was not sent: the
    /// new epoch in the next frame has to be enough.
    NewEpoch(u8, u8),
    /// The screen that follows the list closes, or opens.
    Toggle(usize),
}

fn step() -> impl Strategy<Value = Step> {
    prop_oneof![
        8 => (0..2usize, 0..4u8, any::<u8>()).prop_map(|(watch, key, value)| Step::Change(watch, key, value)),
        8 => prop::bool::weighted(0.3).prop_map(|late| Step::Deliver { late }),
        5 => prop::bool::weighted(0.2).prop_map(|busy| Step::Serve { busy }),
        2 => (0..40u8).prop_map(Step::Wait),
        1 => Just(Step::Reconnect),
        1 => (0..4u8, any::<u8>()).prop_map(|(key, value)| Step::NewEpoch(key, value)),
        2 => (0..2usize).prop_map(Step::Toggle),
    ]
}

/// One subscription on the host.
struct Subscriber {
    n: u64,
    /// The marker of lost changes, while it waits for room.
    marker: Option<Value>,
}

struct World {
    client: WsClient,
    now: f64,
    socket: Option<Attempt>,
    authenticate: Option<Value>,
    /// The most changes that wait for a slow connection.
    room: usize,
    epoch: u32,
    /// Every state each list had. A frame names the one it leads to.
    history: [Vec<Shown>; 2],
    subscribers: [Option<Subscriber>; 2],
    /// Requests the host has not taken yet.
    requests: VecDeque<Value>,
    /// Frames on their way to the client.
    wire: VecDeque<Value>,
    wanted: [bool; 2],
    /// What the app shows, and the number of the last state it was given.
    shown: [Option<Shown>; 2],
    updates: usize,
}

impl World {
    fn new(room: usize) -> World {
        let mut world = World {
            client: WsClient::new(config()),
            now: 0.0,
            socket: None,
            authenticate: None,
            room,
            epoch: 0,
            history: [vec![Shown::new()], vec![Shown::new()]],
            subscribers: [None, None],
            requests: VecDeque::new(),
            wire: VecDeque::new(),
            wanted: [true, true],
            shown: [None, None],
            updates: 0,
        };
        world.event(Event::Start).expect("nothing is shown yet");
        for (watch, scope) in WATCHES {
            world.event(Event::Command(Command::Watch { watch, scope: scope.into() })).expect("nothing is shown yet");
        }
        world.sign_in().expect("nothing is shown yet");
        world
    }

    fn event(&mut self, event: Event<Command>) -> Result<(), TestCaseError> {
        for effect in self.client.step(event, self.now) {
            match effect {
                Effect::Open { socket, .. } => self.socket = Some(socket),
                Effect::Send { text, .. } => {
                    let frame: Value = serde_json::from_str(&text).expect("a JSON frame");
                    match frame["type"].as_str() {
                        Some("authenticate") => self.authenticate = Some(frame),
                        Some("watch" | "unwatch") => self.requests.push_back(frame),
                        _ => {}
                    }
                }
                Effect::Output(Output::WatchState { watch, scope, state }) => {
                    let entries = serde_json::from_value(state["entries"].clone()).expect("a whole list");
                    self.show(watch, &scope, &state, |_| entries)?;
                }
                Effect::Output(Output::WatchDelta { watch, scope, delta }) => {
                    let entry: (u8, u8) = serde_json::from_value(delta["entry"].clone()).map_err(|_| TestCaseError::fail(format!("the app was given {delta}")))?;
                    self.show(watch, &scope, &delta, |shown| shown.into_iter().flatten().chain([entry]).collect())?;
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// The app draws an update. It must be of a list that is on screen, and lead to a state the host had.
    fn show(&mut self, watch: WsWatchName, scope: &str, body: &Value, update: impl FnOnce(Option<Shown>) -> Shown) -> Result<(), TestCaseError> {
        let at = WATCHES.iter().position(|known| *known == (watch, scope)).expect("a list the app asked for");
        prop_assert!(self.wanted[at], "an update of a list that is not on screen: {}", body);
        let shown = update(self.shown[at].take());
        let state = &self.history[at][usize::try_from(body["state"].as_u64().expect("a number")).expect("small")];
        prop_assert_eq!(&shown, state, "the app shows a list the host never had, after {}", body);
        self.shown[at] = Some(shown);
        self.updates += 1;
        Ok(())
    }

    fn receive(&mut self, frame: &Value) -> Result<(), TestCaseError> {
        let socket = self.socket.expect("a socket");
        self.event(Event::Socket(SocketEvent::Text(socket, frame.to_string())))
    }

    fn sign_in(&mut self) -> Result<(), TestCaseError> {
        let socket = self.socket.expect("a socket");
        self.event(Event::Socket(SocketEvent::Opened(socket)))?;
        let id = self.authenticate.take().expect("the client signs in")["id"].clone();
        self.receive(&json!({ "id": id, "ok": true, "payload": { "historyMode": "server" } }))
    }

    /// Time passes on a link that stays up: the host's heartbeats come as they do.
    fn wait(&mut self, seconds: u8) -> Result<(), TestCaseError> {
        for _ in 0..seconds {
            self.now += 1.0;
            self.receive(&json!({ "type": "heartbeat" }))?;
            self.event(Event::Tick)?;
        }
        Ok(())
    }

    fn frame(&self, at: usize, n: u64, body: Value) -> Value {
        let (watch, scope) = WATCHES[at];
        let mut frame = json!({ "type": "watch", "watch": watch, "scope": scope, "revision": { "hostEpoch": format!("host-{}", self.epoch), "n": n } });
        frame.as_object_mut().expect("an object").extend(body.as_object().expect("an object").clone());
        frame
    }

    fn full(&self) -> bool {
        self.wire.iter().filter(|frame| frame["type"] == "watch").count() >= self.room
    }

    fn set(&mut self, at: usize, key: u8, value: u8) {
        let mut state = self.history[at].last().expect("a state").clone();
        state.insert(key, value);
        self.history[at].push(state);
    }

    fn change(&mut self, at: usize, key: u8, value: u8) {
        self.set(at, key, value);
        let Some(mut subscriber) = self.subscribers[at].take() else { return };
        subscriber.n += 1;
        if !self.full() {
            let number = self.history[at].len() - 1;
            self.wire.push_back(self.frame(at, subscriber.n, json!({ "delta": { "state": number, "entry": [key, value] } })));
        } else if subscriber.marker.is_none() {
            subscriber.n += 1;
            subscriber.marker = Some(self.frame(at, subscriber.n, json!({ "delta": { "resync": true } })));
        }
        self.subscribers[at] = Some(subscriber);
    }

    fn deliver(&mut self, late: bool) -> Result<(), TestCaseError> {
        let frame = self.wire.pop_front();
        for at in 0..WATCHES.len() {
            if !late
                && !self.full()
                && let Some(marker) = self.subscribers[at].as_mut().and_then(|subscriber| subscriber.marker.take())
            {
                self.wire.push_back(marker);
            }
        }
        frame.map_or(Ok(()), |frame| self.receive(&frame))
    }

    fn serve(&mut self, busy: bool) {
        let Some(request) = self.requests.pop_front() else { return };
        let asked = &request["payload"];
        let at = WATCHES.iter().position(|(watch, scope)| asked["watch"] == json!(watch) && asked["scope"] == *scope).expect("a watch of this host");
        // Whatever comes of it, the subscription before it is over.
        self.subscribers[at] = None;
        let mut reply = json!({ "id": request["id"], "ok": true });
        if request["type"] == "watch" {
            if busy || self.full() {
                reply = json!({ "id": request["id"], "ok": false, "err": { "code": "rate_limited", "message": "busy" } });
            } else {
                let number = self.history[at].len() - 1;
                let entries = &self.history[at][number];
                self.wire.push_back(self.frame(at, 1, json!({ "reset": true, "state": { "state": number, "entries": entries } })));
                self.subscribers[at] = Some(Subscriber { n: 1, marker: None });
            }
        }
        self.wire.push_back(reply);
    }

    fn reconnect(&mut self) -> Result<(), TestCaseError> {
        self.subscribers = [None, None];
        self.requests.clear();
        self.wire.clear();
        let socket = self.socket.expect("a socket");
        self.event(Event::Socket(SocketEvent::Closed { socket, code: Some(1006) }))?;
        self.now += 10.0;
        self.event(Event::Tick)?;
        self.sign_in()
    }

    fn toggle(&mut self, at: usize) -> Result<(), TestCaseError> {
        let (watch, scope) = WATCHES[at];
        let scope = scope.to_owned();
        self.wanted[at] = !self.wanted[at];
        self.shown[at] = None;
        self.event(Event::Command(if self.wanted[at] { Command::Watch { watch, scope } } else { Command::Unwatch { watch, scope } }))
    }

    fn step(&mut self, step: &Step) -> Result<(), TestCaseError> {
        match *step {
            Step::Change(at, key, value) => self.change(at, key, value),
            Step::Deliver { late } => self.deliver(late)?,
            Step::Serve { busy } => self.serve(busy),
            Step::Wait(seconds) => self.wait(seconds)?,
            Step::Reconnect => self.reconnect()?,
            Step::NewEpoch(key, value) => {
                self.epoch += 1;
                for at in 0..WATCHES.len() {
                    self.set(at, key, value);
                }
            }
            Step::Toggle(at) => self.toggle(at)?,
        }
        Ok(())
    }

    /// Each list changes once more, then nothing does any more, and the host has time for everything.
    fn settle(&mut self) -> Result<(), TestCaseError> {
        for at in 0..WATCHES.len() {
            self.change(at, 9, 9);
        }
        for _ in 0..12 {
            self.deliver(false)?;
            while !self.wire.is_empty() || !self.requests.is_empty() {
                while !self.wire.is_empty() {
                    self.deliver(false)?;
                }
                self.serve(false);
            }
            self.wait(31)?;
        }
        Ok(())
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 512, ..ProptestConfig::default() })]

    /// The app shows only states the host had, of lists that are on screen, and in the end the
    /// newest one of each.
    #[test]
    fn a_watch_ends_up_with_what_the_host_has(room in 1..5usize, steps in prop::collection::vec(step(), 1..60)) {
        let mut world = World::new(room);
        for step in &steps {
            world.step(step)?;
        }
        world.settle()?;
        for at in 0..WATCHES.len() {
            let newest = world.wanted[at].then(|| world.history[at].last().expect("a state"));
            prop_assert_eq!(world.shown[at].as_ref(), newest, "the list {:?} stays old", WATCHES[at]);
        }
    }
}

/// The property is about lost changes, so a run of it must lose some.
#[test]
fn a_lost_change_is_made_up_for_by_the_whole_list() {
    let mut world = World::new(1);
    world.settle().expect("both lists are there");
    for value in 1..=3 {
        world.change(0, value, value);
    }
    assert_eq!(world.wire.len(), 1, "the second and third found no room");
    let before = world.updates;
    world.deliver(false).expect("the first");
    world.deliver(false).expect("the marker");
    assert_eq!(world.updates, before + 1);
    world.serve(false);
    world.deliver(false).expect("the whole list");
    assert_eq!(world.shown[0], Some(Shown::from([(1, 1), (2, 2), (3, 3), (9, 9)])));
}
