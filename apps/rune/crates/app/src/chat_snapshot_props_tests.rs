//! Prompts whose replies get lost and snapshots that replace the transcript, against a host that
//! logs what it takes and answers a resent turn with a receipt.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use client::link::Status;
use client::ws::{Command, Output};
use proptest::prelude::*;
use proptest::test_runner::TestCaseError;
use serde_json::{Value, json};
use troupe_protocol::ws::{SessionSnapshotEvent, WsError, WsEvent, WsEventType, WsRequestType};

use crate::State;
use crate::composer::Host;

const CHAT: &str = "chat-1";

#[derive(Clone, Debug)]
enum Step {
    /// The user sends a message; a busy chat queues it.
    Send,
    /// The host takes the oldest prompt on the wire: its reply may get lost.
    Take { lost: bool },
    /// The prompt or its reply is lost with the socket, which comes back.
    Drop { taken: bool },
    /// The host refuses the oldest prompt.
    Refuse,
    /// Another device sends a message, if the agent is free.
    OtherDevice,
    /// The agent answers and its turn ends.
    Finish,
    /// The client misses what the host logs from here on, until the next snapshot.
    Miss,
    /// The host sends its whole log.
    Snapshot,
    /// Seconds pass: resends come due.
    Wait(u8),
}

fn step() -> impl Strategy<Value = Step> {
    prop_oneof![
        4 => Just(Step::Send),
        4 => any::<bool>().prop_map(|lost| Step::Take { lost }),
        2 => any::<bool>().prop_map(|taken| Step::Drop { taken }),
        1 => Just(Step::Refuse),
        2 => Just(Step::OtherDevice),
        4 => Just(Step::Finish),
        2 => Just(Step::Miss),
        3 => Just(Step::Snapshot),
        3 => (1..20u8).prop_map(Step::Wait),
    ]
}

struct Prompt {
    call: u64,
    turn: String,
    content: Value,
}

struct World {
    s: State,
    log: Vec<WsEvent>,
    /// The turn the agent works on.
    running: Option<String>,
    /// Every turn the host took.
    taken: BTreeSet<String>,
    wire: VecDeque<Prompt>,
    /// How often each turn was sent.
    sent: BTreeMap<String, usize>,
    seen: usize,
    missing: bool,
    /// Each message, and whether the host refused it.
    messages: BTreeMap<String, bool>,
}

fn error(code: &str) -> WsError {
    WsError { code: code.into(), message: code.into(), details: None }
}

impl World {
    fn new() -> World {
        let mut s = crate::tests::loaded();
        s.install_new_chat(CHAT, "agent-1");
        s.session.chat.loaded.insert(CHAT.into());
        World { seen: s.session.sync.sent.len(), s, log: Vec::new(), running: None, taken: BTreeSet::new(), wire: VecDeque::new(), sent: BTreeMap::new(), missing: false, messages: BTreeMap::new() }
    }

    fn record(&mut self, kind: WsEventType, mut payload: Value) {
        payload["agentId"] = json!("agent-1");
        payload["sessionId"] = json!(CHAT);
        let event = WsEvent { sid: Some(CHAT.into()), seq: self.log.len() as u64 + 1, kind, payload };
        self.log.push(event.clone());
        if !self.missing {
            self.s.apply(Output::Event(event));
        }
    }

    /// The host gets a prompt: it logs a new turn, and knows one it took before.
    fn take(&mut self, prompt: &Prompt) -> Result<Option<Value>, WsError> {
        if self.taken.contains(&prompt.turn) {
            return Ok(Some(json!({ "receipt": "accepted" })));
        }
        if self.running.is_some() {
            return Err(error("ACP_TURN_IN_PROGRESS"));
        }
        self.taken.insert(prompt.turn.clone());
        self.running = Some(prompt.turn.clone());
        self.record(WsEventType::UserPrompt, json!({ "turnId": prompt.turn, "content": prompt.content }));
        Ok(Some(json!({ "receipt": "accepted" })))
    }

    fn queued(&self) -> String {
        self.s.session.chat.acp.prompt_queues.get(CHAT).map(|queue| json!(queue).to_string()).unwrap_or_default()
    }

    fn refuse(&mut self, prompt: &Prompt) {
        let text = prompt.content.to_string();
        *self.messages.iter_mut().find(|(message, _)| text.contains(*message)).expect("one of them").1 = true;
    }

    /// This client's messages as the timeline sorts them.
    fn order(&self) -> Vec<String> {
        let mut shown: Vec<_> = self.s.session.chat.acp.messages[CHAT].iter().filter(|message| message.id.starts_with("turn:") && !message.id.starts_with("turn:other")).collect();
        shown.sort_by(|a, b| a.seq.expect("a seq").total_cmp(&b.seq.expect("a seq")));
        shown.into_iter().map(|message| message.id.clone()).collect()
    }

