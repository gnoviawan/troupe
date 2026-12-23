//! Property for the `/ws` machine's background ceiling (#3012, P1.3ao), from 1b48f3372
//! (#2994): a hidden page's throttled timers met the host's 75 s watchdog. The host waits up
//! to 5 minutes for a socket whose last frame was `background`, but any other frame ends that
//! wait, the keepalive ping included, and Rune never sent `background` at all. Now a hidden
//! page tells the host, and every step that puts frames on the live socket ends them with
//! `background`.
//!
//! Each case plays the host through a random run on the machine:
//! - the page hidden or shown;
//! - ticks after gaps of up to 90 s, which ping, probe, fail and reconnect;
//! - host heartbeats;
//! - requests and subscribes;
//! - the socket dropping;
//! - a new socket opening and authenticating.
//!
//! After every step, on the frames the machine sent:
//! - while the page is hidden and the link is live, the last frame on the live socket is
//!   `background`;
//! - a hidden page sends at most one `background`, and a shown page none;
//! - showing the page sends `foreground` once on a live socket, and only then;
//! - every lifecycle frame goes to the live socket;
//! - the machine's visibility is what the page last said, on a live link or not.

use std::cell::Cell;

use proptest::prelude::*;
use proptest::test_runner::TestRunner;
use rune_core::machine::Attempt;
use serde_json::{Value, json};
use troupe_protocol::ws::WsRequestType;

use crate::cursor::Cursor;
use crate::machine::{Effect, Event, Machine, SocketEvent};
use crate::reconnect_tests::config;
use crate::ws::{Command, WsClient};

#[derive(Clone, Debug)]
enum Step {
    /// The clock moves this many tenths of a second, then the timer fires.
    Tick(u32),
    Heartbeat,
    Visibility(bool),
    Call,
    Subscribe,
    /// The current socket drops.
    Drop,
    /// The socket the machine last opened finishes its upgrade.
    Opened,
    /// The host answers the last `authenticate` on the current socket.
    Authenticated,
}

fn step() -> impl Strategy<Value = Step> {
    prop_oneof![
        4 => prop_oneof![4 => 0u32..=400, 1 => 300u32..=900].prop_map(Step::Tick),
        2 => Just(Step::Heartbeat),
        2 => any::<bool>().prop_map(Step::Visibility),
        2 => Just(Step::Call),
        1 => Just(Step::Subscribe),
        1 => Just(Step::Drop),
        2 => Just(Step::Opened),
        2 => Just(Step::Authenticated),
    ]
}

struct Host {
    client: WsClient,
    now: f64,
    socket: Option<Attempt>,
    /// Every frame sent, with its socket.
    sent: Vec<(Attempt, Value)>,
    calls: u64,
    sessions: u64,
}

impl Host {
    fn step(&mut self, event: Event<Command>) {
        for effect in self.client.step(event, self.now) {
            match effect {
                Effect::Open { socket, .. } => self.socket = Some(socket),
                Effect::Send { socket, text } => {
                    let frame = serde_json::from_str(&text).expect("a JSON frame");
                    self.sent.push((socket, frame));
                }
                _ => {}
            }
        }
    }

    fn connect(&mut self) {
        self.step(Event::Start);
        self.play(&Step::Opened);
        self.play(&Step::Authenticated);
        assert!(self.client.link().live().is_some(), "the link went live");
    }

