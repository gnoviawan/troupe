//! The model a new chat starts on, against a host that carries calls out in order and answers
//! them in any order: the first message runs on the model picked on the launcher, else on the one
//! it shows, else on the one picked last in any chat of the agent, else on the saved one, else on
//! the agent's default.

use std::collections::BTreeMap;

use client::ws::{Command, Output};
use proptest::prelude::*;
use proptest::sample::Index;
use proptest::test_runner::TestCaseError;
use serde_json::{Value, json};
use troupe_protocol::ws::{WsError, WsRequestType};
use ui::composer::selector::SelectorAct;

use crate::State;
use crate::composer::Host;
use crate::launch_claim_tests::ready;
use crate::new_chat::QUICK;

const MODELS: [&str; 3] = ["sonnet", "opus", "haiku"];

#[derive(Clone, Debug)]
enum Step {
    /// The user picks a model on the launcher.
    Pick(usize),
    /// A model is picked in another chat of the agent, at any moment.
    Elsewhere(usize),
    /// The user sends the launcher's draft.
    Send,
    /// The host answers one of the calls it carried out.
    Answer { which: Index, ok: bool },
    /// A frame: the launcher warms its agent and reads what it shows.
    Frame,
}

fn step() -> impl Strategy<Value = Step> {
    prop_oneof![
        2 => (0..MODELS.len()).prop_map(Step::Pick),
        1 => (0..MODELS.len()).prop_map(Step::Elsewhere),
        2 => Just(Step::Send),
        6 => (any::<Index>(), prop::bool::weighted(0.9)).prop_map(|(which, ok)| Step::Answer { which, ok }),
        3 => Just(Step::Frame),
    ]
}

/// A message sent from the launcher.
struct Sent {
    text: String,
    /// The user had picked a model.
    picked: bool,
    /// The models it may run on.
    models: Vec<String>,
    /// Its chat, and that chat's model when the host got it.
    ran_on: Vec<(String, String)>,
}

struct World {
    s: State,
    host: Host,
    /// The answers on their way.
    calls: Vec<(u64, WsRequestType, Option<Value>)>,
    seen: usize,
    /// The agent's saved picks on the host.
    saved: Option<Value>,
    /// A read of them failed.
    read_failed: bool,
    picked: Option<String>,
    /// Picked on the launcher since the last Send.
    own: Option<String>,
    /// Each chat's model, by session.
    models: BTreeMap<String, String>,
    started: usize,
    sent: Vec<Sent>,
}

impl World {
    fn new(quick: bool, saved: Option<usize>) -> Self {
        let mut s = ready();
        s.session.chat.acp.agent_options_cache.insert("cfg-a".into(), json!({ "models": models("sonnet") }));
        let host = Host::Launcher(if quick { QUICK } else { "p-a" }.into());
        let mut world = World {
            s,
            host,
            calls: Vec::new(),
            seen: 0,
            saved: saved.map(|at| json!({ "modelId": MODELS[at] })),
            read_failed: false,
            picked: None,
            own: None,
            models: BTreeMap::new(),
            started: 0,
            sent: Vec::new(),
        };
        world.seen = world.s.session.sync.sent.len();
        world.open();
        world
    }

    fn saved_model(&self) -> Option<String> {
        self.saved.as_ref()?["modelId"].as_str().map(str::to_owned)
    }

    fn open(&mut self) {
        if self.host == Host::Launcher(QUICK.into()) {
            self.s.open_new_quick_chat("test");
        } else {
            self.s.open_new_chat(None, None, "test");
        }
        let mut shown = self.s.session.composer.attach.shown.borrow_mut();
        if !shown.contains(&self.host) {
            shown.push(self.host.clone());
        }
        drop(shown);
        self.collect();
    }

