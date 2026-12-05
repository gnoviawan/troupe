//! `deleteHistorySession`'s host calls in order: the agent forgets the
//! session when it can, then the durable history goes, and only then the
//! chat and its tab.

use serde_json::{Value, json};

use super::{Effect, Env, Event, State, step};
use crate::Ids;

struct NoIds;

impl Ids for NoIds {
    fn next_id(&mut self) -> String {
        unreachable!("a delete draws no id")
    }
}

fn run(state: &mut State, event: Event) -> Vec<Effect> {
    let mut env = Env {
        now: 1_000.0,
        ids: &mut NoIds,
        server_history: false,
    };
    step(state, event, &mut env)
}

fn host_calls(effects: &[Effect]) -> Vec<Effect> {
    effects.iter().filter(|e| !matches!(e, Effect::Log { .. })).cloned().collect()
}

fn state(delete_advertised: bool) -> State {
    let caps = if delete_advertised {
        json!({ "sessionCapabilities": { "delete": {} } })
    } else {
        json!({ "sessionCapabilities": {} })
    };
    let row = |id: &str| {
        let Value::Object(row) = json!({ "id": id, "agentId": "agent-1", "projectId": "p" }) else { unreachable!() };
        row
    };
    let mut state = State { session_index: vec![row("s1"), row("s2")], ..State::default() };
    state.agents.insert("agent-1".into(), json!({ "capabilities": caps }));
    state
}

fn indexed(state: &State) -> Vec<&str> {
    state.session_index.iter().filter_map(|e| e.get("id").and_then(Value::as_str)).collect()
}

#[test]
fn an_agent_that_deletes_forgets_first_then_the_history_then_the_chat() {
    let mut state = state(true);
    let fx = run(&mut state, Event::DeleteHistorySession("s1".into()));
    let forget = Effect::DeleteAgentSession { agent_id: "agent-1".into(), session_id: "s1".into() };
    assert_eq!(host_calls(&fx), std::slice::from_ref(&forget));
    // A refused `session/delete` only logs: the history still goes.
    let fx = run(&mut state, Event::SessionCommandFailed(forget, "unsupported".into()));
    let payload = Effect::DeleteSessionPayload { session_id: "s1".into() };
    assert_eq!(host_calls(&fx), std::slice::from_ref(&payload));
    assert_eq!(indexed(&state), ["s1", "s2"]);
    let fx = run(&mut state, Event::SessionCommandDone(payload, Value::Bool(true)));
    assert_eq!(
        host_calls(&fx),
        [
            Effect::CloseChatTab { session_id: "s1".into() },
            Effect::DeleteSessionTempFiles { session_id: "s1".into() },
        ]
    );
    assert_eq!(indexed(&state), ["s2"]);
}

#[test]
fn an_agent_without_delete_goes_straight_to_the_history() {
    let mut state = state(false);
    let fx = run(&mut state, Event::DeleteHistorySession("s1".into()));
    assert_eq!(host_calls(&fx), [Effect::DeleteSessionPayload { session_id: "s1".into() }]);
}

#[test]
fn a_refused_history_delete_keeps_the_chat() {
    let mut state = state(false);
    let payload = Effect::DeleteSessionPayload { session_id: "s1".into() };
    let fx = run(&mut state, Event::SessionCommandFailed(payload, "io".into()));
    assert!(host_calls(&fx).is_empty());
    assert_eq!(indexed(&state), ["s1", "s2"]);
}
