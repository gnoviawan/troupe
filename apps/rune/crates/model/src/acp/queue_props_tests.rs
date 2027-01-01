//! Queued messages and "Send now" against a host that takes prompts, is busy, refuses them and
//! steers them into a running turn: no message is lost and none runs twice.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use proptest::prelude::*;
use proptest::sample::Index;
use proptest::test_runner::TestCaseError;
use serde_json::{Value, json};

use super::prompt::SendOptions;
use super::turn::TurnEnd;
use super::{Effect, Env, Event, State, step as apply};
use crate::Ids;

struct Counter(u64);

impl Ids for Counter {
    fn next_id(&mut self) -> String {
        self.0 += 1;
        format!("id-{}", self.0)
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) enum Steer {
    /// The agent takes it, if a turn runs.
    Take,
    /// It takes it, and the reply is lost; the bubble comes before or after that is known.
    Lose { bubble_first: bool },
    Unavailable,
    Fail,
}

#[derive(Clone, Debug)]
pub(super) enum Step {
    /// The user sends a message; a busy chat queues it.
    Send,
    /// The user presses "Send now" on a queued message.
    SendNow(Index),
    /// The host answers the oldest prompt: it takes it if no turn runs. Its reply can come
    /// after the end of the turn.
    Answer { refuse: bool, late: bool },
    /// The host answers one of the steers.
    Steer(usize, Steer),
    /// Another device starts a turn, if none runs.
    OtherDevice,
    /// The turn that runs ends.
    Finish,
    /// It ends, and another device starts one before this client has closed it.
    Handover,
    /// The retry timers run out.
    Wait,
}

pub(super) fn step() -> impl Strategy<Value = Step> {
    let steer = prop_oneof![
        3 => Just(Steer::Take),
        2 => any::<bool>().prop_map(|bubble_first| Steer::Lose { bubble_first }),
        1 => Just(Steer::Unavailable),
        1 => Just(Steer::Fail),
    ];
    prop_oneof![
        5 => Just(Step::Send),
        4 => any::<Index>().prop_map(Step::SendNow),
        5 => (prop::bool::weighted(0.15), prop::bool::weighted(0.25)).prop_map(|(refuse, late)| Step::Answer { refuse, late }),
        4 => (0..4usize, steer).prop_map(|(which, how)| Step::Steer(which, how)),
        1 => Just(Step::OtherDevice),
        4 => Just(Step::Finish),
        1 => Just(Step::Handover),
        2 => Just(Step::Wait),
    ]
}

pub(super) struct World {
    pub(super) state: State,
    ids: Counter,
    /// The turn the agent works on.
    pub(super) running: Option<String>,
    pub(super) prompts: VecDeque<(String, Vec<Value>)>,
    pub(super) steers: Vec<(String, Vec<Value>)>,
    timers: Vec<u64>,
    /// The deferred closes of turns that ended.
    ends: Vec<TurnEnd>,
    /// How often each message ran.
    ran: BTreeMap<String, usize>,
    /// Bubbles of turns the host refused: they stay, with an error.
    refused: BTreeSet<String>,
    /// A refusal leaves the rest of the queue to the user.
    waits: bool,
    /// The turn id of each prompt that went out. The host answers a second one with the first's outcome.
    command_ids: Vec<String>,
    /// The Stops the host got: the turn each named, and the ones that ran or were on their way.
    stops: Vec<(Option<String>, Vec<String>)>,
    /// Every turn that ran, also those of other devices.
    pub(super) started: BTreeSet<String>,
    /// The agent works on its own, outside a turn.
    pub(super) works: bool,
    /// The timers of prompts nobody confirmed, and how often the host was told to stop.
    pub(super) resends: Vec<u64>,
    pub(super) cancels: usize,
    /// The agent lives as long as the test, and every reply arrives: what [`World::check`] is about.
    pub(super) lives_on: bool,
}

impl World {
    pub(super) fn new(steers: bool) -> World {
        let state = serde_json::from_value(json!({
            "sessions": { "s1": {
                "id": "s1", "agentId": "agent-1", "cwd": "/work", "status": "active",
                "title": null, "activeTurn": false, "openTurnId": null, "createdAt": 1
            } },
            "messages": { "s1": [] }, "toolCalls": {}, "plans": {}, "commands": {},
            "commandsSeq": {}, "sessionUsage": {}, "sessionIndex": [{ "id": "s1" }],
            "pendingPermissions": {}, "pendingQuestions": {}, "pendingElicitations": {},
            "pendingBrowserConsents": {}, "agentStatus": { "agent-1": "connected" },
            "turnEndNotices": {}, "promptQueues": {}, "suppressQueueFlush": {},
            "agentOptionsCache": {}, "configToLiveAgent": {}, "activeSessionId": "s1",
            "preparedSessions": {}, "agentSwitches": {},
            "agents": { "agent-1": { "id": "agent-1", "capabilities": { "_meta": { "steering": { "supported": steers } } } } },
            "pendingSignIn": {}, "autoOpenBrowserUrl": {}, "launchingSessionIds": {},
            "discoveredSessions": {}, "book": { "seq": 0, "historyWatermarks": {} }
        }))
        .expect("a state");
        World {
            state,
            ids: Counter(0),
            running: None,
            prompts: VecDeque::new(),
            steers: Vec::new(),
            timers: Vec::new(),
            ends: Vec::new(),
            ran: BTreeMap::new(),
            refused: BTreeSet::new(),
            waits: false,
            command_ids: Vec::new(),
            stops: Vec::new(),
            started: BTreeSet::new(),
            works: false,
            resends: Vec::new(),
            cancels: 0,
            lives_on: true,
        }
    }