    fn collect(&mut self) {
        self.s.flush_chat();
        let commands = self.s.session.sync.sent[self.seen..].to_vec();
        self.seen = self.s.session.sync.sent.len();
        for command in commands {
            let Command::Call { call, kind, payload, .. } = command else { continue };
            use WsRequestType as K;
            let picks = payload["key"].as_str().is_some_and(|key| key.ends_with("agents/composer-options/cfg-a"));
            let kept = match &kind {
                K::StoreRead | K::StoreWrite => picks,
                kind => matches!(kind, K::SpawnAgent | K::CreateSession | K::PromoteSession | K::SetModel | K::SendPrompt),
            };
            if kept {
                let answer = self.carry_out(kind, &payload);
                self.calls.push((call, kind, answer));
            }
        }
    }

    /// What the host does with a call, and its answer.
    fn carry_out(&mut self, kind: WsRequestType, payload: &Value) -> Option<Value> {
        use WsRequestType as K;
        let session = payload["sessionId"].as_str().unwrap_or_default().to_owned();
        match kind {
            K::StoreRead => {
                let revision = u64::from(self.saved.is_some());
                Some(json!({ "revision": revision, "value": self.saved.clone().map(model::persistence::stored) }))
            }
            K::StoreWrite => {
                self.saved = Some(model::persistence::unwrap_stored(payload["value"].clone()));
                Some(json!({ "revision": 2 }))
            }
            K::SpawnAgent => {
                self.started += 1;
                Some(json!({ "agentId": format!("agent-{}", self.started) }))
            }
            K::CreateSession => {
                self.started += 1;
                let session = format!("chat-{}", self.started);
                self.models.insert(session.clone(), "sonnet".into());
                Some(json!({ "sessionId": session, "models": models("sonnet") }))
            }
            K::SetModel => {
                self.models.insert(session, payload["modelId"].as_str().expect("a model").into());
                None
            }
            K::SendPrompt => {
                let text = payload.to_string();
                let model = self.models[&session].clone();
                let sent = self.sent.iter_mut().find(|sent| text.contains(&sent.text)).expect("a message the user sent");
                sent.ran_on.push((session, model));
                None
            }
            _ => None,
        }
    }

    fn answer(&mut self, which: usize, ok: bool) {
        let (call, kind, answer) = self.calls.remove(which);
        let result = match kind {
            WsRequestType::StoreRead if !ok => {
                self.read_failed = true;
                // A chat on its way can't know the saved model any more.
                for sent in self.sent.iter_mut().filter(|sent| !sent.picked && sent.ran_on.is_empty()) {
                    sent.models.push("sonnet".into());
                }
                Err(WsError { code: "store_error".into(), message: String::new(), details: None })
            }
            _ => Ok(answer),
        };
        self.s.apply(Output::Reply { call, result });
        self.collect();
    }

    fn step(&mut self, step: &Step) {
        match step {
            Step::Pick(at) => {
                if self.s.session.composer.launching.is_some() {
                    return;
                }
                self.open();
                let model = MODELS[*at];
                let act = SelectorAct::PickModel { config_id: None, model_id: model.into(), values: None };
                self.s.selector_act(&self.host.clone(), act, &mut rune::Tx::default());
                self.picked = Some(model.into());
                self.own = Some(model.into());
            }
            Step::Elsewhere(at) => {
                let model = MODELS[*at];
                self.s.save_picks("cfg-a".into(), json!({ "modelId": model }));
                self.picked = Some(model.into());
            }
            Step::Send => {
                if self.s.session.composer.launching.is_some() {
                    return;
                }
                self.open();
                let saved = self.saved_model();
                let shown = self.s.session.composer.selector.launcher_picks.get(&self.host).and_then(|(_, picks)| picks["modelId"].as_str());
                let models = match (self.own.take().or_else(|| shown.map(str::to_owned)).or_else(|| self.picked.clone()), saved) {
                    (Some(picked), _) => vec![picked],
                    (None, Some(saved)) if self.read_failed => vec![saved, "sonnet".into()],
                    (None, saved) => vec![saved.unwrap_or_else(|| "sonnet".into())],
                };
                let text = format!("message {} end", self.sent.len());
                let host = self.host.clone();
                self.s.draft_mut(&host).edit.insert(&text);
                self.sent.push(Sent { text, picked: self.picked.is_some(), models, ran_on: Vec::new() });
                self.s.composer_send(&host);
            }
            Step::Answer { which, ok } => {
                if !self.calls.is_empty() {
                    self.answer(which.index(self.calls.len()), *ok);
                }
            }
            Step::Frame => self.s.launcher_warm(),
        }
        self.collect();
    }

