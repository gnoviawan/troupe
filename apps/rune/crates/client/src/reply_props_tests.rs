//! The answers to requests, on both sockets, from a host that writes some of them in a way this
//! client can't read, as after an update. The rule: each request ends exactly once. If it broke, a
//! button would spin for ever, or a command that ran would be reported twice.

use std::collections::BTreeMap;

use proptest::prelude::*;
use proptest::sample::{Index, select};
use proptest::test_runner::TestCaseError;
use rune_core::machine::Attempt;
use serde_json::{Map, Value, json};
use troupe_protocol::terminal::WebTerminalRequestType;
use troupe_protocol::ws::WsRequestType;

use crate::machine::{CallId, Effect, Event, Machine, SocketEvent};
use crate::reconnect_tests::config;
use crate::{terminal, ws};

/// How one of the two sockets asks and is answered.
trait Side {
    type Client: Machine;
    /// The fields of an answer: whether it went well, and what it brings.
    const OK: &'static str;
    const BODY: &'static str;
    /// What else an answer can have.
    const MORE: &'static [&'static str];
    fn client() -> Self::Client;
    fn call(call: CallId, ledgered: bool, raw: bool) -> <Self::Client as Machine>::Command;
    fn ended(output: &<Self::Client as Machine>::Output) -> Option<CallId>;
}

struct Ws;

impl Side for Ws {
    type Client = ws::WsClient;
    const OK: &'static str = "ok";
    const BODY: &'static str = "payload";
    const MORE: &'static [&'static str] = &["err", "visibleAt", "events", "seq"];
    fn client() -> ws::WsClient {
        ws::WsClient::new(config())
    }
    fn call(call: CallId, ledgered: bool, raw: bool) -> ws::Command {
        let payload = json!({ "call": call });
        if raw {
            let command_id = ledgered.then(|| format!("command-{call}"));
            return ws::Command::RawCall { call, kind: "browser_tab_list".into(), payload, command_id };
        }
        ws::Command::Call { call, kind: WsRequestType::CrewRoutineSave, payload, ledgered }
    }
    fn ended(output: &ws::Output) -> Option<CallId> {
        if let ws::Output::Reply { call, .. } = output { Some(*call) } else { None }
    }
}

struct Terminal;

impl Side for Terminal {
    type Client = terminal::TerminalClient;
    const OK: &'static str = "success";
    const BODY: &'static str = "data";
    const MORE: &'static [&'static str] = &["error", "code", "seq", "terminalId"];
    fn client() -> terminal::TerminalClient {
        terminal::TerminalClient::new(config())
    }
    fn call(call: CallId, ledgered: bool, _: bool) -> terminal::Command {
        terminal::Command::Call { call, kind: WebTerminalRequestType::Kill, payload: json!({ "call": call }), ledgered }
    }
    fn ended(output: &terminal::Output) -> Option<CallId> {
        if let terminal::Output::Reply { call, .. } = output { Some(*call) } else { None }
    }
}

/// The values of an answer's fields; `None` leaves the field out.
#[derive(Clone, Debug)]
struct Answer {
    ok: Option<Value>,
    body: Option<Value>,
    more: Vec<Option<Value>>,
}

fn answer() -> impl Strategy<Value = Answer> {
    let ok = select(vec![Some(json!(true)), Some(json!(true)), Some(json!(false)), Some(json!(false)), None, Some(json!("no")), Some(json!(1)), Some(Value::Null)]);
    let running = json!({ "receipt": "in_progress" });
    let body = select(vec![None, Some(Value::Null), Some(json!({})), Some(json!("x")), Some(json!([1])), Some(running.clone()), Some(running)]);
    let more = select(vec![
        None,
        None,
        Some(Value::Null),
        Some(json!("CODE")),
        Some(json!(7)),
        Some(json!([])),
        Some(json!({ "code": "X", "message": "m" })),
        Some(json!({ "code": "X" })),
        Some(json!({ "code": 1, "message": "m" })),
    ]);
    (ok, body, prop::collection::vec(more, 4)).prop_map(|(ok, body, more)| Answer { ok, body, more })
}

#[derive(Clone, Debug)]
enum Step {
    /// The app asks for something. A ledgered request goes out again on the next connection.
    Ask { ledgered: bool, raw: bool },
    /// The host answers one of the requests it has.
    Answer(Index, Answer),
    /// It answers one again.
    Again(Index, Answer),
    /// The connection dies, and a new one opens.
    Drop,
    /// Time passes, and what the host was still working on is asked for again.
    Wait,
}

fn step() -> impl Strategy<Value = Step> {
    prop_oneof![
        6 => (any::<bool>(), any::<bool>()).prop_map(|(ledgered, raw)| Step::Ask { ledgered, raw }),
        8 => (any::<Index>(), answer()).prop_map(|(which, answer)| Step::Answer(which, answer)),
        1 => (any::<Index>(), answer()).prop_map(|(which, answer)| Step::Again(which, answer)),
        1 => Just(Step::Drop),
        2 => Just(Step::Wait),
    ]
}

struct World<S: Side> {
    client: S::Client,
    now: f64,
    socket: Option<Attempt>,
    next: CallId,
    /// The app waits for these; whether each is ledgered.
    open: BTreeMap<CallId, bool>,
    /// The requests the host has on this connection, and those it answered.
    asked: Vec<(Value, CallId)>,
    answered: Vec<Value>,
}

