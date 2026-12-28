//! A chat opened again keeps its own model (#3632, #3012), against an agent that opens chats on
//! its defaults and refuses some commands. Options and saved picks arrive at any moment between.

use std::collections::{BTreeMap, BTreeSet};

use proptest::prelude::*;
use proptest::sample::Index;
use proptest::test_runner::TestCaseError;
use serde_json::{Value, json};

use super::super::types::SessionStatus;
use super::super::{Effect, Env, Event, OpenHistoryRequest, State, merge_picks, step};
use crate::Ids;

const MODELS: [&str; 3] = ["m1", "m2", "m3"];
const EFFORTS: [&str; 2] = ["low", "high"];
/// Whether it may act without asking: one for all of the agent's models.
const MODES: [&str; 2] = ["ask", "auto"];
const OPEN: u64 = 7;

struct Counter(u32);

impl Ids for Counter {
    fn next_id(&mut self) -> String {
        self.0 += 1;
        format!("id{}", self.0)
    }
}

#[derive(Clone, Debug)]
enum Step {
    /// The user picks a model, or an effort, in the chat.
    Model(usize),
    Effort(usize),
    /// A model with an effort, as one of the user's favorites.
    Favorite(usize, usize),
    Mode(usize),
    /// A model is picked in another chat of the agent.
    Elsewhere(usize),
    /// The agent sends its options.
    Update,
    /// The agent refuses the next command.
    Refuse,
    Answer(Index),
}

fn a_step() -> impl Strategy<Value = Step> {
    prop_oneof![
        1 => (0..MODELS.len()).prop_map(Step::Model),
        1 => (0..EFFORTS.len()).prop_map(Step::Effort),
        1 => (0..MODELS.len(), 0..EFFORTS.len()).prop_map(|(model, effort)| Step::Favorite(model, effort)),
        1 => (0..MODES.len()).prop_map(Step::Mode),
        2 => (0..MODELS.len()).prop_map(Step::Elsewhere),
        3 => Just(Step::Update),
        1 => Just(Step::Refuse),
        6 => any::<Index>().prop_map(Step::Answer),
    ]
}

#[derive(Clone, Debug)]
struct Case {
    /// The agent has native models instead of a model option.
    native: bool,
    /// The chat's turn still runs, so the agent keeps the chat as it is.
    running: bool,
    /// The chat's own model and effort.
    own: (usize, usize),
    /// How many of `MODELS` the agent still offers.
    offered: usize,
    saved: Option<usize>,
    /// The agent goes back to its own mode when its model changes.
    resets_mode: bool,
}

fn a_case() -> impl Strategy<Value = Case> {
    (any::<bool>(), prop::bool::weighted(0.2), (0..MODELS.len(), 0..EFFORTS.len()), 2..=MODELS.len(), prop::option::of(0..MODELS.len()), any::<bool>()).prop_map(
        |(native, running, own, offered, saved, resets_mode)| Case { native, running, own, offered: if running { MODELS.len() } else { offered }, saved, resets_mode },
    )
}

/// A command on its way back, with its answer.
enum Reply {
    Event(Box<Event>),
    Update,
}

struct World {
    state: State,
    case: Case,
    model: String,
    effort: String,
    mode: String,
    saved: Value,
    replies: Vec<Reply>,
    refuse: bool,
    /// The user picked something in the chat, or the agent refused something.
    touched: bool,
    refused: bool,
    /// The last model the user picked in the chat that the agent took.
    picked: Option<String>,
    /// The effort the user picked since, not one that came with a model.
    picked_effort: Option<String>,
    /// The favorite the user picked, until something else of it is picked.
    favorite: Option<(String, String)>,
    /// The answer to an effort is at hand, which is saved itself.
    effort_answered: bool,
    /// The mode the user picked last that the agent took.
    picked_mode: Option<String>,
    /// The options that an answer came with a value of which the agent had left since: the app
    /// can't tell which is newer.
    outdated: BTreeSet<&'static str>,
    /// The effort the user set last under each model, as the agent took it.
    efforts: BTreeMap<String, String>,
    /// Models that were picked in other chats, whose saved effort is not of this one.
    elsewhere: BTreeSet<String>,
    /// Commands of the app itself that set something else than the user did.
    undoing: Vec<String>,
    /// The agent's model and effort when the open ended.
    opened: Option<(String, String)>,
}

