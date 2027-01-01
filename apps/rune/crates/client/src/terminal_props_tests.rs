//! Property for the output of one terminal over a bad connection. The test plays the host: it numbers the chunks, keeps only
//! the last ones, loses some on the way, answers late and drops the connection (`src-tauri/src/web/terminal_ws.rs`). It is an
//! older host, or one that sends output as base64 when it is asked for that, and it is updated between two connections.

use std::collections::VecDeque;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use proptest::prelude::*;
use rune_core::machine::Attempt;
use serde_json::{Value, json};

use crate::machine::{Effect, Event, Machine, SocketEvent};
use crate::reconnect_tests::config;
use crate::terminal::{Command, Output, TerminalClient};

/// The chunks the host keeps.
const KEPT: usize = 6;

#[derive(Clone, Debug)]
enum Step {
    /// The program prints.
    Print,
    /// It prints more than the host can pass on: these chunks don't go out, and the host says that some are missing.
    Lose(usize),
    /// The host takes up the oldest attach: the replay goes out, and new output follows it.
    Replay,
    /// It answers that attach.
    Answer,
    /// The next frames reach the client.
    Deliver(usize),
    /// The connection dies, with all that is on it, and a new one opens. Whether that host knows base64.
    Reconnect(bool),
}

fn step() -> impl Strategy<Value = Step> {
    prop_oneof![
        5 => Just(Step::Print),
        2 => (1..9_usize).prop_map(Step::Lose),
        3 => Just(Step::Replay),
        3 => Just(Step::Answer),
        6 => (1..5_usize).prop_map(Step::Deliver),
        1 => any::<bool>().prop_map(Step::Reconnect),
    ]
}

struct World {
    client: TerminalClient,
    now: f64,
    socket: Option<Attempt>,
    /// The last chunk the program printed. Chunk n reads "n;".
    head: u64,
    /// The connection passes new output on.
    attached: bool,
    /// The host knows base64, and the attach it took up last asked for it.
    knows_base64: bool,
    base64: bool,
    /// Attaches the host has not taken up: their id, where the client stands, and whether it asks for base64.
    asked: VecDeque<(Value, u64, bool)>,
    /// The attach whose replay is out and whose answer isn't.
    replayed: Option<Value>,
    /// Frames on their way to the client. A replay comes with its first chunk.
    wire: VecDeque<(Value, Option<u64>)>,
    /// Attaches the client waits for.
    waiting: usize,
    /// The last chunk on the client's screen.
    shown: u64,
}

fn chunk(seq: u64) -> Vec<u8> {
    format!("{seq};").into_bytes()
}

impl World {
    fn new(knows_base64: bool) -> Self {
        let client = TerminalClient::new(config());
        let (asked, wire) = (VecDeque::new(), VecDeque::new());
        let mut world =
            Self { client, now: 0.0, socket: None, head: 0, attached: false, knows_base64, base64: false, asked, replayed: None, wire, waiting: 0, shown: 0 };
        world.client(Event::Start, None);
        world.open();
        world.client(Event::Command(Command::Attach { terminal_id: "t".into(), claim: "c".into(), log_epoch: None, last_seq: 0 }), None);
        world
    }

    /// The oldest chunk the host still has.
    fn oldest(&self) -> u64 {
        self.head.saturating_sub(KEPT as u64) + 1
    }

    fn client(&mut self, event: Event<Command>, first: Option<u64>) {
        for effect in self.client.step(event, self.now) {
            match effect {
                Effect::Open { socket, .. } => self.socket = Some(socket),
                Effect::Send { text, .. } => {
                    let sent: Value = serde_json::from_str(&text).unwrap();
                    match sent["type"].as_str().unwrap() {
                        "attach" => {
                            self.waiting += 1;
                            assert!(self.waiting <= 1, "two attaches are on their way");
                            let base64 = sent["payload"]["output"] == "base64";
                            self.asked.push_back((sent["id"].clone(), sent["payload"]["lastSeq"].as_u64().unwrap(), base64));
                        }
                        "authenticate" => self.wire.push_back((json!({ "id": sent["id"], "success": true, "data": {} }), None)),
                        other => panic!("{other}"),
                    }
                }
                Effect::Output(Output::Data { bytes, .. }) => self.show(&bytes, None),
                Effect::Output(Output::Replay { bytes, gap, reset, .. }) => {
                    assert!(!reset);
                    self.show(&bytes, first.filter(|_| gap));
                }
                Effect::Output(Output::Lost { .. }) => panic!("lost"),
                Effect::Output(_) | Effect::Close { .. } | Effect::Sign { .. } | Effect::WakeAt(_) => {}
            }
        }
    }

