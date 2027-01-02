use serde_json::json;

use super::*;
use crate::acp::turn::AgentWorkingEvent;
use crate::acp::{Env, Event, step};

struct Ids(u32);

impl crate::Ids for Ids {
    fn next_id(&mut self) -> String {
        self.0 += 1;
        format!("id-{}", self.0)
    }
}

fn chat(opencode: bool) -> State {
    let mut state = State::default();
    let session = json!({ "id": "s", "agentId": "a", "status": "active", "title": null, "activeTurn": false, "openTurnId": null });
    state.sessions.insert("s".into(), serde_json::from_value(session).unwrap());
    let caps = if opencode { json!({ "_meta": { "troupe/opencode": { "version": "2.7.0" } } }) } else { json!({}) };
    state.agents.insert("a".into(), json!({ "capabilities": caps }));
    state
}

fn apply(state: &mut State, event: Event) {
    step(state, event, &mut Env { now: 1000.0, ids: &mut Ids(0), server_history: true });
}

fn working(working: bool) -> Event {
    Event::AgentWorking(AgentWorkingEvent { agent_id: "a".into(), session_id: "s".into(), working })
}

fn chunk() -> Event {
    let event = json!({ "sessionId": "s", "role": "agent", "messageId": "m2", "content": { "type": "text", "text": "Done." } });
    Event::MessageChunk(serde_json::from_value(event).unwrap(), None)
}

#[test]
fn replies_outside_a_turn_settle_when_the_work_ends() {
    let mut state = chat(true);
    apply(&mut state, working(true));
    apply(&mut state, chunk());
    state.sessions.get_mut("s").unwrap().opencode_notice =
        Some(crate::acp::types::OpencodeNotice { retry_attempt: Some(2.0), ..Default::default() });
    assert!(state.opencode_working("s"));
    assert!(state.messages["s"][0].streaming);
    apply(&mut state, working(false));
    assert!(!state.opencode_working("s"));
    assert!(!state.messages["s"][0].streaming);
    assert!(state.sessions["s"].opencode_notice.is_none());
}

#[test]
fn other_agents_keep_their_behavior() {
    let mut state = chat(false);
    apply(&mut state, working(true));
    apply(&mut state, chunk());
    assert!(!state.opencode_working("s"));
    apply(&mut state, working(false));
    assert!(state.messages["s"][0].streaming);
}

#[test]
fn only_the_hosts_mark_starts_a_follow_up() {
    let of = |id: &str| is_follow_up(json!({ "toolCallId": id }).as_object().unwrap());
    assert!(of("troupe-trace:info:followup-ab12"));
    assert!(of("switch-splice:old:troupe-trace:info:followup-ab12"));
    assert!(!of("troupe-trace:info:ab12"));
    assert!(!of("call_1"));
}