fn select(id: &str, category: &str, current: &str, values: &[&str]) -> Value {
    let values: Vec<Value> = values.iter().map(|v| json!({ "value": v, "name": v })).collect();
    json!({ "id": id, "name": id, "category": category, "type": "select", "currentValue": current, "options": values })
}

impl World {
    fn new(case: Case) -> Self {
        let mut value = serde_json::to_value(State::default()).expect("a state");
        value["agentConfigs"] = json!([{ "id": "cfg-1", "name": "Agent", "command": "agent" }]);
        value["agents"] = json!({ "agent-1": { "id": "agent-1", "capabilities": { "loadSession": true }, "authMethods": [] } });
        value["agentStatus"] = json!({ "agent-1": "connected" });
        value["configToLiveAgent"] = json!({ "cfg-1\u{0}/work\u{0}project\u{0}p1": "agent-1" });
        value["sessionIndex"] = json!([{ "id": "s1", "title": "Chat" }]);
        let mut world = World {
            state: serde_json::from_value(value).expect("a state"),
            model: MODELS[case.own.0].into(),
            effort: EFFORTS[case.own.1].into(),
            mode: MODES[0].into(),
            saved: case.saved.map_or(Value::Null, picked_elsewhere),
            case,
            replies: Vec::new(),
            refuse: false,
            touched: false,
            refused: false,
            picked: None,
            picked_effort: None,
            favorite: None,
            effort_answered: false,
            picked_mode: None,
            outdated: BTreeSet::new(),
            efforts: BTreeMap::new(),
            elsewhere: BTreeSet::new(),
            undoing: Vec::new(),
            opened: None,
        };
        world.apply(Event::OpenHistorySession(OpenHistoryRequest("s1".into(), None, OPEN)));
        world
    }

    /// A chat that wasn't opened again: a heal may change its model and values.
    fn live(case: Case) -> Self {
        let mut world = Self::new(Case { saved: None, ..case });
        world.settle().expect("it comes to rest");
        world.state.book.reopened.forget("s1");
        world.update();
        world.settle().expect("it comes to rest");
        world
    }

    fn controls(&self, offered: usize) -> Value {
        let effort = select("effort", "thought_level", &self.effort, &EFFORTS);
        let mode = select("mode", "mode", &self.mode, &MODES);
        if self.case.native {
            let list: Vec<Value> = MODELS[..offered].iter().map(|id| json!({ "modelId": id, "name": id })).collect();
            return json!({ "models": { "currentModelId": self.model, "availableModels": list }, "configOptions": [effort, mode] });
        }
        json!({ "configOptions": [select("model", "model", &self.model, &MODELS[..offered]), effort, mode] })
    }

    fn apply(&mut self, event: Event) {
        let mut ids = Counter(0);
        let mut env = Env { now: 1_000.0, ids: &mut ids, server_history: true };
        let effects = step(&mut self.state, event, &mut env);
        for effect in effects {
            self.carry_out(effect);
        }
    }

    /// `true` when the agent takes the command.
    fn takes(&mut self) -> bool {
        let refuse = std::mem::take(&mut self.refuse);
        self.refused |= refuse;
        !refuse
    }

    fn set_model(&mut self, model: &str, persist: bool) {
        self.model = model.into();
        self.effort = EFFORTS[0].into();
        if self.case.resets_mode {
            self.mode = MODES[0].into();
        }
        if persist {
            self.picked = Some(model.into());
            self.picked_effort = None;
        }
    }