    fn settle(&mut self) -> Result<(), TestCaseError> {
        for _ in 0..200 {
            if self.calls.is_empty() {
                return Ok(());
            }
            self.answer(self.calls.len() - 1, true);
        }
        Err(TestCaseError::fail("it never comes to rest"))
    }
}

fn models(current: &str) -> Value {
    let list: Vec<Value> = MODELS.iter().map(|id| json!({ "modelId": id, "name": id })).collect();
    json!({ "currentModelId": current, "availableModels": list })
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 512, ..ProptestConfig::default() })]

    /// Every message from the launcher is sent once, and its chat runs on the right model by then.
    #[test]
    fn a_new_chat_starts_on_the_model_the_launcher_showed(
        quick in any::<bool>(),
        saved in prop::option::of(0..MODELS.len()),
        steps in prop::collection::vec(step(), 1..40),
    ) {
        let mut world = World::new(quick, saved);
        for step in &steps {
            world.step(step);
        }
        world.settle()?;
        for sent in &world.sent {
            prop_assert_eq!(sent.ran_on.len(), 1, "{} was sent {} times", sent.text, sent.ran_on.len());
            let (chat, model) = &sent.ran_on[0];
            prop_assert!(sent.models.contains(model), "{} ran on {}, expected {:?}", sent.text, model, sent.models);
            prop_assert_eq!(&world.models[chat], model, "{} changed its model later", sent.text);
        }
    }
}

/// The user picks a model and sends two chats while the agent's saved picks are being read, and
/// that read fails: the pick is known all the same, and both chats run on it.
#[test]
fn a_pick_counts_when_the_saved_record_cannot_be_read() {
    let mut world = World::new(true, None);
    world.step(&Step::Pick(1));
    let read = world.calls.iter().position(|(_, kind, _)| *kind == WsRequestType::StoreRead).expect("the record is read");
    assert_eq!(read, 0);
    for _ in 0..2 {
        world.step(&Step::Send);
        // The agent starts, and its chat is created.
        world.answer(1, true);
        world.answer(1, true);
    }
    assert!(world.sent.iter().all(|sent| sent.ran_on.is_empty()), "both wait for the record");
    world.answer(0, false);
    world.settle().unwrap();
    let ran: Vec<&str> = world.sent.iter().map(|sent| sent.ran_on[0].1.as_str()).collect();
    assert_eq!(ran, ["opus", "opus"]);
}

/// Another chat of the agent gets another model between Send and the start of the sent chat, and
/// the saved picks can't be read: that pick is not for the sent chat.
#[test]
fn a_pick_in_another_chat_after_send_does_not_reach_the_sent_chat() {
    for readable in [true, false] {
        let mut world = World::new(true, None);
        world.step(&Step::Send);
        assert_eq!(world.calls[0].1, WsRequestType::StoreRead);
        world.step(&Step::Elsewhere(1));
        if readable {
            // Read before the chat exists.
            world.answer(0, true);
        } else {
            world.answer(1, true);
            world.answer(1, true);
            world.answer(0, false);
        }
        world.settle().unwrap();
        assert_eq!(world.sent[0].ran_on[0].1, "sonnet", "readable: {readable}");
        assert_eq!(world.models[&world.sent[0].ran_on[0].0], "sonnet");
    }
}

