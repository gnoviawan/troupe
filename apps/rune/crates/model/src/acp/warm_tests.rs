use serde_json::json;

use super::super::{Env, Event, State, step};
use crate::Ids;

struct Counter(u64);

impl Ids for Counter {
    fn next_id(&mut self) -> String {
        self.0 += 1;
        format!("id-{}", self.0)
    }
}

const KEY: &str = "claude\u{0}/c\u{0}";

/// The launcher's prepared session on `claude` in /c, for project `p`.
fn warmed(selected: Option<&str>) -> State {
    let mut s: State = serde_json::from_value(json!({
        "sessions": {
            "warm": { "id": "warm", "agentId": "agent-1", "status": "active", "title": null, "activeTurn": false, "openTurnId": null, "lastError": null, "projectId": "p" }
        },
        "messages": {}, "toolCalls": {}, "plans": {}, "commands": {}, "commandsSeq": {}, "sessionUsage": {},
        "sessionIndex": [], "pendingPermissions": {}, "pendingQuestions": {}, "pendingElicitations": {},
        "pendingBrowserConsents": {},
        "agentStatus": { "agent-1": "connected" },
        "turnEndNotices": {}, "promptQueues": {}, "suppressQueueFlush": {},
        "agentOptionsCache": {},
        "configToLiveAgent": { "claude\u{0}/c": "agent-1" },
        "activeSessionId": null,
        "preparedSessions": { KEY: "warm" },
        "prepareChatErrors": {},
        "agentSwitches": {},
        "agents": { "agent-1": { "capabilities": {} } },
        "pendingSignIn": {}, "autoOpenBrowserUrl": {}, "launchingSessionIds": {}, "discoveredSessions": {},
        "agentConfigs": [{ "id": "claude", "name": "Claude", "command": "c" }, { "id": "gemini", "name": "Gemini", "command": "g" }],
        "book": { "seq": 0, "historyWatermarks": {} }
    }))
    .expect("a state");
    s.selected_agent_config_id = selected.map(str::to_owned);
    s
}

fn claim(s: &mut State) {
    let mut ids = Counter(0);
    let mut env = Env { now: 1_000.0, ids: &mut ids, server_history: true };
    step(s, Event::ClaimPreparedChat(KEY.into(), "p".into(), 7), &mut env);
}

#[test]
fn claiming_the_selected_agents_warm_session_seeds_the_next_one() {
    let mut s = warmed(Some("claude"));
    claim(&mut s);
    assert!(!s.prepared_sessions.values().any(|id| id == "warm"), "the claimed session leaves the pool");
    assert!(s.prepare_keys_in_flight().contains(&KEY.to_owned()), "the pool refills for the selected agent");
}

#[test]
fn claiming_another_agents_warm_session_leaves_the_pool_empty() {
    for selected in [None, Some("gemini")] {
        let mut s = warmed(selected);
        claim(&mut s);
        assert!(s.prepare_keys_in_flight().is_empty(), "no refill when {selected:?} is selected");
    }
}

/// Something else dropped the session, and the slot was left (#1204).
#[test]
fn a_slot_whose_session_is_gone_is_not_claimed() {
    use super::super::types::SessionStatus;
    let gone: [fn(&mut State); 3] = [
        |s| s.sessions.get_mut("warm").expect("warm").status = SessionStatus::Closed,
        |s| drop(s.sessions.remove("warm")),
        |s| drop(s.agent_status.insert("agent-1".into(), json!("error"))),
    ];
    for gone in gone {
        let mut s = warmed(None);
        gone(&mut s);
        let mut ids = Counter(0);
        let mut env = Env { now: 1_000.0, ids: &mut ids, server_history: true };
        let effects = step(&mut s, Event::ClaimPreparedChat(KEY.into(), "p".into(), 7), &mut env);
        let answers = |effect: &super::super::Effect| matches!(effect, super::super::Effect::ActionResolved { value, .. } if value.is_null());
        assert!(effects.iter().any(answers), "{effects:?}");
        assert!(s.prepared_sessions.is_empty());
    }
}