    /// The app sends a value that isn't the user's pick.
    fn sends(&mut self, value: &str, is_model: bool) {
        let picked = if is_model { &self.picked } else { &self.picked_effort };
        if picked.as_ref().is_some_and(|picked| picked != value) {
            self.undoing.push(value.to_owned());
        }
    }

    fn carry_out(&mut self, effect: Effect) {
        match &effect {
            Effect::SetModel { model_id, pick: None, .. } => self.sends(model_id, true),
            Effect::SetConfigOption { config_id, value, pick: None, .. } if config_id != "mode" => {
                self.sends(value.as_str().expect("a choice"), config_id == "model");
            }
            _ => {}
        }
        let reply = match effect.clone() {
            Effect::ReadSessionPayload { .. } => {
                let mut payload = self.controls(MODELS.len());
                payload["metadata"] = json!({
                    "id": "s1", "agentId": "agent-1", "agentConfigId": "cfg-1", "cwd": "/work", "projectId": "p1",
                    "title": "Chat", "status": "closed", "createdAt": 5, "lastSeq": 1,
                });
                payload["messages"] = json!([{ "id": "turn:t1", "role": "user", "blocks": [{ "type": "text", "text": "hi" }], "streaming": false, "timestamp": 1, "seq": 1 }]);
                payload["toolCalls"] = json!([]);
                Event::SessionPayloadRead(effect, Ok(Some(payload)))
            }
            // The agent owns the chat, which is loaded all the same: it is not one of Crew's.
            Effect::ListHostAgents { .. } => {
                let owners = json!([{ "id": "agent-1", "configId": "cfg-1", "ownsSession": ["s1"] }]);
                return self.apply(Event::AgentCommandDone(effect, owners));
            }
            Effect::LoadSession { .. } if self.case.running => {
                Event::AgentCommandFailed(effect, "ACP_REOPEN_TURN_ACTIVE: running".into(), None)
            }
            Effect::LoadSession { .. } => {
                (self.model, self.effort) = (MODELS[0].into(), EFFORTS[0].into());
                Event::AgentCommandDone(effect, self.controls(self.case.offered))
            }
            Effect::SetModel { model_id, pick, .. } => {
                if self.takes() {
                    self.set_model(&model_id, pick.is_some());
                    self.replies.push(Reply::Update);
                    Event::ControlSet(effect, None)
                } else {
                    Event::ControlFailed(effect, "refused".into(), None)
                }
            }
            Effect::SetConfigOption { config_id, value, pick, run, .. } => {
                if self.takes() {
                    let value = value.as_str().expect("a choice").to_owned();
                    if config_id == "model" {
                        self.set_model(&value, pick.is_some());
                    } else if config_id == "mode" {
                        self.mode.clone_from(&value);
                        if pick.is_some() {
                            self.picked_mode = Some(value);
                        }
                    } else {
                        self.effort.clone_from(&value);
                        if pick.is_some() {
                            self.efforts.insert(self.model.clone(), value.clone());
                            self.elsewhere.remove(&self.model);
                        }
                        if pick.is_some() && run.is_none() {
                            self.picked_effort = Some(value);
                        }
                    }
                    let options = self.controls(self.case.offered)["configOptions"].as_array().cloned();
                    Event::ControlSet(effect, options)
                } else {
                    Event::ControlFailed(effect, "refused".into(), None)
                }
            }
            Effect::ReadComposerOptions { .. } => Event::ComposerOptionsRead(effect, self.saved.clone()),
            Effect::PersistComposerOptions { patch, .. } => {
                // A favorite whose effort is there already is saved without a command.
                if let (Some((model, effort)), false) = (&self.favorite, self.effort_answered)
                    && patch["modelValues"][model]["effort"] == effort.as_str()
                {
                    self.efforts.insert(model.clone(), effort.clone());
                    self.elsewhere.remove(model);
                }
                self.saved = merge_picks(&self.saved, &patch);
                return;
            }
            Effect::WaitForReadvertisedOptions { run, .. } => Event::ReadvertiseWaitOver(run),
            Effect::EndReplay { .. } => Event::ReplayEnd(effect),
            Effect::ActionResolved { request: OPEN, .. } => {
                self.opened = Some((self.model.clone(), self.effort.clone()));
                return;
            }
            _ => return,
        };
        self.replies.push(Reply::Event(Box::new(reply)));
    }

