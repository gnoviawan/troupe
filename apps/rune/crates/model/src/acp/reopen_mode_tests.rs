use std::collections::VecDeque;

use serde_json::{Value, json};

use crate::Ids;
use crate::acp::{Effect, Env, Event, OpenHistoryRequest, State, step};

const MODES: [&str; 4] = ["default", "acceptEdits", "auto", "bypassPermissions"];

struct Counter(u32);

impl Ids for Counter {
    fn next_id(&mut self) -> String {
        self.0 += 1;
        format!("id{}", self.0)
    }
}

fn select(id: &str, current: &str, values: &[&str]) -> Value {
    let values: Vec<Value> = values.iter().map(|v| json!({ "value": v, "name": v })).collect();
    json!({ "id": id, "name": id, "category": id, "type": "select", "currentValue": current, "options": values })
}

/// An agent that opens the chat on `m1` in `mode`.
struct World {
    state: State,
    ids: Counter,
    model: String,
    mode: String,
    offered: Vec<&'static str>,
    /// The mode the agent goes to when its model changes.
    after_switch: Option<&'static str>,
    marked: bool,
    refuse: bool,
    saved: Value,
    /// What the client set.
    set: Vec<String>,
    opened: bool,
}

impl World {
    fn new(mode: &str) -> Self {
        let mut value = serde_json::to_value(State::default()).expect("a state");
        value["agentConfigs"] = json!([{ "id": "cfg-1", "name": "Agent", "command": "agent" }]);
        value["agents"] = json!({ "agent-1": { "id": "agent-1", "capabilities": { "loadSession": true }, "authMethods": [] } });
        value["agentStatus"] = json!({ "agent-1": "connected" });
        value["configToLiveAgent"] = json!({ "cfg-1\u{0}/work\u{0}project\u{0}p1": "agent-1" });
        value["sessionIndex"] = json!([{ "id": "s1", "title": "Chat" }]);
        Self {
            state: serde_json::from_value(value).expect("a state"),
            ids: Counter(0),
            model: "m1".into(),
            mode: mode.into(),
            offered: vec!["m1", "m2"],
            after_switch: None,
            marked: true,
            refuse: false,
            saved: Value::Null,
            set: Vec::new(),
            opened: false,
        }
    }

    fn controls(model: &str, mode: &str, offered: &[&str]) -> Value {
        let modes: Vec<Value> = MODES.iter().map(|id| json!({ "id": id, "name": id })).collect();
        json!({
            "modes": { "currentModeId": mode, "availableModes": modes },
            "configOptions": [select("model", model, offered), select("mode", mode, &MODES)],
        })
    }

    fn now(&self) -> Value {
        Self::controls(&self.model, &self.mode, &self.offered)
    }

    fn apply(&mut self, event: Event) -> Vec<Effect> {
        let mut env = Env { now: 1_000.0, ids: &mut self.ids, server_history: true };
        step(&mut self.state, event, &mut env)
    }

    fn answer(&mut self, effect: Effect, kept: &str) -> Option<Event> {
        Some(match effect.clone() {
            Effect::ReadSessionPayload { .. } => {
                let mut payload = Self::controls("m2", kept, &["m1", "m2"]);
                payload["metadata"] = json!({ "id": "s1", "agentId": "agent-1", "agentConfigId": "cfg-1", "cwd": "/work",
                    "projectId": "p1", "title": "Chat", "status": "closed", "createdAt": 5, "lastSeq": 1 });
                payload["messages"] = json!([]);
                payload["toolCalls"] = json!([]);
                Event::SessionPayloadRead(effect, Ok(Some(payload)))
            }
            Effect::ListHostAgents { .. } => Event::AgentCommandDone(effect, json!([])),
            Effect::LoadSession { .. } => {
                let mut reply = self.now();
                if self.marked {
                    let reach = json!({ "default": [1, 1], "acceptEdits": [3, 3], "auto": [5, 5], "bypassPermissions": [7, 7] });
                    reply["modes"]["_meta"] = json!({ "troupe/keepMode": { "mode": kept, "reach": reach } });
                }
                Event::AgentCommandDone(effect, reply)
            }
            Effect::SetMode { mode_id, .. } => {
                self.set.push(mode_id.clone());
                if self.refuse {
                    return Some(Event::ControlFailed(effect, "refused".into(), None));
                }
                self.mode = mode_id;
                Event::ControlSet(effect, None)
            }
            Effect::SetConfigOption { config_id, value, .. } => {
                let value = value.as_str().expect("a choice").to_owned();
                self.set.push(value.clone());
                if config_id == "model" {
                    self.model = value;
                    if let Some(mode) = self.after_switch {
                        self.mode = mode.into();
                    }
                } else {
                    self.mode = value;
                }
                Event::ControlSet(effect, self.now()["configOptions"].as_array().cloned())
            }
            Effect::ReadComposerOptions { .. } => Event::ComposerOptionsRead(effect, self.saved.clone()),
            Effect::EndReplay { .. } => Event::ReplayEnd(effect),
            Effect::ActionResolved { request: 7, .. } => {
                self.opened = true;
                return None;
            }
            _ => return None,
        })
    }