    pub(super) fn apply(&mut self, event: Event) {
        let mut env = Env { now: 1_000.0, ids: &mut self.ids, server_history: false };
        for effect in apply(&mut self.state, event, &mut env) {
            match effect {
                Effect::DispatchPrompt { turn_id, blocks, .. } => {
                    self.command_ids.push(turn_id.clone());
                    self.prompts.push_back((turn_id, blocks));
                }
                Effect::SteerPrompt { steer_id, blocks, .. } => self.steers.push((steer_id, blocks)),
                Effect::RetryQueueAfter { generation, .. } => self.timers.push(generation),
                Effect::EndTurn(end) => self.ends.push(end),
                Effect::CancelPrompt { turn_id, .. } => {
                    let open = self.running.iter().chain(self.prompts.iter().map(|(turn, _)| turn)).cloned().collect();
                    self.stops.push((turn_id, open));
                    self.cancels += 1;
                }
                Effect::PromptResendAfter { generation, .. } => self.resends.push(generation),
                _ => {}
            }
        }
    }

    pub(super) fn event(&mut self, event: Value) {
        self.apply(serde_json::from_value(event).expect("an event"));
    }

    pub(super) fn settle(&mut self, kind: &str, id: (&str, &str), outcome: Value) {
        self.event(json!({ kind: { "sessionId": "s1", id.0: id.1, "outcome": outcome } }));
    }

    fn run(&mut self, blocks: &[Value]) {
        let text = json!(blocks).to_string();
        for (message, times) in &mut self.ran {
            *times += usize::from(text.contains(message.as_str()));
        }
    }

    /// The agent starts or stops to work on its own.
    pub(super) fn work(&mut self, works: bool) {
        if self.works != works {
            self.works = works;
            self.event(json!({ "_onAgentWorking": { "agentId": "agent-1", "sessionId": "s1", "working": works } }));
        }
    }

    pub(super) fn start(&mut self, turn: &str, blocks: &[Value]) {
        // A turn takes over from it, and the host says so first (`command_loop.rs`).
        self.work(false);
        self.running = Some(turn.to_owned());
        self.started.insert(turn.to_owned());
        self.event(json!({ "_onUserPrompt": [{ "agentId": "agent-1", "sessionId": "s1", "turnId": turn, "content": blocks }, null] }));
    }

    pub(super) fn close(&mut self) {
        while let Some(end) = self.ends.pop() {
            self.apply(Event::TurnEnd(end));
        }
    }

    fn other_device(&mut self) {
        if self.running.is_none() {
            let turn = format!("theirs-{}", self.ids.next_id());
            self.start(&turn, &[json!({ "type": "text", "text": turn })]);
        }
    }

    pub(super) fn finish(&mut self) {
        if let Some(turn) = self.running.take() {
            self.event(json!({ "_onPromptComplete": [{ "agentId": "agent-1", "sessionId": "s1", "turnId": turn, "stopReason": "end_turn" }, null] }));
        }
    }