    fn update(&mut self) {
        let options = self.controls(self.case.offered)["configOptions"].clone();
        let update = json!({ "_onConfigOptionsUpdate": { "agentId": "agent-1", "sessionId": "s1", "configOptions": options } });
        self.apply(serde_json::from_value(update).expect("an update"));
    }

    /// The host answers a chat's commands in order (`KeyedExecutor`), and the rest in any.
    fn answer(&mut self, which: usize) {
        let command = |reply: &Reply| matches!(reply, Reply::Event(event) if matches!(**event, Event::ControlSet(..) | Event::ControlFailed(..)));
        let first = self.replies.iter().position(command).filter(|_| command(&self.replies[which]));
        let which = first.unwrap_or(which);
        if let Reply::Event(event) = &self.replies[which]
            && let Event::ControlSet(command, Some(options)) = &**event
        {
            let sets = |id: &str| matches!(command, Effect::SetConfigOption { config_id, .. } if config_id == id);
            for (id, value) in [("mode", &self.mode), ("effort", &self.effort)] {
                if options.iter().any(|option| option["id"] == id && option["currentValue"] != value.as_str()) {
                    self.outdated.insert(id);
                } else if sets(id) {
                    // The answer to a value of the user is of now again.
                    self.outdated.remove(id);
                }
            }
        }
        match self.replies.remove(which) {
            Reply::Event(event) => {
                self.effort_answered = matches!(&*event, Event::ControlSet(Effect::SetConfigOption { config_id, .. }, _) if config_id == "effort");
                self.apply(*event);
                self.effort_answered = false;
            }
            Reply::Update => self.update(),
        }
    }

    /// The chat takes picks once its agent has it.
    fn is_live(&self) -> bool {
        self.state.sessions["s1"].status == SessionStatus::Active
    }

    fn step(&mut self, step: &Step) {
        match step {
            Step::Elsewhere(at) => {
                self.elsewhere.insert(MODELS[*at].into());
                self.saved = merge_picks(&self.saved, &picked_elsewhere(*at));
            }
            Step::Answer(which) => {
                if !self.replies.is_empty() {
                    self.answer(which.index(self.replies.len()));
                }
            }
            _ if !self.state.sessions.contains_key("s1") || !self.is_live() => {}
            Step::Favorite(model, effort) => {
                self.touched = true;
                self.picked_effort = None;
                let (model, effort) = (MODELS[model % self.case.offered], EFFORTS[*effort]);
                self.favorite = Some((model.into(), effort.into()));
                let pick = json!({ "pickModel": ["s1", model, { "effort": effort }] });
                self.apply(serde_json::from_value(pick).expect("a pick"));
            }
            Step::Model(at) => {
                self.touched = true;
                self.favorite = None;
                // The model brings back the effort saved for it.
                self.picked_effort = None;
                let pick = json!({ "pickModel": ["s1", MODELS[at % self.case.offered], null] });
                self.apply(serde_json::from_value(pick).expect("a pick"));
            }
            Step::Effort(at) => {
                self.touched = true;
                self.favorite = None;
                let pick = json!({ "setConfigOption": ["s1", "effort", EFFORTS[*at]] });
                self.apply(serde_json::from_value(pick).expect("a pick"));
            }
            Step::Mode(at) => {
                self.touched = true;
                let pick = json!({ "setConfigOption": ["s1", "mode", MODES[*at]] });
                self.apply(serde_json::from_value(pick).expect("a pick"));
            }
            Step::Update => self.update(),
            Step::Refuse => self.refuse = true,
        }
    }

