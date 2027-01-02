use serde_json::json;

use super::*;
use crate::Ids;
use crate::acp::history::OpenHistoryRequest;
use crate::acp::opencode::CAPABILITY;
use crate::acp::{Env, Event, step};

const CONFIG: &str = "acp-registry:opencode";

struct Counter(u32);

impl Ids for Counter {
    fn next_id(&mut self) -> String {
        self.0 += 1;
        format!("id{}", self.0)
    }
}

fn run(state: &mut State, event: Event) -> Vec<Effect> {
    let mut ids = Counter(0);
    step(state, event, &mut Env { now: 1_000.0, ids: &mut ids, server_history: true })
}

fn caps(adapted: bool) -> Value {
    let mut caps = json!({ "loadSession": true, "sessionCapabilities": { "resume": {}, "delete": {} } });
    if adapted {
        caps["_meta"] = json!({ CAPABILITY: { "version": "2.7.0" } });
    }
    caps
}

fn find(fx: &[Effect], wanted: fn(&Effect) -> bool) -> Option<Effect> {
    fx.iter().find(|e| wanted(e)).cloned()
}

/// What follows a resume that found no session.
fn missed(adapted: bool) -> (State, Vec<Effect>) {
    let mut value = serde_json::to_value(State::default()).unwrap();
    value["agentConfigs"] = json!([{ "id": CONFIG, "name": "OpenCode", "command": "opencode", "args": ["acp"] }]);
    let mut state: State = serde_json::from_value(value).unwrap();
    let fx = run(&mut state, Event::OpenHistorySession(OpenHistoryRequest("s1".into(), None, 7)));
    let payload = json!({ "metadata": { "id": "s1", "agentId": "old", "agentConfigId": CONFIG, "cwd": "/work", "lastSeq": 0 }, "messages": [], "toolCalls": [] });
    let read = find(&fx, |e| matches!(e, Effect::ReadSessionPayload { .. })).expect("read");
    let fx = run(&mut state, Event::SessionPayloadRead(read, Ok(Some(payload))));
    let list = find(&fx, |e| matches!(e, Effect::ListHostAgents { .. })).expect("list");
    let fx = run(&mut state, Event::AgentCommandDone(list, json!([])));
    let spawn = find(&fx, |e| matches!(e, Effect::SpawnAgent { .. })).expect("spawn");
    let fx = run(&mut state, Event::AgentCommandDone(spawn, json!({ "agentId": "a1", "capabilities": caps(adapted) })));
    let resume = find(&fx, |e| matches!(e, Effect::ResumeSession { .. })).expect("resume");
    let fx = run(&mut state, Event::AgentCommandFailed(resume, "Session not found: s1".into(), Some("not_found".into())));
    (state, fx)
}

#[test]
fn a_session_opencode_lacks_is_not_loaded_again() {
    let loads = |fx: &[Effect]| fx.iter().any(|e| matches!(e, Effect::LoadSession { .. }));
    assert!(loads(&missed(false).1));
    let (state, fx) = missed(true);
    assert!(!loads(&fx), "{fx:?}");
    assert!(!state.history_opening("s1"));
}

fn with_session(status: &str) -> State {
    let mut state = State::default();
    let session = json!({ "id": "s", "agentId": "a", "status": status, "title": null, "activeTurn": false, "openTurnId": null });
    state.sessions.insert("s".into(), serde_json::from_value(session).unwrap());
    state
}

#[test]
fn only_a_stopped_opencode_chat_asks() {
    let state = State::default();
    assert!(state.stopped_opencode_chat("s", Some(CONFIG)));
    assert!(!state.stopped_opencode_chat("s", Some("acp-registry:claude-acp")));
    assert!(!state.stopped_opencode_chat("s", None));
    assert!(!with_session("active").stopped_opencode_chat("s", Some(CONFIG)));
    let mut closed = with_session("closed");
    assert!(closed.stopped_opencode_chat("s", Some(CONFIG)));
    closed.agents.insert("a".into(), json!({ "capabilities": caps(false) }));
    assert!(!closed.stopped_opencode_chat("s", Some(CONFIG)));
    closed.agents.insert("a".into(), json!({ "capabilities": caps(true) }));
    assert!(closed.stopped_opencode_chat("s", None));
}

fn first_step(fx: &[Effect]) -> Effect {
    find(fx, |e| matches!(e, Effect::DeleteAgentSession { .. } | Effect::DeleteSessionPayload { .. })).expect("a delete")
}

#[test]
fn a_delete_follows_the_users_choice() {
    let mut state = with_session("closed");
    state.agents.insert("a".into(), json!({ "capabilities": caps(true) }));
    let history = Effect::DeleteSessionPayload { session_id: "s".into() };
    let agent = Effect::DeleteAgentSession { agent_id: "a".into(), session_id: "s".into() };

    state.choose_opencode_delete("s", false);
    assert_eq!(first_step(&run(&mut state, Event::DeleteHistorySession("s".into()))), history);
    assert_eq!(first_step(&run(&mut state, Event::DeleteHistorySession("s".into()))), agent, "a choice holds once");
    assert!(!state.deletes_stored_opencode("s"));

    let mut state = State::default();
    state.choose_opencode_delete("s", true);
    let step = first_step(&run(&mut state, Event::DeleteHistorySession("s".into())));
    assert_eq!(step, Effect::DeleteAgentSession { agent_id: String::new(), session_id: "s".into() });
    assert!(state.deletes_stored_opencode("s"));
    assert_eq!(first_step(&run(&mut state, Event::SessionCommandDone(step, json!({})))), history);
    assert!(!state.deletes_stored_opencode("s"));
}

#[test]
fn the_trace_of_a_continued_chat_is_a_handoff() {
    use crate::acp::tool_extras::{TraceKind, parse};
    let call = json!({ "toolCallId": "troupe-trace:info:handoff-1", "title": "t" });
    assert_eq!(parse(call.as_object().unwrap()).unwrap().kind, TraceKind::Handoff);
}