    fn play(&mut self, step: &Step) {
        let socket = self.socket;
        match step {
            Step::Tick(tenths) => {
                self.now += f64::from(*tenths) / 10.0;
                self.step(Event::Tick);
            }
            Step::Heartbeat => {
                if let Some(s) = socket {
                    let text = json!({ "type": "heartbeat" }).to_string();
                    self.step(Event::Socket(SocketEvent::Text(s, text)));
                }
            }
            Step::Visibility(hidden) => {
                self.step(Event::Command(Command::Visibility { hidden: *hidden }))
            }
            Step::Call => {
                self.calls += 1;
                self.step(Event::Command(Command::Call {
                    call: self.calls,
                    kind: WsRequestType::ListPersistedSessions,
                    payload: json!({}),
                    ledgered: false,
                }));
            }
            Step::Subscribe => {
                self.sessions += 1;
                self.step(Event::Command(Command::Subscribe {
                    session_id: format!("s{}", self.sessions),
                    cursor: Cursor::default(),
                }));
            }
            Step::Drop => {
                if let Some(s) = socket {
                    self.step(Event::Socket(SocketEvent::Closed {
                        socket: s,
                        code: Some(1006),
                    }));
                }
            }
            Step::Opened => {
                if let Some(s) = socket {
                    self.step(Event::Socket(SocketEvent::Opened(s)));
                }
            }
            Step::Authenticated => {
                let Some(s) = socket else { return };
                let Some(id) = self
                    .sent
                    .iter()
                    .rev()
                    .find(|(on, f)| *on == s && f["type"] == "authenticate")
                    .map(|(_, f)| f["id"].clone())
                else {
                    return;
                };
                let reply = json!({ "id": id, "ok": true, "payload": { "historyMode": "server" } });
                self.step(Event::Socket(SocketEvent::Text(s, reply.to_string())));
            }
        }
    }
}

fn kind(frame: &Value) -> &str {
    frame["type"].as_str().unwrap_or_default()
}

/// One run, checked after every step. Returns how many steps ended hidden and live.
fn check(steps: &[Step]) -> Result<u32, TestCaseError> {
    let mut host = Host {
        client: WsClient::new(config()),
        now: 0.0,
        socket: None,
        sent: Vec::new(),
        calls: 0,
        sessions: 0,
    };
    host.connect();
    // What the page last said, kept apart from what the machine believes.
    let mut hidden = false;
    let mut hidden_and_live = 0;
    for (i, step) in steps.iter().enumerate() {
        let hidden_before = hidden;
        if let Step::Visibility(now) = step {
            hidden = *now;
        }
        let live_before = host.client.link().live();
        let mark = host.sent.len();
        host.play(step);
        let live = host.client.link().live();
        let new = &host.sent[mark..];
        let kinds: Vec<&str> = new.iter().map(|(_, f)| kind(f)).collect();
        let at = format!("step {i} ({step:?}) sent {kinds:?}; run {steps:?}");
        prop_assert_eq!(host.client.link().hidden(), hidden, "{}", at);

        let count = |want: &str| kinds.iter().filter(|k| **k == want).count();
        let shown_live = hidden_before && !hidden && live_before.is_some();
        prop_assert_eq!(count("foreground"), usize::from(shown_live), "{}", at);
        prop_assert!(count("background") <= usize::from(hidden), "{}", at);
        for (on, frame) in new {
            if matches!(kind(frame), "background" | "foreground") {
                prop_assert_eq!(
                    Some(*on),
                    live,
                    "a lifecycle frame off the live socket: {}",
                    at
                );
            }
        }
        if let (true, Some(live)) = (hidden, live) {
            let last = host
                .sent
                .iter()
                .rev()
                .find(|(on, _)| *on == live)
                .map(|(_, f)| kind(f));
            prop_assert_eq!(last, Some("background"), "{}", at);
            hidden_and_live += 1;
        }
    }
    Ok(hidden_and_live)
}

#[test]
fn a_hidden_page_ends_every_send_with_background() {
    let mut runner = TestRunner::new(ProptestConfig {
        cases: 256,
        source_file: Some(file!()),
        ..ProptestConfig::default()
    });
    let reached = Cell::new(0);
    runner
        .run(&proptest::collection::vec(step(), 0..40), |steps| {
            reached.set(reached.get() + check(&steps)?);
            Ok(())
        })
        .unwrap_or_else(|failure| panic!("{failure}"));
    // One run may never be hidden and live, but the whole test must be, or it checks nothing.
    assert!(reached.get() > 0, "no step ended hidden and live");
}