    /// Each effort is saved for the model it was set under (#3640).
    fn check_saved(&self) -> Result<(), TestCaseError> {
        for (model, effort) in self.efforts.iter().filter(|(model, _)| !self.elsewhere.contains(*model)) {
            prop_assert_eq!(self.saved_effort(model), Some(effort.as_str()), "for {}: {}", model, self.saved);
        }
        Ok(())
    }

    /// The mode the app takes the chat to be on.
    fn shown_mode(&self) -> Option<&str> {
        let options = self.state.sessions["s1"].rest["configOptions"].as_array()?;
        options.iter().find(|option| option["id"] == "mode")?["currentValue"].as_str()
    }

    fn saved_effort(&self, model: &str) -> Option<&str> {
        self.saved.pointer(&format!("/modelValues/{model}/effort"))?.as_str()
    }

    fn settle(&mut self) -> Result<(), TestCaseError> {
        for _ in 0..200 {
            if self.replies.is_empty() {
                return Ok(());
            }
            self.answer(0);
        }
        Err(TestCaseError::fail("it never comes to rest"))
    }
}

fn picked_elsewhere(at: usize) -> Value {
    json!({ "modelId": MODELS[at], "configValues": { "model": MODELS[at] }, "modelValues": { MODELS[at]: { "effort": "high" } } })
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 512, ..ProptestConfig::default() })]

    /// The chat runs on the model picked last in it, else on the one it last ran on, else on the
    /// agent's default. A pick in another chat never reaches it.
    #[test]
    fn a_chat_opened_again_keeps_its_own_model(case in a_case(), steps in prop::collection::vec(a_step(), 0..40)) {
        let mut world = World::new(case.clone());
        for step in &steps {
            world.step(step);
        }
        world.settle()?;
        world.update();
        world.settle()?;
        let (own, effort) = (MODELS[case.own.0], EFFORTS[case.own.1]);
        let offered = case.own.0 < case.offered;
        prop_assert!(world.opened.is_some(), "the open never ended");
        if let Some(picked) = &world.picked {
            prop_assert_eq!(&world.model, picked);
        } else if world.refused {
            prop_assert!([own, MODELS[0]].contains(&world.model.as_str()), "it runs on {}", world.model);
        } else {
            prop_assert_eq!(world.model.as_str(), if offered { own } else { MODELS[0] });
        }
        if let (Some(effort), false) = (&world.picked_effort, world.refused) {
            prop_assert_eq!(&world.effort, effort, "the effort the user picked");
        }
        if !world.touched && !world.refused {
            let own = if offered { (own.to_owned(), effort.to_owned()) } else { (MODELS[0].to_owned(), EFFORTS[0].to_owned()) };
            prop_assert_eq!(world.opened.as_ref(), Some(&own), "when a message typed meanwhile goes out");
            prop_assert_eq!((world.model, world.effort), own);
        }
    }

    /// #3637: what the user picks in a live chat stays, however the agent's options and its
    /// answers interleave.
    #[test]
    fn a_pick_in_a_live_chat_stays(case in a_case(), steps in prop::collection::vec(a_step(), 1..40)) {
        let mut world = World::live(case);
        for step in &steps {
            world.step(step);
        }
        world.settle()?;
        // All before another word from the agent, which would have the app look again.
        // A model that was picked runs on the effort set for it last, else on the agent's default.
        if world.picked.is_some() && !world.refused && world.elsewhere.is_empty() && world.favorite.is_none() && !world.outdated.contains("effort") {
            prop_assert_eq!(world.effort.as_str(), world.saved_effort(&world.model).unwrap_or(EFFORTS[0]), "{}", world.saved);
        }
        if let (Some(mode), false, false) = (&world.picked_mode, world.refused, world.outdated.contains("mode")) {
            prop_assert!(world.mode == *mode || world.shown_mode() != Some(&world.mode), "it stays on {}", world.mode);
        }
        world.update();
        world.settle()?;
        if let (Some(favorite), false) = (&world.favorite, world.refused) {
            prop_assert_eq!((&world.model, &world.effort), (&favorite.0, &favorite.1), "the favorite");
        }
        if let Some(picked) = &world.picked {
            prop_assert_eq!(&world.model, picked);
        }
        // An effort picked for a model that is refused is no effort of the model that stays.
        if let (Some(effort), false) = (&world.picked_effort, world.refused) {
            prop_assert_eq!(&world.effort, effort);
        }
        world.check_saved()?;
        if !world.refused {
            prop_assert_eq!(world.undoing, Vec::<String>::new(), "sent after the user's pick");
        }
        prop_assert!(!world.state.book.picks_on_the_way.any("s1"));
        prop_assert_eq!(world.state.models_to_be("s1").len(), 1, "a model still on its way");
        prop_assert!(!world.state.book.heal_rerun.contains("s1"), "a heal is still held up");
    }
}