    fn snapshot(&mut self) {
        self.missing = false;
        let last = self.log.len() as u64;
        self.s.apply(Output::Snapshot(SessionSnapshotEvent {
            session_id: CHAT.into(),
            watermark: last,
            head_seq: last,
            log_epoch: "e".into(),
            events: self.log.clone(),
            pending_permissions: None,
            pending_questions: None,
            pending_elicitations: None,
            pending_mcp_installs: None,
            pending_consents: None,
            comu_state: None,
        }));
    }

    fn step(&mut self, step: &Step) -> Result<(), TestCaseError> {
        match step {
            Step::Send => {
                let text = format!("message-{};", self.messages.len());
                let host = Host::Chat(CHAT.into());
                self.s.draft_mut(&host).edit.insert(&text);
                self.s.composer_send(&host);
                self.messages.insert(text, false);
            }
            Step::Take { lost } => {
                if let Some(prompt) = self.wire.pop_front() {
                    let result = self.take(&prompt);
                    if result.is_err() && !lost && self.sent[&prompt.turn] > 1 {
                        // A busy host fails a resent prompt; it queues a new one again.
                        self.refuse(&prompt);
                    }
                    let result = if *lost { Err(error("closed")) } else { result };
                    self.s.apply(Output::Reply { call: prompt.call, result });
                }
            }
            Step::Drop { taken } => {
                self.s.apply(Output::Status(Status::Reconnecting { tries: 1, delay_s: 1.0 }));
                for (at, prompt) in std::mem::take(&mut self.wire).into_iter().enumerate() {
                    if *taken && at == 0 {
                        self.missing |= !self.taken.contains(&prompt.turn);
                        let _ = self.take(&prompt);
                    }
                    self.s.apply(Output::Reply { call: prompt.call, result: Err(error("closed")) });
                }
                self.s.apply(Output::Status(Status::Live));
            }
            Step::Refuse => {
                if let Some(prompt) = self.wire.pop_front() {
                    let known = self.taken.contains(&prompt.turn);
                    let result = if known { Ok(Some(json!({ "receipt": "accepted" }))) } else { Err(error("refused")) };
                    if !known {
                        self.refuse(&prompt);
                    }
                    self.s.apply(Output::Reply { call: prompt.call, result });
                }
            }
            Step::OtherDevice => {
                if self.running.is_none() {
                    let turn = format!("other-{}", self.log.len());
                    self.running = Some(turn.clone());
                    self.record(WsEventType::UserPrompt, json!({ "turnId": turn, "content": [{ "type": "text", "text": turn }] }));
                }
            }
            Step::Finish => {
                if let Some(turn) = self.running.take() {
                    self.record(WsEventType::MessageChunk, json!({ "role": "agent", "content": { "type": "text", "text": format!("reply to {turn};") } }));
                    self.record(WsEventType::PromptComplete, json!({ "turnId": turn, "stopReason": "end_turn" }));
                }
            }
            Step::Miss => self.missing = true,
            Step::Snapshot => {
                let before = self.order();
                let queued = self.queued();
                self.snapshot();
                let after = self.order();
                prop_assert!(self.running.is_none() || self.queued() == queued, "the queue waits for the turn that runs");
                let stayed: Vec<_> = after.iter().filter(|id| before.contains(id)).collect();
                prop_assert_eq!(stayed, before.iter().filter(|id| after.contains(id)).collect::<Vec<_>>(), "the order of this client's messages");
            }
            Step::Wait(seconds) => {
                self.s.now += f64::from(*seconds);
                self.s.fire_retries(self.s.now);
            }
        }
        self.s.flush_chat();
        self.collect()?;
        if !self.missing {
            let acp = &self.s.session.chat.acp;
            let waits = !self.wire.is_empty() || acp.prompt_command_states.contains_key(CHAT);
            let active = acp.sessions[CHAT].active_turn;
            prop_assert!(active || self.running.is_none(), "a turn runs, and the chat shows as idle");
            prop_assert!(!active || self.running.is_some() || waits, "nothing runs, and the chat shows as busy");
        }
        if matches!(step, Step::Snapshot) && self.wire.iter().any(|prompt| !self.taken.contains(&prompt.turn)) {
            prop_assert!(self.s.session.chat.acp.sessions[CHAT].active_turn, "a prompt is on its way");
        }
        Ok(())
    }