    pub(super) fn step(&mut self, step: &Step) -> Result<(), TestCaseError> {
        match step {
            Step::Send => {
                let text = format!("message-{};", self.ran.len());
                self.ran.insert(text.clone(), 0);
                self.apply(Event::SendPrompt("s1".into(), text));
            }
            Step::SendNow(which) => {
                let queue = self.state.prompt_queues.get("s1").cloned().unwrap_or_default();
                if !queue.is_empty() {
                    self.apply(Event::SendQueuedPromptNow("s1".into(), which.get(&queue)["id"].clone()));
                }
            }
            Step::Answer { refuse, late } => {
                if let Some((turn, blocks)) = self.prompts.pop_front() {
                    let outcome = if *refuse {
                        self.refused.insert(format!("turn:{turn}"));
                        self.waits = true;
                        json!({ "failed": { "message": "refused", "agent_dead": false } })
                    } else if self.running.is_some() {
                        json!("busy")
                    } else {
                        self.run(&blocks);
                        self.start(&turn, &blocks);
                        if *late {
                            self.finish();
                            self.close();
                        }
                        json!({ "answered": { "receipt": "accepted" } })
                    };
                    self.settle("promptSettled", ("turnId", &turn), outcome);
                }
            }
            Step::Steer(which, how) => {
                if self.steers.is_empty() {
                    return Ok(());
                }
                let (id, blocks) = self.steers.remove(which % self.steers.len());
                let bubble = json!({ "_onUserSteer": [{ "sessionId": "s1", "steerId": id, "content": blocks }, null] });
                match how {
                    Steer::Unavailable => self.settle("steerSettled", ("steerId", &id), json!("unavailable")),
                    Steer::Fail => {
                        self.waits = true;
                        self.settle("steerSettled", ("steerId", &id), json!({ "failed": { "message": "no" } }));
                    }
                    _ if self.running.is_none() => self.settle("steerSettled", ("steerId", &id), json!("promptRequired")),
                    Steer::Take | Steer::Lose { bubble_first: true } => {
                        self.run(&blocks);
                        self.event(bubble);
                        let outcome = if matches!(how, Steer::Take) { "injected" } else { "uncertain" };
                        self.settle("steerSettled", ("steerId", &id), json!(outcome));
                    }
                    Steer::Lose { .. } => {
                        self.run(&blocks);
                        self.settle("steerSettled", ("steerId", &id), json!("uncertain"));
                        self.check()?;
                        self.event(bubble);
                    }
                }
            }
            Step::OtherDevice => self.other_device(),
            Step::Handover => {
                self.finish();
                self.other_device();
            }
            Step::Finish => self.finish(),
            Step::Wait => {
                for generation in std::mem::take(&mut self.timers) {
                    self.apply(Event::QueueRetryDue("s1".into(), generation));
                }
            }
        }
        self.close();
        self.check()
    }

    /// Each message is in one place: a bubble, the queue, or on its way to one of them.
    fn check(&self) -> Result<(), TestCaseError> {
        if !self.lives_on {
            return Ok(());
        }
        let busy = self.running.is_some() || !self.prompts.is_empty();
        prop_assert_eq!(self.state.sessions["s1"].turn_busy(), busy, "the chat is busy while a turn runs or a prompt is on its way");
        let ids: BTreeSet<&String> = self.command_ids.iter().collect();
        prop_assert_eq!(ids.len(), self.command_ids.len(), "a turn id was used twice: {:?}", self.command_ids);
        for (named, open) in &self.stops {
            // With two open, it can't tell which one is meant.
            let meant = if let [turn] = &open[..] { Some(turn) } else { None };
            prop_assert_eq!(named.as_ref(), meant, "the turn a Stop names, while {:?} are open", open);
        }
        let text = |value: &Value| value.to_string();
        let book = &self.state.book;
        let queue: Vec<String> = self.state.prompt_queues.get("s1").into_iter().flatten().map(text).collect();
        let held: Vec<String> = book.send_now.get("s1").map(|send| text(&send.item)).into_iter().chain(book.parked_steers.get("s1").into_iter().flatten().map(text)).collect();
        let steers: Vec<String> = book.steers.get("s1").into_iter().flatten().map(text).collect();
        let (mut sent, mut refused) = (Vec::new(), Vec::new());
        for message in &self.state.messages["s1"] {
            let list = if self.refused.contains(&message.id) { &mut refused } else { &mut sent };
            list.push(json!(message.blocks).to_string());
        }
        for (message, ran) in &self.ran {
            let count = |list: &[String]| list.iter().filter(|text| text.contains(message.as_str())).count();
            let bubbles = count(&sent);
            // The bubble of a steer can come before its reply.
            let waits = count(&queue) + count(&held) + if bubbles == 0 { count(&steers) } else { 0 };
            prop_assert!(bubbles + waits <= 1, "{} is in the chat {} times and waits {} times", message, bubbles, waits);
            prop_assert!(bubbles + waits + count(&refused) >= 1, "{} is lost", message);
            prop_assert!(*ran <= 1, "{} ran {} times", message, ran);
        }
        Ok(())
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 1024, ..ProptestConfig::default() })]

    /// Whatever is queued, sent now, refused, steered or lost: the chat is busy only while it
    /// should be, each message is in one place, runs at most once, and in the end has run, unless a refusal left it to the user.
    #[test]
    fn a_queued_message_is_never_lost_and_never_runs_twice(
        steers in any::<bool>(),
        steps in prop::collection::vec(step(), 1..40),
    ) {
        let mut world = World::new(steers);
        for step in &steps {
            world.step(step)?;
        }
        for _ in 0..3 * world.ran.len() + 3 {
            world.step(&Step::Steer(0, Steer::Take))?;
            world.step(&Step::Answer { refuse: false, late: false })?;
            world.step(&Step::Finish)?;
            world.step(&Step::Wait)?;
        }
        for (message, ran) in &world.ran {
            prop_assert!(*ran == 1 || world.waits, "{} never ran", message);
        }
    }
}