/// The user picks another model while the chat waits for the options of its own one: its own
/// effort isn't for that model.
#[test]
fn a_model_picked_during_the_restore_does_not_get_the_chats_values() {
    let mut world = World::new(Case { native: true, running: false, own: (1, 1), offered: 3, saved: None, resets_mode: false });
    world.answer(0);
    world.answer(0);
    let answer = |world: &mut World, want: fn(&Event) -> bool| {
        let at = world.replies.iter().rposition(|reply| matches!(reply, Reply::Event(event) if want(event))).expect("a reply");
        world.answer(at);
    };
    answer(&mut world, |event| matches!(event, Event::ControlSet(..)));
    world.step(&Step::Model(2));
    answer(&mut world, |event| matches!(event, Event::ComposerOptionsRead(..)));
    answer(&mut world, |event| matches!(event, Event::ControlSet(..)));
    world.settle().expect("it comes to rest");
    assert_eq!((world.model.as_str(), world.effort.as_str()), ("m3", "low"));
}

#[test]
fn a_chat_that_is_removed_leaves_nothing_behind() {
    let mut world = World::new(Case { native: false, running: false, own: (1, 1), offered: 3, saved: None, resets_mode: false });
    world.settle().expect("it comes to rest");
    assert!(world.state.book.reopened.contains("s1"));
    world.step(&Step::Effort(0));
    assert!(world.state.book.picks_on_the_way.any("s1"));
    world.state.drop_session_bookkeeping("s1", false);
    assert!(!world.state.book.reopened.contains("s1"));
    assert!(!world.state.book.picks_on_the_way.any("s1"));
}

/// m2 has a saved effort. It is picked, and the effort is set to low before the app sends the
/// model: that is m1's then, and m2 gets its own (#3640). In a chat that was opened again only the
/// pick itself brings it.
#[test]
fn an_effort_set_before_the_model_is_sent_is_not_the_new_models() {
    let mut world = World::new(Case { native: false, running: false, own: (0, 0), offered: 3, saved: None, resets_mode: false });
    world.settle().expect("it comes to rest");
    for step in [Step::Model(1), Step::Effort(1), Step::Model(0)] {
        world.step(&step);
        world.settle().expect("it comes to rest");
    }
    world.step(&Step::Model(1));
    world.step(&Step::Effort(0));
    world.settle().expect("it comes to rest");
    assert_eq!((world.model.as_str(), world.effort.as_str()), ("m2", "high"));
    assert_eq!((world.saved_effort("m1"), world.saved_effort("m2")), (Some("low"), Some("high")));
}

/// The user picks the model that the reopen is bringing back anyway, and then an effort. The model
/// needs no sending by then, so the effort is for it and stays.
#[test]
fn an_effort_set_while_the_restore_brings_the_picked_model_stays() {
    let mut world = World::new(Case { native: false, running: false, own: (1, 0), offered: 2, saved: None, resets_mode: false });
    world.answer(0);
    world.step(&Step::Elsewhere(1));
    world.answer(0);
    world.step(&Step::Model(1));
    world.step(&Step::Effort(0));
    world.settle().expect("it comes to rest");
    assert_eq!((world.model.as_str(), world.effort.as_str()), ("m2", "low"));
}

