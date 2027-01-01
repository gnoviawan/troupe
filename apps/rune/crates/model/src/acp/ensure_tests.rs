use serde_json::{Value, json};

use super::super::{Effect, Env, Event, State, step};
use crate::Ids;

struct Counter(u64);

impl Ids for Counter {
    fn next_id(&mut self) -> String {
        self.0 += 1;
        format!("id-{}", self.0)
    }
}

fn apply(state: &mut State, event: Event) -> Vec<Effect> {
    let mut ids = Counter(0);
    let mut env = Env { now: 1_000.0, ids: &mut ids, server_history: true };
    step(state, event, &mut env)
}

fn launcher() -> State {
    let mut value = serde_json::to_value(State::default()).expect("a state");
    value["agentConfigs"] = json!([{ "id": "claude", "name": "Claude", "command": "c" }]);
    serde_json::from_value(value).expect("a state")
}

/// Warm `claude` in /w. The agent it gets is `next` when one had to start.
fn warm(s: &mut State, next: &str) -> String {
    let mut fx = apply(s, Event::PrewarmAgent("claude".into(), "/w".into()));
    if let Some(at) = fx.iter().position(|e| matches!(e, Effect::SpawnAgent { .. })) {
        apply(s, Event::AgentCommandDone(fx.swap_remove(at), json!({ "agentId": next })));
        s.agent_status.insert(next.into(), json!("connected"));
    }
    s.config_to_live_agent.get("claude\u{0}/w").and_then(Value::as_str).expect("a warm agent").to_owned()
}

#[test]
fn a_flipped_acp_v2_switch_starts_a_new_agent_and_restarts_no_running_chat() {
    let mut s = launcher();
    assert_eq!(warm(&mut s, "agent-1"), "agent-1");
    s.book.acp_v2_agents = json!(["codex"]);
    assert_eq!(warm(&mut s, "agent-2"), "agent-1", "another agent was switched");

    s.book.acp_v2_agents = json!(["codex", "claude"]);
    assert!(!s.runs_current_launch("agent-1", "claude", "/w", None));
    assert!(s.runs_current_account("agent-1", "claude", "/w", None));
    assert_eq!(warm(&mut s, "agent-2"), "agent-2");
    s.book.acp_v2_agents = json!(["codex"]);
    assert_eq!(warm(&mut s, "agent-3"), "agent-3");
}
