//! A chat that is loaded again from the host while it goes on. The rule: what comes after a load is
//! shown after everything that was loaded, in the order it came. If it broke, a new answer would
//! stand in the middle of the chat after a reconnect, or above the question.

use proptest::prelude::*;
use proptest::sample::Index;
use proptest::test_runner::TestCaseError;
use serde_json::{Value, json};

use super::types::SessionStatus;
use super::{Env, Event, State, js, step as apply};
use crate::Ids;

const S: &str = "s1";

struct Counter(u64);

impl Ids for Counter {
    fn next_id(&mut self) -> String {
        self.0 += 1;
        format!("id-{}", self.0)
    }
}

/// What the host's log has a record of.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Prompt,
    Steer,
    Answer,
    Tool,
    /// A line of a subagent, which stands in the card of the last tool.
    Subagent,
}

/// What an old or damaged payload leaves out.
#[derive(Clone, Copy, Debug)]
struct Without {
    /// The number of each third record.
    some_seqs: bool,
    /// The number that the log ends at.
    last_seq: bool,
}

#[derive(Clone, Debug)]
enum Step {
    /// Records that this client gets as they come. Its own prompts come back to it like that too.
    Live(Kind),
    /// A record this client misses, and numbers given to things that are not shown.
    Missed(Kind, u8),
    /// The chat is loaded again: its end, from one of the records on.
    Load(Index, Without),
    /// The host starts a new log, with numbers from 1 on, and the client loads it.
    NewLog,
    /// Another chat is loaded, with a short log. All chats share the client's own count.
    OtherChat,
}

fn kind() -> impl Strategy<Value = Kind> {
    prop::sample::select(&[Kind::Prompt, Kind::Steer, Kind::Answer, Kind::Tool, Kind::Subagent][..])
}

fn step() -> impl Strategy<Value = Step> {
    let without = (prop::bool::weighted(0.3), prop::bool::weighted(0.3)).prop_map(|(some_seqs, last_seq)| Without { some_seqs, last_seq });
    prop_oneof![
        8 => kind().prop_map(Step::Live),
        3 => (kind(), 0..40_u8).prop_map(|(kind, gap)| Step::Missed(kind, gap)),
        3 => (any::<Index>(), without).prop_map(|(from, without)| Step::Load(from, without)),
        1 => Just(Step::NewLog),
        1 => Just(Step::OtherChat),
    ]
}

struct World {
    state: State,
    ids: Counter,
    /// The host's log: the number and the kind of each record. The number names it, with `log`.
    records: Vec<(u64, Kind)>,
    head: u64,
    log: u32,
}

impl World {
    fn new() -> Self {
        let mut world = World { state: State::default(), ids: Counter(0), records: Vec::new(), head: 0, log: 0 };
        world.load(0, Without { some_seqs: false, last_seq: false });
        world
    }

    fn record(&mut self, kind: Kind, gap: u8) {
        self.head += 1 + u64::from(gap);
        self.records.push((self.head, kind));
    }

    fn name(&self, seq: u64) -> String {
        format!("{}-{seq}", self.log)
    }

    /// The tool that a subagent's record at `seq` belongs to, if it is among the records from `from`.
    fn tool_of(&self, from: usize, seq: u64) -> Option<String> {
        let tool = self.records[from..].iter().rev().find(|(at, kind)| *at < seq && *kind == Kind::Tool);
        tool.map(|(at, _)| self.name(*at))
    }

    fn load(&mut self, from: usize, without: Without) {
        let (mut messages, mut calls) = (Vec::new(), Vec::<Value>::new());
        for (at, (seq, kind)) in self.records[from..].iter().enumerate() {
            let name = self.name(*seq);
            let mut row = match kind {
                Kind::Tool => json!({ "toolCallId": name, "title": name, "status": "completed" }),
                Kind::Subagent => json!({ "id": name, "text": name, "timestamp": 1 }),
                _ => {
                    let role = if *kind == Kind::Answer { "agent" } else { "user" };
                    let id = match kind {
                        Kind::Prompt => format!("turn:{name}"),
                        Kind::Steer => format!("steer:{name}"),
                        _ => name.clone(),
                    };
                    json!({ "id": id, "role": role, "blocks": [{ "type": "text", "text": name }], "streaming": false, "timestamp": 1 })
                }
            };
            if !(without.some_seqs && at % 3 == 1) {
                row["seq"] = json!(seq);
            }
            match kind {
                Kind::Tool => calls.push(row),
                Kind::Subagent => {
                    if let Some(call) = calls.last_mut() {
                        if call["subagentMessages"].is_null() {
                            call["subagentMessages"] = json!([]);
                        }
                        call["subagentMessages"].as_array_mut().expect("a list").push(row);
                    }
                }
                _ => messages.push(row),
            }
        }
        let mut metadata = json!({ "id": S, "agentId": "a", "cwd": "/w", "createdAt": 1, "status": "active", "logEpoch": self.log.to_string() });
        if !without.last_seq {
            metadata["lastSeq"] = json!(self.head);
        }
        let payload = json!({ "metadata": metadata, "messages": messages, "toolCalls": calls });
        assert!(self.state.install_history(S, &payload, from == 0, &mut Vec::new()).is_some(), "{payload}");
        // Its agent is back.
        self.state.sessions.get_mut(S).expect("the chat").status = SessionStatus::Active;
    }

