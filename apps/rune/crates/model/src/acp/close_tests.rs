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
    let mut state = State { session_index: vec![row("s1"), row("s2")].into(), ..State::default() };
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
            Effect::DeleteSessionTempFiles { session_id: "s1".into(), deleted: true, queued: Vec::new() },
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
fn an_agent_with_unknown_capabilities_is_asked_but_a_live_one_without_delete_is_not() {
    // Not live and the agent never reported its capabilities: React still asks it.
    let mut state = state(false);
    state.agents.clear();
    let fx = run(&mut state, Event::DeleteHistorySession("s1".into()));
    assert_eq!(host_calls(&fx), [Effect::DeleteAgentSession { agent_id: "agent-1".into(), session_id: "s1".into() }]);
    // Live on an agent whose capabilities lack delete: straight to the history.
    let mut state = state_live(false);
    let fx = run(&mut state, Event::DeleteHistorySession("s1".into()));
    assert_eq!(host_calls(&fx), [Effect::DeleteSessionPayload { session_id: "s1".into() }]);
    // Live with unknown capabilities: `unknown` needs a session that is not live.
    let mut state = state_live(false);
    state.agents.clear();
    let fx = run(&mut state, Event::DeleteHistorySession("s1".into()));
    assert_eq!(host_calls(&fx), [Effect::DeleteSessionPayload { session_id: "s1".into() }]);
}

#[test]
fn a_live_chat_is_closed_when_its_history_goes() {
    let mut state = state_live(true);
    let payload = Effect::DeleteSessionPayload { session_id: "s1".into() };
    run(&mut state, Event::SessionCommandDone(payload, Value::Bool(true)));
    let session = &state.sessions["s1"];
    assert_eq!(session.status, super::types::SessionStatus::Closed);
    assert!(!session.active_turn);
    assert_eq!(session.rest.get("launchFirstTurnBlocks"), Some(&Value::Null));
}

fn state_live(delete_advertised: bool) -> State {
    let mut state = state(delete_advertised);
    let session = json!({
        "id": "s1", "agentId": "agent-1", "status": "active", "title": null,
        "activeTurn": true, "openTurnId": "t1"
    });
    state.sessions.insert("s1".into(), serde_json::from_value(session).expect("a session"));
    state.messages.insert("s1".into(), Vec::new());
    state
}

#[test]
fn a_refused_history_delete_keeps_the_chat() {
    let mut state = state(false);
    let payload = Effect::DeleteSessionPayload { session_id: "s1".into() };
    let fx = run(&mut state, Event::SessionCommandFailed(payload, "io".into()));
    assert!(host_calls(&fx).is_empty());
    assert_eq!(indexed(&state), ["s1", "s2"]);
}

#[test]
fn a_delete_stops_an_open_of_a_chat_the_index_never_held() {
    let mut state = state(false);
    let open = super::history::OpenHistoryRequest("ghost".into(), None, Default::default());
    let fx = run(&mut state, Event::OpenHistorySession(open));
    let id = fx
        .iter()
        .find_map(|e| match e {
            Effect::ReadSessionPayload { read: super::window::PayloadRead::HistoryTail(id), .. } => Some(*id),
            _ => None,
        })
        .expect("an open in flight");
    let current = |state: &State| state.open_of(id).is_some_and(|open| state.open_current(open));
    assert!(current(&state));
    run(&mut state, Event::DeleteHistorySession("ghost".into()));
    // Without the invalidation the open is still current (it was never indexed, so the
    // missing row does not stop it) and its late answer would bring the chat back.
    assert!(!current(&state), "the delete supersedes the open");
}