    fn settle(&mut self, event: Event, kept: &str) {
        let mut queue = VecDeque::from([event]);
        while let Some(event) = queue.pop_front() {
            for effect in self.apply(event) {
                queue.extend(self.answer(effect, kept));
            }
        }
    }

    fn open(&mut self, kept: &str) {
        self.settle(Event::OpenHistorySession(OpenHistoryRequest("s1".into(), None, 7)), kept);
        assert!(self.opened, "the open ends");
    }

    fn update(&mut self) {
        let options = self.now()["configOptions"].clone();
        let update = json!({ "_onConfigOptionsUpdate": { "agentId": "agent-1", "sessionId": "s1", "configOptions": options } });
        self.settle(serde_json::from_value(update).expect("an update"), "");
    }
}

#[test]
fn a_stricter_saved_mode_comes_back_after_the_model() {
    let mut world = World::new("default");
    world.after_switch = Some("auto");
    world.open("default");
    assert_eq!(world.set, ["m2", "default"]);
    assert_eq!(world.mode, "default");
}

#[test]
fn it_comes_back_also_without_the_saved_model() {
    let mut world = World::new("auto");
    world.offered = vec!["m1", "m3"];
    world.open("acceptEdits");
    assert_eq!(world.set, ["acceptEdits"]);
}

#[test]
fn a_looser_saved_mode_is_never_set() {
    let mut world = World::new("default");
    world.open("bypassPermissions");
    assert_eq!(world.set, ["m2"]);
    assert_eq!(world.mode, "default");
}

#[test]
fn a_refused_mode_still_ends_the_open() {
    let mut world = World::new("auto");
    world.refuse = true;
    world.open("default");
    assert_eq!(world.set, ["m2", "default"]);
    assert_eq!(world.mode, "auto");
}

#[test]
fn without_the_hosts_word_the_mode_is_left_alone() {
    let mut world = World::new("auto");
    world.marked = false;
    world.open("default");
    assert_eq!(world.set, ["m2"]);
}

#[test]
fn a_mode_the_user_picked_meanwhile_stays() {
    let mut world = World::new("auto");
    world.refuse = true;
    world.open("default");
    assert!(world.state.stricter_kept_mode("s1").is_some());
    world.apply(Event::SetMode("s1".into(), "bypassPermissions".into()));
    assert_eq!(world.state.stricter_kept_mode("s1"), None);
}

#[test]
fn another_chats_looser_mode_does_not_reach_a_reopened_chat() {
    let mut world = World::new("acceptEdits");
    world.saved = json!({ "configValues": { "mode": "bypassPermissions" }, "modelValues": {} });
    world.open("acceptEdits");
    world.update();
    assert_eq!(world.mode, "acceptEdits");

    let mut world = World::new("acceptEdits");
    world.saved = json!({ "configValues": { "mode": "default" }, "modelValues": {} });
    world.open("acceptEdits");
    world.update();
    assert_eq!(world.mode, "default", "a stricter one may");
}
