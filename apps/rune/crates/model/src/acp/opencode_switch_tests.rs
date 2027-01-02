use serde_json::{Value, json};

use crate::Ids;
use crate::acp::opencode::CAPABILITY;
use crate::acp::switch_run::SwitchRequest;
use crate::acp::{Effect, Env, Event, State, step};

const OC: &str = "acp-registry:opencode";

struct Counter(u64);

impl Ids for Counter {
    fn next_id(&mut self) -> String {
        self.0 += 1;
        format!("id-{}", self.0)
    }
}

fn apply(state: &mut State, event: Event) -> Vec<Effect> {
    let mut ids = Counter(0);
    step(state, event, &mut Env { now: 1_000.0, ids: &mut ids, server_history: true })
}

fn chat() -> State {
    let mut value = serde_json::to_value(State::default()).expect("a state");
    value["agentConfigs"] = json!([{ "id": OC, "name": "OpenCode", "command": "opencode", "args": ["acp"] }]);
    value["sessions"] = json!({ "s1": { "id": "s1", "agentId": "old", "status": "active", "title": null,
        "activeTurn": false, "openTurnId": null, "cwd": "/w", "createdAt": 1 } });
    value["messages"] = json!({ "s1": [] });
    serde_json::from_value(value).expect("a state")
}

fn spawn(fx: &[Effect]) -> Effect {
    fx.iter().find(|e| matches!(e, Effect::SpawnAgent { .. })).unwrap_or_else(|| panic!("no spawn in {fx:?}")).clone()
}

fn opened_on(fx: &[Effect]) -> Vec<String> {
    fx.iter().filter_map(|e| if let Effect::NewSession { agent_id, .. } = e { Some(agent_id.clone()) } else { None }).collect()
}

fn spawned(s: &mut State, fx: &[Effect], agent: &str, adapted: bool) -> Vec<Effect> {
    let caps: Value = if adapted { json!({ "_meta": { CAPABILITY: { "version": "2.7.0" } } }) } else { json!({}) };
    apply(s, Event::AgentCommandDone(spawn(fx), json!({ "agentId": agent, "capabilities": caps })))
}

fn arm(s: &mut State) -> Vec<Effect> {
    apply(s, Event::ArmAgentSwitch("s1".into(), OC.into(), 1))
}

fn switch(s: &mut State) -> Vec<Effect> {
    apply(s, Event::SwitchAgent(SwitchRequest("s1".into(), OC.into(), None, 2)))
}

#[test]
fn a_switch_leaves_the_warm_process_alone() {
    let mut s = chat();
    let fx = arm(&mut s);
    let fx = spawned(&mut s, &fx, "warm", true);
    let create = fx.iter().find(|e| matches!(e, Effect::NewSession { .. })).expect("a warm session").clone();
    apply(&mut s, Event::AgentCommandDone(create, json!({ "sessionId": "w1" })));
    assert!(s.prepared_sessions.values().any(|id| id == "w1"));
    let fx = switch(&mut s);
    assert!(opened_on(&fx).is_empty(), "{fx:?}");
    let fx = spawned(&mut s, &fx, "own", true);
    assert_eq!(opened_on(&fx), ["own"]);
}

#[test]
fn a_switch_that_joined_the_warm_spawn_starts_over() {
    let mut s = chat();
    let fx = arm(&mut s);
    assert!(opened_on(&switch(&mut s)).is_empty());
    let fx = spawned(&mut s, &fx, "warm", true);
    assert_eq!(opened_on(&fx), ["warm"]);
    let fx = spawned(&mut s, &fx, "own", true);
    assert_eq!(opened_on(&fx), ["own"]);
}

#[test]
fn a_free_process_is_kept_for_the_switch() {
    let mut s = chat();
    let fx = switch(&mut s);
    let fx = spawned(&mut s, &fx, "own", true);
    assert_eq!(opened_on(&fx), ["own"]);
    assert_eq!(s.agent_holder("own"), Some(super::Holder::Chat));
}

#[test]
fn other_agents_share_as_before() {
    let mut s = chat();
    let fx = arm(&mut s);
    spawned(&mut s, &fx, "warm", false);
    assert_eq!(opened_on(&switch(&mut s)), ["warm"]);
}