    fn collect(&mut self) -> Result<(), TestCaseError> {
        for command in &self.s.session.sync.sent[self.seen..] {
            if let Command::Call { call, kind: WsRequestType::SendPrompt, payload, .. } = command {
                let turn: String = payload["turnId"].as_str().expect("a turn").into();
                *self.sent.entry(turn.clone()).or_default() += 1;
                self.wire.push_back(Prompt { call: *call, turn, content: payload["content"].clone() });
            }
        }
        self.seen = self.s.session.sync.sent.len();
        let acp = &self.s.session.chat.acp;
        let shown: String = acp.messages[CHAT].iter().map(|message| json!(message.blocks).to_string()).collect();
        let queued = self.queued();
        for message in self.messages.keys() {
            let (shown, queued) = (shown.matches(message.as_str()).count(), queued.contains(message.as_str()));
            prop_assert_eq!(shown + usize::from(queued), 1, "{} shows {} times, queued {}", message, shown, queued);
            let logged = self.log.iter().filter(|event| event.kind == WsEventType::UserPrompt && event.payload.to_string().contains(message.as_str())).count();
            prop_assert!(logged <= 1, "{} was run {} times", message, logged);
        }
        Ok(())
    }
}

/// The first message fails while another device's turn runs, and the second waits in the queue. The
/// snapshot that shows that turn as over sends the second, which goes below the first.
#[test]
fn a_refused_message_stays_above_the_one_the_queue_sends_next() -> Result<(), TestCaseError> {
    use Step::{Drop, Finish, Miss, OtherDevice, Refuse, Send, Snapshot, Take};
    let mut world = World::new();
    let steps = [Miss, Send, OtherDevice, Snapshot, Send, Miss, Drop { taken: false }, Send, Finish, Refuse];
    for step in &steps {
        world.step(step)?;
    }
    world.step(&Snapshot)?;
    let order = world.order();
    let acp = &world.s.session.chat.acp;
    let texts: Vec<String> = order
        .iter()
        .map(|id| json!(acp.messages[CHAT].iter().find(|message| message.id == *id).expect("it shows").blocks).to_string())
        .collect();
    prop_assert_eq!(texts.len(), 2, "{:?}", texts);
    prop_assert!(texts[0].contains("message-0;") && texts[1].contains("message-1;"), "{:?}", texts);
    prop_assert!(acp.sessions[CHAT].last_error.clone().flatten().is_none(), "the refused message is not the last one");
    for step in &[OtherDevice, Finish, Take { lost: false }, Snapshot] {
        world.step(step)?;
    }
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 512, ..ProptestConfig::default() })]

    /// Whatever is lost and whenever a snapshot comes: each message the user sent shows once (in
    /// the chat or its queue), runs at most once, and in the end has run, unless it was refused or waits in the queue
    /// after a refusal.
    #[test]
    fn a_message_shows_once_and_runs_once(steps in prop::collection::vec(step(), 1..40)) {
        let mut world = World::new();
        for step in &steps {
            world.step(step)?;
        }
        world.step(&Step::Snapshot)?;
        for _ in 0..world.messages.len() + 2 {
            world.step(&Step::Wait(20))?;
            while !world.wire.is_empty() {
                world.step(&Step::Take { lost: false })?;
            }
            world.step(&Step::Finish)?;
        }
        prop_assert!(!world.s.session.chat.acp.sessions[CHAT].active_turn, "nothing runs any more");
        let any_refused = world.messages.values().any(|refused| *refused);
        let queued = world.queued();
        for (message, refused) in &world.messages {
            let ran = world.log.iter().any(|event| event.kind == WsEventType::UserPrompt && event.payload.to_string().contains(message.as_str()));
            // After a refusal the queue waits for the user.
            let waits = any_refused && queued.contains(message.as_str());
            prop_assert!(ran != (*refused || waits), "{message}: ran {ran}, refused {refused}, waits {waits}");
        }
    }
}

/// The queue moves on in the middle of a snapshot, whose log doesn't have the refused message (found by
/// the property above).
#[test]
fn a_refused_message_stays_above_the_one_the_queue_sends() {
    let mut world = World::new();
    for step in [Step::Send, Step::Send, Step::Refuse, Step::Miss, Step::OtherDevice, Step::Snapshot, Step::Miss, Step::Finish, Step::Snapshot] {
        world.step(&step).expect("a step");
    }
    let shown: Vec<_> = world.order().iter().map(|id| {
        let messages = &world.s.session.chat.acp.messages[CHAT];
        messages.iter().find(|message| message.id == *id).expect("it is shown").blocks[0]["text"].clone()
    }).collect();
    assert_eq!(shown, ["message-0;", "message-1;"]);
}
