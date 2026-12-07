use serde_json::{Value, json};

use super::super::agent_commands::Killer;
use super::super::{CreateOptions, CreateRequest, Effect, Env, Event, State, step};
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

fn session(id: &str, agent: &str, status: &str) -> Value {
    json!({ "id": id, "agentId": agent, "status": status, "title": null, "activeTurn": false, "openTurnId": null, "lastError": null })
}

/// `claude` runs a live chat on agent-1 (/a), an idle warm agent-2 (/b) and the launcher's
/// prepared session on agent-3 (/c); `gemini` has agent-4.
fn live() -> State {
    serde_json::from_value(json!({
        "sessions": {
            "chat": session("chat", "agent-1", "active"),
            "old": session("old", "agent-2", "closed"),
            "warm": session("warm", "agent-3", "active"),
        },
        "messages": {}, "toolCalls": {}, "plans": {}, "commands": {}, "commandsSeq": {}, "sessionUsage": {},
        "sessionIndex": [], "pendingPermissions": {}, "pendingQuestions": {}, "pendingElicitations": {},
        "pendingBrowserConsents": {},
        "agentStatus": { "agent-1": "connected", "agent-2": "connected", "agent-3": "connected", "agent-4": "connected" },
        "turnEndNotices": {}, "promptQueues": {}, "suppressQueueFlush": {},
        "agentOptionsCache": { "claude": { "models": null }, "gemini": { "models": null } },
        "configToLiveAgent": {
            "claude\u{0}/a": "agent-1",
            "claude\u{0}/b": "agent-2",
            "claude\u{0}/c": "agent-3",
            "gemini\u{0}/a": "agent-4"
        },
        "activeSessionId": "chat",
        "preparedSessions": { "claude\u{0}/c\u{0}": "warm" },
        "prepareChatErrors": { "claude\u{0}/d\u{0}": { "kind": "spawn" } },
        "agentSwitches": {},
        "agents": { "agent-1": { "capabilities": {} }, "agent-2": { "capabilities": {} }, "agent-3": { "capabilities": {} }, "agent-4": { "capabilities": {} } },
        "pendingSignIn": {}, "autoOpenBrowserUrl": {}, "launchingSessionIds": {}, "discoveredSessions": {},
        "agentConfigs": [{ "id": "claude", "name": "Claude", "command": "c" }, { "id": "gemini", "name": "Gemini", "command": "g" }],
        "book": { "seq": 0, "historyWatermarks": {} }
    }))
    .expect("a state")
}