/// m2 is picked twice, and an effort after that. The first pick is out already, so it is m2's.
#[test]
fn an_effort_set_after_a_model_is_picked_twice_stays() {
    let mut world = World::live(Case { native: false, running: false, own: (0, 0), offered: 3, saved: None, resets_mode: false });
    for step in [Step::Model(1), Step::Effort(1), Step::Model(0)] {
        world.step(&step);
        world.settle().expect("it comes to rest");
    }
    world.step(&Step::Model(1));
    world.answer(0);
    assert_eq!(world.model, "m2", "the first pick is out");
    world.step(&Step::Model(1));
    world.step(&Step::Effort(0));
    let read = world.replies.iter().position(|reply| matches!(reply, Reply::Event(event) if matches!(**event, Event::ComposerOptionsRead(..))));
    world.answer(read.expect("the second pick reads"));
    world.settle().expect("it comes to rest");
    assert_eq!((world.model.as_str(), world.effort.as_str()), ("m2", "low"));
}

/// The agent took the effort on m1, then stopped offering m1 and went to m3, which the app hears
/// before the answer.
#[test]
fn an_effort_is_not_saved_for_a_model_the_agent_went_to_itself() {
    let mut world = World::live(Case { native: false, running: false, own: (0, 0), offered: 3, saved: None, resets_mode: false });
    world.step(&Step::Effort(1));
    let Some(Reply::Event(taken)) = world.replies.pop() else { panic!("the effort is taken") };
    let Event::ControlSet(effect, _) = *taken else { panic!("the effort is taken") };
    let options = json!([select("model", "model", "m3", &["m2", "m3"]), select("effort", "thought_level", "low", &EFFORTS)]);
    let update = json!({ "_onConfigOptionsUpdate": { "agentId": "agent-1", "sessionId": "s1", "configOptions": options } });
    world.apply(serde_json::from_value(update).expect("an update"));
    assert_eq!(world.state.current_model("s1").as_deref(), Some("m3"));
    world.apply(Event::ControlSet(effect, None));
    assert_eq!((world.saved_effort("m1"), world.saved_effort("m3")), (None, None), "{}", world.saved);
}

/// The agent goes to m2 by itself, as it offers nothing else for a while, and the user picks m2:
/// nothing needs sending, and the chat stays there when m3 is offered again.
#[test]
fn a_picked_model_that_the_chat_is_on_already_counts_as_picked() {
    let mut world = World::live(Case { native: false, running: false, own: (0, 0), offered: 3, saved: None, resets_mode: false });
    world.step(&Step::Model(2));
    world.settle().expect("it comes to rest");
    world.model = "m2".into();
    let options = json!([select("model", "model", "m2", &["m2"]), select("effort", "thought_level", "low", &EFFORTS)]);
    let update = json!({ "_onConfigOptionsUpdate": { "agentId": "agent-1", "sessionId": "s1", "configOptions": options } });
    world.apply(serde_json::from_value(update).expect("an update"));
    world.step(&Step::Model(1));
    world.settle().expect("it comes to rest");
    world.update();
    world.settle().expect("it comes to rest");
    assert_eq!(world.model, "m2");
}

/// Only what the user chose is saved. An effort the app looked up, and the chat is on already,
/// would undo what another chat saved meanwhile.
#[test]
fn an_effort_the_app_looked_up_is_not_saved_again() {
    let mut world = World::live(Case { native: false, running: false, own: (0, 0), offered: 3, saved: None, resets_mode: false });
    world.step(&Step::Favorite(2, 0));
    world.settle().expect("it comes to rest");
    world.step(&Step::Model(2));
    world.step(&Step::Elsewhere(2));
    let elsewhere = world.saved["modelValues"]["m3"].clone();
    assert_ne!(elsewhere["effort"], "low");
    world.settle().expect("it comes to rest");
    assert_eq!(world.saved["modelValues"]["m3"], elsewhere);
}