/// The agent never confirms the switch of a warm chat, and the wait for it runs out: the message
/// goes, and the picks held behind that switch don't follow it later.
#[test]
fn picks_held_too_long_do_not_follow_the_message() {
    let mut world = World::new(false, Some(1));
    for _ in 0..6 {
        world.step(&Step::Frame);
        if world.calls.iter().any(|(_, kind, _)| *kind == WsRequestType::SetModel) {
            break;
        }
        world.answer(0, true);
    }
    let switch = world.calls.iter().position(|(_, kind, _)| *kind == WsRequestType::SetModel).expect("the warm chat is switched");
    let switch = world.calls.remove(switch).0;
    world.step(&Step::Pick(2));
    world.step(&Step::Send);
    for at in [40.0, 80.0, 120.0] {
        world.s.now += at;
        let now = world.s.now;
        world.s.launch_holds_tick(now);
        world.collect();
    }
    let (chat, _) = world.sent[0].ran_on.first().cloned().expect("the message went after the wait");
    let before = world.models[&chat].clone();
    world.s.apply(Output::Reply { call: switch, result: Ok(None) });
    world.collect();
    world.settle().unwrap();
    assert_eq!(world.models[&chat], before, "nothing changes the chat that runs");
}

/// A warm chat is sent while it reads the agent's record, that read fails, and another model is
/// picked for the next chat: the sent one doesn't find it when it reads again.
#[test]
fn a_sent_chat_does_not_read_a_later_pick() {
    let mut world = World::new(false, None);
    world.answer(0, true);
    world.step(&Step::Frame);
    world.answer(0, true);
    world.answer(0, true);
    assert_eq!(world.calls[0].1, WsRequestType::StoreRead, "the warm chat reads the record");
    world.step(&Step::Send);
    world.step(&Step::Pick(1));
    world.answer(0, false);
    world.settle().unwrap();
    let (chat, model) = &world.sent[0].ran_on[0];
    assert_eq!((model.as_str(), world.models[chat].as_str()), ("sonnet", "sonnet"));
}

/// The record a warm chat starts from can't be read. Its agent sent options again meanwhile, so
/// it is read again.
#[test]
fn a_record_that_could_not_be_read_is_asked_for_again() {
    let mut world = World::new(false, Some(1));
    world.answer(0, true);
    world.step(&Step::Frame);
    world.answer(0, true);
    world.answer(0, true);
    assert_eq!(world.calls.len(), 1);
    assert_eq!(world.calls[0].1, WsRequestType::StoreRead, "the warm chat reads the record");
    world.answer(0, false);
    let chat = world.models.keys().next().expect("the warm chat").clone();
    assert_eq!(world.calls.first().map(|call| call.1), Some(WsRequestType::StoreRead));
    world.settle().unwrap();
    assert_eq!(world.models[&chat], "opus", "the saved model");
}

/// The warm chat's first read of the saved picks takes longer than the message waits: the message
/// goes on the chat's model, and what the late read brings doesn't change that chat.
#[test]
fn a_late_read_does_not_change_a_chat_that_was_sent() {
    let mut world = World::new(false, Some(1));
    world.answer(0, true);
    world.step(&Step::Frame);
    world.answer(0, true);
    world.answer(0, true);
    let (read, kind, record) = world.calls.remove(0);
    assert_eq!(kind, WsRequestType::StoreRead);
    world.step(&Step::Pick(2));
    world.step(&Step::Send);
    for _ in 0..3 {
        world.s.now += 40.0;
        let now = world.s.now;
        world.s.launch_holds_tick(now);
        world.collect();
    }
    let (chat, model) = world.sent[0].ran_on.first().cloned().expect("the message went after the wait");
    world.s.apply(Output::Reply { call: read, result: Ok(record) });
    world.collect();
    world.settle().unwrap();
    assert_eq!(world.models[&chat], model);
}