#[test]
fn a_message_that_the_host_was_too_busy_for_runs_before_the_ones_after_it() {
    let mut world = World::new(false);
    world.step(&Step::Send).expect("sent");
    // Another device was first, and the user writes on before the host has answered.
    world.step(&Step::OtherDevice).expect("theirs");
    world.step(&Step::Send).expect("queued");
    world.step(&Step::Answer { refuse: false, late: false }).expect("busy");
    let queue: Vec<String> = world.state.prompt_queues["s1"].iter().map(Value::to_string).collect();
    assert!(queue[0].contains("message-0;") && queue[1].contains("message-1;"), "{queue:?}");
}

/// A chat whose launch waits, with a switch that was armed just before.
fn armed_in_a_launch() -> World {
    let mut world = World::new(false);
    world.apply(Event::HoldForLaunch("s1".into()));
    world.state.sessions.get_mut("s1").expect("a chat").rest.insert("switching".into(), json!({ "toConfigId": "cfg-b" }));
    world
}

#[test]
fn a_switch_waits_for_a_launchs_first_prompt() {
    let mut world = armed_in_a_launch();
    assert!(world.state.switch_blocked_besides_turn("s1").is_some_and(|why| why.contains("still starting up")));
    world.apply(Event::SendPrompt("s1".into(), "meanwhile".into()));
    assert!(world.prompts.is_empty(), "it neither overtakes the first prompt nor switches");
}

#[test]
fn send_now_in_a_launch_waits_for_the_first_prompt_and_is_next_after_it() {
    let mut world = World::new(false);
    world.apply(Event::HoldForLaunch("s1".into()));
    for text in ["one", "two"] {
        world.apply(Event::SendPrompt("s1".into(), text.into()));
    }
    let id = world.state.prompt_queues["s1"][1]["id"].clone();
    world.apply(Event::SendQueuedPromptNow("s1".into(), id));
    assert!(world.prompts.is_empty(), "nothing overtakes the first prompt");
    let first = vec![json!({ "type": "text", "text": "first" })];
    world.apply(Event::SendPromptBlocks("s1".into(), first, Some(SendOptions { leads_queue: true, ..Default::default() })));
    let mut order = Vec::new();
    while let Some((turn, blocks)) = world.prompts.pop_front() {
        order.push(blocks[0]["text"].as_str().expect("text").to_owned());
        world.start(&turn, &blocks);
        world.settle("promptSettled", ("turnId", &turn), json!({ "answered": { "receipt": "accepted" } }));
        world.finish();
        world.close();
    }
    assert_eq!(order, ["first", "two", "one"]);
}

#[test]
fn a_launchs_first_prompt_goes_past_an_armed_switch_and_frees_the_queue() {
    let mut world = armed_in_a_launch();
    let first = vec![json!({ "type": "text", "text": "first" })];
    world.apply(Event::SendPromptBlocks("s1".into(), first.clone(), Some(SendOptions { leads_queue: true, ..Default::default() })));
    let (_, sent) = world.prompts.pop_front().expect("it goes to the agent that the chat started with");
    assert_eq!(sent, first);
    assert!(world.state.book.awaiting_launch.is_empty());
}