/// The user picks m2, m1 again and an effort. The agent refuses m2, so the effort is m1's.
#[test]
fn an_effort_set_while_the_agent_refuses_a_model_stays_with_the_one_picked_again() {
    let mut world = World::live(Case { native: false, running: false, own: (0, 0), offered: 3, saved: None, resets_mode: false });
    world.step(&Step::Effort(0));
    world.settle().expect("it comes to rest");
    world.step(&Step::Model(1));
    world.step(&Step::Refuse);
    world.answer(0);
    world.step(&Step::Model(0));
    world.step(&Step::Effort(1));
    // The saved options are read before the refusal comes.
    world.answer(1);
    world.settle().expect("it comes to rest");
    assert_eq!((world.model.as_str(), world.effort.as_str()), ("m1", "high"));
    assert_eq!(world.saved["modelValues"]["m1"]["effort"], "high");
}

/// m2 has another effort in this chat than another chat saved for it since. The pick brings the
/// saved one, also when the agent is on it already.
#[test]
fn an_effort_the_app_looked_up_is_not_undone() {
    let mut world = World::live(Case { native: false, running: false, own: (0, 0), offered: 3, saved: None, resets_mode: false });
    for step in [Step::Model(1), Step::Effort(1), Step::Model(0)] {
        world.step(&step);
        world.settle().expect("it comes to rest");
    }
    // What the agent starts m2 with.
    world.saved = merge_picks(&world.saved, &json!({ "modelValues": { "m2": { "effort": "low" } } }));
    world.step(&Step::Model(1));
    world.settle().expect("it comes to rest");
    assert_eq!((world.model.as_str(), world.effort.as_str()), ("m2", "low"));
}

/// A favorite whose effort the agent starts its model with is saved for the other chats too.
#[test]
fn a_favorites_effort_that_is_there_already_is_saved() {
    let mut world = World::live(Case { native: false, running: false, own: (0, 0), offered: 3, saved: None, resets_mode: false });
    world.step(&Step::Favorite(1, 0));
    world.settle().expect("it comes to rest");
    assert_eq!((world.model.as_str(), world.effort.as_str()), ("m2", "low"));
    assert_eq!(world.saved["modelValues"]["m2"]["effort"], "low");
}

/// The app's restore brings the chat back to m3 when the user sets an effort: it is m3's.
#[test]
fn an_effort_set_while_the_restore_sends_its_model_is_saved_for_that_model() {
    let mut world = World::new(Case { native: false, running: false, own: (2, 0), offered: 3, saved: None, resets_mode: false });
    // The chat's log, then the agent, which opens it on m1.
    world.answer(0);
    world.answer(0);
    assert_eq!((world.model.as_str(), world.state.current_model("s1").as_deref()), ("m3", Some("m1")));
    world.step(&Step::Effort(1));
    world.settle().expect("it comes to rest");
    assert_eq!((world.model.as_str(), world.effort.as_str()), ("m3", "high"));
    assert_eq!(world.saved["modelValues"]["m3"]["effort"], "high");
}

/// The app is bringing back m2 when the user picks m1, which the chat still shows. The agent has
/// to hear of it, or the chat would end on m2.
#[test]
fn a_model_picked_while_the_app_sends_another_wins() {
    let mut world = World::live(Case { native: false, running: false, own: (0, 0), offered: 3, saved: None, resets_mode: false });
    world.step(&Step::Model(1));
    world.settle().expect("it comes to rest");
    world.model = "m1".into();
    let options = json!([select("model", "model", "m1", &["m1"]), select("effort", "thought_level", "low", &EFFORTS)]);
    let update = json!({ "_onConfigOptionsUpdate": { "agentId": "agent-1", "sessionId": "s1", "configOptions": options } });
    world.apply(serde_json::from_value(update).expect("an update"));
    world.settle().expect("it comes to rest");
    world.update();
    assert_eq!(world.model, "m2", "the app has sent it");
    world.step(&Step::Model(0));
    // The saved options are read before the agent's answer comes.
    world.answer(1);
    world.settle().expect("it comes to rest");
    assert_eq!(world.model, "m1");
}
