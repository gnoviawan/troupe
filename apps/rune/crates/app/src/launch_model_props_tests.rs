//! The model a new chat starts on, against a host that carries calls out in order and answers
//! them in any order: the first message
//! runs on the model picked last, else on the agent's saved one, else on its default.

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
            models: BTreeMap::new(),
            started: 0,
            sent: Vec::new(),
        };
        world.seen = world.s.session.sync.sent.len();
        world.open();
        world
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
            }
            Step::Send => {
                if self.s.session.composer.launching.is_some() {
                    return;
                }
                self.open();
                let saved = self.saved.as_ref().and_then(|saved| saved["modelId"].as_str()).map(str::to_owned);
                let models = match (&self.picked, saved) {
                    (Some(picked), _) => vec![picked.clone()],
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