/// What can happen in a new chat while its launch still applies the launcher's picks.
fn quiet_step() -> impl Strategy<Value = Step> {
    prop_oneof![
        4 => Just(Step::Send),
        2 => Just(Step::Answer { refuse: false, late: false }),
        1 => Just(Step::OtherDevice),
        2 => Just(Step::Finish),
        1 => Just(Step::Wait),
    ]
}

proptest! {
    /// A launch's first prompt runs before all that was sent since the chat opened, and the rest
    /// runs in the order it was sent.
    #[test]
    fn a_launchs_first_prompt_goes_ahead_of_what_was_sent_meanwhile(
        before in prop::collection::vec(quiet_step(), 0..12),
        after in prop::collection::vec(quiet_step(), 0..12),
    ) {
        let mut world = World::new(false);
        world.apply(Event::HoldForLaunch("s1".into()));
        for step in &before {
            world.step(step)?;
        }
        prop_assert!(world.prompts.is_empty(), "nothing goes out before the first prompt");
        world.ran.insert("the launch;".into(), 0);
        let blocks = vec![json!({ "type": "text", "text": "the launch;" })];
        world.apply(Event::SendPromptBlocks("s1".into(), blocks, Some(SendOptions { leads_queue: true, ..Default::default() })));
        for step in &after {
            world.step(step)?;
        }
        for _ in 0..3 * world.ran.len() + 3 {
            world.step(&Step::Answer { refuse: false, late: false })?;
            world.step(&Step::Finish)?;
            world.step(&Step::Wait)?;
        }
        let shown: Vec<String> = world.state.messages["s1"].iter().map(|m| json!(m.blocks).to_string()).filter(|text| !text.contains("theirs-")).collect();
        prop_assert_eq!(shown.len(), world.ran.len(), "each ran once");
        prop_assert!(shown[0].contains("the launch;"), "{:?}", shown);
        let number = |text: &String| text.split("message-").nth(1)?.split(';').next()?.parse::<usize>().ok();
        let order: Vec<_> = shown[1..].iter().map(number).collect();
        prop_assert!(order.is_sorted() && !order.contains(&None), "{:?}", order);
    }
}

#[test]
fn a_prompt_that_fails_after_its_echo_leaves_the_chat_idle() {
    let mut world = World::new(false);
    world.apply(Event::SendPrompt("s1".into(), "hello".into()));
    let (turn, blocks) = world.prompts.pop_front().expect("a prompt");
    world.start(&turn, &blocks);
    world.settle("promptSettled", ("turnId", &turn), json!({ "failed": { "message": "no", "agent_dead": false } }));
    assert!(!world.state.sessions["s1"].turn_busy());
}

#[test]
fn a_refused_send_now_goes_back_to_the_front_of_the_queue() {
    let mut world = World::new(false);
    for text in ["first", "second", "third"] {
        world.apply(Event::SendPrompt("s1".into(), text.into()));
    }
    world.step(&Step::Answer { refuse: false, late: false }).expect("taken");
    let ids = |world: &World| -> Vec<Value> { world.state.prompt_queues["s1"].iter().map(|item| item["id"].clone()).collect() };
    let queued = ids(&world);
    world.apply(Event::SendQueuedPromptNow("s1".into(), queued[1].clone()));
    world.step(&Step::Finish).expect("over");
    world.step(&Step::Answer { refuse: true, late: false }).expect("refused");
    assert_eq!(ids(&world), [queued[1].clone(), queued[0].clone()]);
}

#[test]
fn the_queue_waits_while_a_steer_is_out() {
    let mut world = World::new(true);
    for text in ["first", "second", "third", "fourth"] {
        world.apply(Event::SendPrompt("s1".into(), text.into()));
    }
    let take = Step::Answer { refuse: false, late: false };
    world.step(&take).expect("first runs");
    let send_now = |world: &mut World| {
        let next = world.state.prompt_queues["s1"][0]["id"].clone();
        world.apply(Event::SendQueuedPromptNow("s1".into(), next));
    };
    send_now(&mut world);
    world.step(&Step::Steer(0, Steer::Unavailable)).expect("second waits for the turn");
    world.step(&Step::Finish).expect("first is over");
    assert_eq!(world.prompts.len(), 1, "second goes out");

    send_now(&mut world);
    world.step(&Step::Answer { refuse: false, late: true }).expect("second is over");
    assert!(world.prompts.is_empty(), "third is still being steered, so fourth waits");
    world.step(&Step::Steer(0, Steer::Take)).expect("no turn runs any more: third goes as a prompt");
    assert!(world.prompts[0].1[0]["text"] == "third");
}