fn killed(effects: &[Effect]) -> Vec<String> {
    effects
        .iter()
        .filter_map(|e| match e {
            Effect::KillAgent { agent_id, by: Killer::Quiet } => Some(agent_id.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn an_applied_update_stops_idle_processes_and_keeps_running_chats() {
    let mut s = live();
    let fx = apply(&mut s, Event::AgentUpdateApplied("claude".into(), "2.0.0".into()));
    assert_eq!(killed(&fx), ["agent-2", "agent-3"], "the idle and the warm-pool agents stop; the live chat's stays");
    assert_eq!(s.config_to_live_agent.keys().collect::<Vec<_>>(), ["gemini\u{0}/a"], "every claude key detaches");
    assert!(s.prepared_sessions.is_empty() && s.prepare_chat_errors.is_empty(), "the config's prepares go");
    assert!(!s.agent_options_cache.contains_key("claude"));
    assert!(s.agent_options_cache.contains_key("gemini"));
    assert_eq!(s.pending_restart_version("claude"), Some("2.0.0"));
    assert_eq!(s.sessions["chat"].status, super::super::types::SessionStatus::Active);
}

#[test]
fn a_claimed_prepared_session_protects_its_agent() {
    let mut s = live();
    s.active_session_id = Some("warm".into());
    let fx = apply(&mut s, Event::AgentUpdateApplied("claude".into(), "2.0.0".into()));
    assert_eq!(killed(&fx), ["agent-2"]);
}

#[test]
fn a_deleted_config_stops_every_process_it_ran() {
    let mut s = live();
    let fx = apply(&mut s, Event::AgentConfigDeleted("claude".into()));
    assert_eq!(killed(&fx), ["agent-1", "agent-2", "agent-3"]);
    assert_eq!(s.config_to_live_agent.len(), 1);
    assert!(s.pending_restart_versions.is_empty());
}

fn create(s: &mut State, agent: &str, ephemeral: bool) {
    let options = CreateOptions { ephemeral, ..CreateOptions::default() };
    let fx = apply(s, Event::CreateSession(CreateRequest(agent.into(), "/a".into(), None, Some("p".into()), Some(options), 0)));
    let new_session = fx.into_iter().find(|e| matches!(e, Effect::NewSession { .. })).expect("a session/new");
    apply(s, Event::AgentCommandDone(new_session, json!({ "sessionId": format!("new-{ephemeral}") })));
}

#[test]
fn a_chat_the_user_opens_clears_the_restart_and_a_warm_prepare_does_not() {
    let mut s = live();
    s.pending_restart_versions.insert("gemini".into(), json!("3"));
    create(&mut s, "agent-4", true);
    assert!(s.sessions.contains_key("new-true"));
    assert_eq!(s.pending_restart_version("gemini"), Some("3"), "an ephemeral prepare keeps Restart");
    create(&mut s, "agent-4", false);
    assert!(s.sessions.contains_key("new-false"));
    assert_eq!(s.pending_restart_version("gemini"), None);
}

/// A prewarm of `claude` at /e whose spawn is still on the wire: its effect.
fn prewarm_in_flight(s: &mut State) -> Effect {
    let fx = apply(s, Event::PrewarmAgent("claude".into(), "/e".into()));
    fx.into_iter().find(|e| matches!(e, Effect::SpawnAgent { .. })).expect("a spawn")
}

fn land(s: &mut State, spawn: Effect, agent: &str) -> Vec<Effect> {
    apply(s, Event::AgentCommandDone(spawn, json!({ "agentId": agent })))
}

#[test]
fn a_warm_spawn_in_flight_during_an_update_stops_when_it_lands() {
    let mut s = live();
    let spawn = prewarm_in_flight(&mut s);
    apply(&mut s, Event::AgentUpdateApplied("claude".into(), "2.0.0".into()));
    let fx = land(&mut s, spawn, "agent-9");
    assert_eq!(killed(&fx), ["agent-9"], "the old-version process does not linger");
    assert!(
        !s.config_to_live_agent.values().any(|a| a.as_str() == Some("agent-9")),
        "nothing maps to the stopped agent"
    );
    let spawn = prewarm_in_flight(&mut s);
    let fx = land(&mut s, spawn, "agent-10");
    assert!(killed(&fx).is_empty(), "a spawn after the update is kept");
    assert_eq!(s.config_to_live_agent.get("claude\u{0}/e").and_then(Value::as_str), Some("agent-10"));
}

#[test]
fn a_spawn_in_flight_a_chat_holds_survives_the_update_and_keeps_the_banner() {
    let mut s = live();
    let spawn = prewarm_in_flight(&mut s);
    apply(&mut s, Event::AgentUpdateApplied("claude".into(), "2.0.0".into()));
    // A chat opened on the agent before its spawn answered.
    s.sessions.insert("held".into(), serde_json::from_value(session("held", "agent-9", "active")).expect("a session"));
    let fx = land(&mut s, spawn, "agent-9");
    assert!(killed(&fx).is_empty(), "a chat's process keeps running");
    let key = s.config_to_live_agent.iter().find(|(_, a)| a.as_str() == Some("agent-9")).map(|(k, _)| k.clone());
    assert_eq!(key.as_deref(), Some("claude\u{0}/e\u{0}agent-9"), "it lands detached");
    let options = CreateOptions::default();
    let fx = apply(&mut s, Event::CreateSession(CreateRequest("agent-9".into(), "/e".into(), None, Some("p".into()), Some(options), 0)));
    let new_session = fx.into_iter().find(|e| matches!(e, Effect::NewSession { .. })).expect("a session/new");
    apply(&mut s, Event::AgentCommandDone(new_session, json!({ "sessionId": "on-old" })));
    assert!(s.sessions.contains_key("on-old"));
    assert_eq!(s.pending_restart_version("claude"), Some("2.0.0"), "a chat on the old process keeps Restart");
}

#[test]
fn a_spawn_in_flight_for_a_deleted_config_stops_when_it_lands() {
    let mut s = live();
    let spawn = prewarm_in_flight(&mut s);
    apply(&mut s, Event::AgentConfigDeleted("claude".into()));
    s.agent_configs.retain(|c| c.get("id").and_then(Value::as_str) != Some("claude"));
    let fx = land(&mut s, spawn, "agent-9");
    assert!(fx.iter().any(|e| matches!(e, Effect::KillAgent { agent_id, .. } if agent_id == "agent-9")));
}