impl<S: Side> World<S> {
    fn new() -> Result<Self, TestCaseError> {
        let mut world = Self { client: S::client(), now: 0.0, socket: None, next: 0, open: BTreeMap::new(), asked: Vec::new(), answered: Vec::new() };
        world.client(Event::Start)?;
        world.opened()?;
        Ok(world)
    }

    /// Steps the client and returns the requests that ended.
    fn client(&mut self, event: Event<<S::Client as Machine>::Command>) -> Result<Vec<CallId>, TestCaseError> {
        let (mut ended, mut greetings) = (Vec::new(), Vec::new());
        for effect in self.client.step(event, self.now) {
            match effect {
                Effect::Open { socket, .. } => self.socket = Some(socket),
                Effect::Send { text, .. } => {
                    let sent: Value = serde_json::from_str(&text).unwrap();
                    match sent["payload"]["call"].as_u64() {
                        Some(call) => self.asked.push((sent["id"].clone(), call)),
                        // The sign-in and the keepalive.
                        None => greetings.push(json!({ "id": sent["id"], S::OK: true, S::BODY: {} })),
                    }
                }
                Effect::Output(output) => {
                    if let Some(call) = S::ended(&output) {
                        prop_assert!(self.open.remove(&call).is_some(), "request {} ended twice", call);
                        ended.push(call);
                    }
                }
                Effect::Close { .. } | Effect::Sign { .. } | Effect::WakeAt(_) => {}
            }
        }
        for greeting in greetings {
            ended.extend(self.frame(&greeting)?);
        }
        Ok(ended)
    }

    fn frame(&mut self, frame: &Value) -> Result<Vec<CallId>, TestCaseError> {
        self.client(Event::Socket(SocketEvent::Text(self.socket.unwrap(), frame.to_string())))
    }

    fn opened(&mut self) -> Result<(), TestCaseError> {
        self.client(Event::Socket(SocketEvent::Opened(self.socket.unwrap())))?;
        Ok(())
    }

    fn answer(&mut self, id: &Value, answer: &Answer) -> Result<Vec<CallId>, TestCaseError> {
        let mut frame = Map::from_iter([("id".to_owned(), id.clone())]);
        let more = S::MORE.iter().copied().zip(&answer.more);
        for (name, value) in [(S::OK, &answer.ok), (S::BODY, &answer.body)].into_iter().chain(more) {
            if let Some(value) = value {
                frame.insert(name.to_owned(), value.clone());
            }
        }
        self.frame(&Value::Object(frame))
    }

    fn step(&mut self, step: &Step) -> Result<(), TestCaseError> {
        match step {
            Step::Ask { ledgered, raw } => {
                self.next += 1;
                self.open.insert(self.next, *ledgered);
                let ended = self.client(Event::Command(S::call(self.next, *ledgered, *raw)))?;
                prop_assert!(ended.is_empty());
            }
            Step::Answer(which, answer) if !self.asked.is_empty() => {
                let (id, call) = self.asked.remove(which.index(self.asked.len()));
                let running = answer.ok == Some(json!(true)) && answer.body.as_ref().is_some_and(|body| body["receipt"] == "in_progress");
                let goes_on = running && self.open[&call];
                let ended = self.answer(&id, answer)?;
                prop_assert_eq!(ended, if goes_on { vec![] } else { vec![call] }, "after {:?}", answer);
                self.answered.push(id);
            }
            Step::Again(which, answer) if !self.answered.is_empty() => {
                let id = which.get(&self.answered).clone();
                prop_assert!(self.answer(&id, answer)?.is_empty(), "an answer that came twice");
            }
            Step::Answer(..) | Step::Again(..) => {}
            Step::Drop => {
                let lost: Vec<CallId> = self.open.iter().filter(|(_, ledgered)| !**ledgered).map(|(call, _)| *call).collect();
                self.asked.clear();
                self.answered.clear();
                let mut ended = self.client(Event::Socket(SocketEvent::Closed { socket: self.socket.unwrap(), code: Some(1006) }))?;
                ended.sort_unstable();
                prop_assert_eq!(ended, lost, "what can't go out again ends with the connection");
                self.now += 100.0;
                self.client(Event::Tick)?;
                self.opened()?;
            }
            Step::Wait => {
                self.now += 2.0;
                self.client(Event::Tick)?;
            }
        }
        Ok(())
    }

    fn run(steps: &[Step], rest: &Answer) -> Result<(), TestCaseError> {
        let mut world = Self::new()?;
        for step in steps {
            world.step(step)?;
        }
        // The host is done with all of them.
        world.step(&Step::Wait)?;
        let mut asked: Vec<CallId> = world.asked.iter().map(|(_, call)| *call).collect();
        asked.sort_unstable();
        prop_assert_eq!(asked, world.open.keys().copied().collect::<Vec<_>>(), "the host has what the app waits for, once");
        let rest = Answer { body: None, ..rest.clone() };
        for (id, _) in std::mem::take(&mut world.asked) {
            world.answer(&id, &rest)?;
        }
        prop_assert!(world.open.is_empty(), "{:?} still wait after {:?}", world.open, rest);
        Ok(())
    }
}

proptest! {
    #[test]
    fn each_request_ends_once_whatever_the_host_answers(steps in prop::collection::vec(step(), 1..30), rest in answer()) {
        World::<Ws>::run(&steps, &rest)?;
    }

    #[test]
    fn each_terminal_request_ends_once_whatever_the_host_answers(steps in prop::collection::vec(step(), 1..30), rest in answer()) {
        World::<Terminal>::run(&steps, &rest)?;
    }
}