#[test]
fn a_failed_steer_waits_for_the_user_whichever_reply_comes_last() {
    for steer_first in [true, false] {
        let mut world = World::new(true);
        for text in ["first", "second", "third"] {
            world.apply(Event::SendPrompt("s1".into(), text.into()));
        }
        world.step(&Step::Answer { refuse: false, late: false }).expect("first runs");
        let send_now = |world: &mut World| {
            let next = world.state.prompt_queues["s1"][0]["id"].clone();
            world.apply(Event::SendQueuedPromptNow("s1".into(), next));
        };
        send_now(&mut world);
        world.step(&Step::Steer(0, Steer::Unavailable)).expect("second waits for the turn");
        world.step(&Step::Finish).expect("first is over");
        send_now(&mut world);

        // The turn of second runs and ends before its reply.
        let (turn, blocks) = world.prompts.pop_front().expect("second");
        world.start(&turn, &blocks);
        world.finish();
        world.close();
        let answered = json!({ "answered": { "receipt": "accepted" } });
        if steer_first {
            world.step(&Step::Steer(0, Steer::Fail)).expect("third is refused");
            world.settle("promptSettled", ("turnId", &turn), answered);
        } else {
            world.settle("promptSettled", ("turnId", &turn), answered);
            world.step(&Step::Steer(0, Steer::Fail)).expect("third is refused");
        }
        assert!(world.prompts.is_empty(), "third waits for the user: steer first {steer_first}");
        assert_eq!(world.state.prompt_queues["s1"].len(), 1);
        send_now(&mut world);
        assert_eq!(world.prompts.len(), 1, "who can send it again");
    }
}

#[test]
fn a_refused_steer_waits_although_another_one_falls_back_to_a_prompt() {
    let mut world = World::new(true);
    for text in ["first", "second", "third"] {
        world.apply(Event::SendPrompt("s1".into(), text.into()));
    }
    world.step(&Step::Answer { refuse: false, late: false }).expect("first runs");
    for _ in 0..2 {
        let next = world.state.prompt_queues["s1"][0]["id"].clone();
        world.apply(Event::SendQueuedPromptNow("s1".into(), next));
    }
    world.step(&Step::Finish).expect("first is over");
    world.step(&Step::Steer(1, Steer::Fail)).expect("third is refused");
    world.step(&Step::Steer(0, Steer::Take)).expect("no turn runs: second goes as a prompt");
    world.step(&Step::Answer { refuse: false, late: true }).expect("second is over before its reply");
    assert!(world.prompts.is_empty(), "third waits for the user");
    assert_eq!(world.state.prompt_queues["s1"].len(), 1);
}

#[test]
fn a_late_reply_leaves_a_later_refused_prompt_in_the_queue() {
    let mut world = World::new(false);
    for text in ["first", "second", "third"] {
        world.apply(Event::SendPrompt("s1".into(), text.into()));
    }
    let send_now = |world: &mut World| {
        let next = world.state.prompt_queues["s1"][0]["id"].clone();
        world.apply(Event::SendQueuedPromptNow("s1".into(), next));
    };
    world.step(&Step::Answer { refuse: false, late: false }).expect("first runs");
    send_now(&mut world);
    world.step(&Step::Finish).expect("first is over");
    // The turn of second runs and ends before its reply, and third is refused meanwhile.
    let (turn, blocks) = world.prompts.pop_front().expect("second");
    world.start(&turn, &blocks);
    world.finish();
    world.close();
    send_now(&mut world);
    world.step(&Step::Answer { refuse: true, late: false }).expect("third is refused");
    world.settle("promptSettled", ("turnId", &turn), json!({ "answered": { "receipt": "accepted" } }));
    assert!(world.prompts.is_empty(), "third waits");
    assert_eq!(world.state.prompt_queues["s1"].len(), 1);
}

#[test]
fn a_queue_that_moves_to_another_chat_goes_ahead_of_what_waits_there() {
    let mut world = World::new(false);
    let item = |text: &str| json!({ "id": text });
    world.state.prompt_queues.insert("failed".into(), vec![item("one"), item("two")]);
    world.state.prompt_queues.insert("s1".into(), vec![item("three")]);
    world.state.move_prompt_queue("failed", "s1");
    world.state.move_prompt_queue("gone", "s1");
    assert_eq!(world.state.prompt_queues["s1"], [item("one"), item("two"), item("three")]);
    assert!(!world.state.prompt_queues.contains_key("failed"));
}