    /// The numbers the client orders the chat by, of all it shows but the lines of subagents.
    fn places(&self) -> Vec<f64> {
        let messages = self.state.messages.get(S).into_iter().flatten().filter_map(|message| message.seq);
        let calls = self.state.tool_calls.get(S).into_iter().flatten().filter_map(|call| js::finite(call.get("seq")));
        messages.chain(calls).collect()
    }

    /// The numbers of all lines in the subagents' cards.
    fn lines(&self) -> Vec<f64> {
        let calls = self.state.tool_calls.get(S).into_iter().flatten();
        let lines = calls.filter_map(|call| call.get("subagentMessages")?.as_array()).flatten();
        lines.filter_map(|line| js::finite(line.get("seq"))).collect()
    }

    fn live(&mut self, kind: Kind) -> Result<(), TestCaseError> {
        self.record(kind, 0);
        let (seq, name) = (self.head, self.name(self.head));
        let text = json!({ "type": "text", "text": name });
        let event = match kind {
            Kind::Prompt => json!({ "_onUserPrompt": [{ "sessionId": S, "turnId": name, "content": [text] }, seq] }),
            Kind::Steer => json!({ "_onUserSteer": [{ "sessionId": S, "steerId": name, "content": [text] }, seq] }),
            Kind::Answer => json!({ "_onMessageChunk": [{ "sessionId": S, "role": "agent", "content": text, "messageId": name }, seq] }),
            Kind::Tool => json!({ "_onToolCall": [{ "sessionId": S, "toolCall": { "toolCallId": name, "title": name, "status": "pending" } }, seq] }),
            Kind::Subagent => {
                let Some(tool) = self.tool_of(0, seq) else { return Ok(()) };
                json!({ "_onMessageChunk": [{ "sessionId": S, "role": "agent", "content": text, "messageId": name, "parentToolCallId": tool }, seq] })
            }
        };
        let (before, lines) = (self.places(), self.lines());
        let event: Event = serde_json::from_value(event).expect("an event");
        let mut env = Env { now: 1_000.0, ids: &mut self.ids, server_history: true };
        apply(&mut self.state, event, &mut env);
        let (after, new_lines) = (self.places(), self.lines());
        // A subagent's tool can be out of the loaded part, and its line with it.
        if kind == Kind::Subagent {
            prop_assert_eq!(&after, &before, "a subagent's line moves nothing");
            prop_assert!(new_lines.len() <= lines.len() || new_lines.last() > lines.iter().copied().reduce(f64::max).as_ref(), "{:?} after {:?}", new_lines, lines);
            return Ok(());
        }
        prop_assert_eq!(after.len(), before.len() + 1, "{:?} {} is shown once", kind, name);
        let highest = |places: &[f64]| places.iter().copied().fold(f64::MIN, f64::max);
        let taken = highest(&before).max(highest(&lines));
        prop_assert!(highest(&after) > taken, "{:?} {} is shown among what was there: {:?} after {:?}", kind, name, after, before);
        Ok(())
    }

    fn step(&mut self, step: &Step) -> Result<(), TestCaseError> {
        match step {
            Step::Live(kind) => self.live(*kind)?,
            Step::Missed(kind, gap) => self.record(*kind, *gap),
            Step::Load(from, without) => {
                let from = if self.records.is_empty() { 0 } else { from.index(self.records.len()) };
                self.load(from, *without);
            }
            Step::OtherChat => {
                let metadata = json!({ "id": "s2", "agentId": "a", "cwd": "/w", "createdAt": 1, "status": "active", "lastSeq": 1 });
                let payload = json!({ "metadata": metadata, "messages": [], "toolCalls": [] });
                prop_assert!(self.state.install_history("s2", &payload, true, &mut Vec::new()).is_some());
            }
            Step::NewLog => {
                let kinds: Vec<Kind> = self.records.iter().map(|(_, kind)| *kind).collect();
                (self.log, self.head, self.records) = (self.log + 1, 0, Vec::new());
                for kind in kinds {
                    self.record(kind, 0);
                }
                self.load(0, Without { some_seqs: false, last_seq: false });
            }
        }
        Ok(())
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 160, ..ProptestConfig::default() })]

    #[test]
    fn what_comes_after_a_load_is_shown_after_it(steps in prop::collection::vec(step(), 1..40)) {
        let mut world = World::new();
        for step in &steps {
            world.step(step)?;
        }
    }
}