    /// The text comes right after what is on screen, or after chunks that the host no longer had (`first` is its oldest).
    fn show(&mut self, bytes: &[u8], first: Option<u64>) {
        let text = String::from_utf8(bytes.to_vec()).unwrap();
        for seq in text.split_terminator(';').map(|n| n.parse::<u64>().unwrap()) {
            let next = (self.shown + 1).max(first.unwrap_or(0));
            assert_eq!(seq, next, "chunk {seq} came after {}", self.shown);
            self.shown = seq;
        }
    }

    /// The `type` of a message with output, and a chunk as it is written there.
    fn kind(&self, name: &str) -> String {
        if self.base64 { format!("{name}_base64") } else { name.to_owned() }
    }

    fn written(&self, seq: u64) -> Value {
        if self.base64 { json!(STANDARD.encode(chunk(seq))) } else { json!(chunk(seq)) }
    }

    fn open(&mut self) {
        self.client(Event::Socket(SocketEvent::Opened(self.socket.unwrap())), None);
        self.deliver(1);
    }

    fn deliver(&mut self, frames: usize) {
        for _ in 0..frames {
            let Some((frame, first)) = self.wire.pop_front() else { return };
            if frame["data"]["attached"] == true {
                self.waiting -= 1;
            }
            self.client(Event::Socket(SocketEvent::Text(self.socket.unwrap(), frame.to_string())), first);
        }
    }

    fn step(&mut self, step: &Step) {
        match step {
            Step::Print => {
                self.head += 1;
                if self.attached {
                    let data = json!({ "type": self.kind("data"), "terminalId": "t", "seq": self.head, "data": self.written(self.head) });
                    self.wire.push_back((data, None));
                }
            }
            Step::Lose(chunks) => {
                let last = self.head;
                self.head += *chunks as u64;
                if self.attached {
                    self.wire.push_back((json!({ "type": "gap", "terminalId": "t", "lastSeq": last }), None));
                }
            }
            Step::Replay => {
                if self.replayed.is_some() {
                    return;
                }
                let Some((id, last, asks)) = self.asked.pop_front() else { return };
                self.base64 = self.knows_base64 && asks;
                let first = self.oldest();
                let chunks: Vec<Value> = (first.max(last + 1)..=self.head).map(|seq| json!({ "seq": seq, "data": self.written(seq) })).collect();
                let replay = json!({
                    "type": self.kind("replay"), "terminalId": "t", "chunks": chunks, "gap": last + 1 < first, "reset": false,
                    "logEpoch": "e", "latestSeq": self.head,
                    "snapshot": { "cwd": null, "gitBranch": null, "gitStatus": null, "exitCode": null, "exited": false }
                });
                self.wire.push_back((replay, Some(first)));
                self.attached = true;
                self.replayed = Some(id);
            }
            Step::Answer => {
                if let Some(id) = self.replayed.take() {
                    self.wire.push_back((json!({ "id": id, "success": true, "data": { "attached": true } }), None));
                }
            }
            Step::Deliver(frames) => self.deliver(*frames),
            Step::Reconnect(knows_base64) => {
                self.knows_base64 = *knows_base64;
                self.wire.clear();
                self.asked.clear();
                (self.replayed, self.attached, self.waiting) = (None, false, 0);
                self.client(Event::Socket(SocketEvent::Closed { socket: self.socket.unwrap(), code: Some(1006) }), None);
                self.now += 120.0;
                self.client(Event::Tick, None);
                self.open();
            }
        }
    }
}

proptest! {
    /// What a program printed must be on screen, in order and once, however bad the connection was. Only what the host no longer
    /// has may be missing. And one request for the missing part is enough: each answer can be 256 KiB.
    #[test]
    fn a_terminal_shows_all_the_host_still_has_in_order_and_once(steps in prop::collection::vec(step(), 1..80), knows_base64 in any::<bool>()) {
        let mut world = World::new(knows_base64);
        for step in &steps {
            world.step(step);
        }
        // The connection gets better and the program is quiet.
        while !world.wire.is_empty() || !world.asked.is_empty() || world.replayed.is_some() {
            for step in [Step::Replay, Step::Answer, Step::Deliver(100)] {
                world.step(&step);
            }
        }
        prop_assert_eq!(world.shown, world.head, "the end of the output is missing");
    }
}
