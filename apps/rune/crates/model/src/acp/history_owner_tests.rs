//! Host ownership is authoritative for Crew's idle sessions as well as running turns.
use serde_json::{json, Value};

use super::history::OpenId;
use super::reuse_key::agent_reuse_key;
use super::{step, Effect, Env, Event, OpenHistoryRequest, State};
use crate::Ids;

struct Counter;
impl Ids for Counter {
    fn next_id(&mut self) -> String {
        "id-1".into()
    }
}
fn run(state: &mut State, event: Event) -> Vec<Effect> {
    step(
        state,
        event,
        &mut Env {
            now: 1000.0,
            ids: &mut Counter,
            server_history: true,
        },
    )
}
/// A chat of Crew.
fn opening(turn_live: bool) -> (State, OpenId) {
    opening_of(json!({ "crew": true, "turnActive": turn_live }), json!([]))
}
/// The open of a chat with this in its metadata, up to the owner lookup.
fn opening_of(extra: Value, options: Value) -> (State, OpenId) {
    let mut state = State::default();
    state.agent_configs.push(
        serde_json::from_value(json!({
            "id": "config", "name": "Agent", "command": "agent", "args": []
        }))
        .unwrap(),
    );
    let fx = run(
        &mut state,
        Event::OpenHistorySession(OpenHistoryRequest("s1".into(), None, 7)),
    );
    let read = fx
        .into_iter()
        .find(|e| matches!(e, Effect::ReadSessionPayload { .. }))
        .unwrap();
    let mut metadata = json!({ "id": "s1", "agentId": "old", "agentConfigId": "config",
        "cwd": "/home/member", "projectId": "home-project" });
    for (key, value) in extra.as_object().unwrap() {
        metadata[key] = value.clone();
    }
    let payload = json!({ "metadata": metadata, "messages": [], "toolCalls": [], "configOptions": options });
    let fx = run(&mut state, Event::SessionPayloadRead(read, Ok(Some(payload))));
    let id = fx
        .iter()
        .find_map(|e| match e {
            Effect::ListHostAgents { open } => Some(*open),
            _ => None,
        })
        .expect("lookup precedes spawn");
    assert!(!fx
        .iter()
        .any(|e| matches!(e, Effect::SpawnAgent { .. } | Effect::ResumeSession { .. })));
    (state, id)
}
fn owners(config: &str) -> Value {
    json!([{ "id": "host", "configId": config, "ownsSession": ["s1"],
        "capabilities": { "loadSession": true, "sessionCapabilities": { "resume": {} } },
        "workingSessions": ["s1"], "backgroundCommands": { "revision": 3, "sessions": { "s1": [] } } }])
}
fn listed(state: &mut State, id: OpenId, owners: Value) -> Vec<Effect> {
    run(
        state,
        Event::AgentCommandDone(Effect::ListHostAgents { open: id }, owners),
    )
}
fn assert_attached(state: &State, fx: &[Effect]) {
    assert_eq!(state.sessions["s1"].agent_id, "host");
    assert_eq!(
        state.sessions["s1"].status,
        super::types::SessionStatus::Active
    );
    assert_eq!(state.agent_status["host"], json!("connected"));
    assert!(!fx.iter().any(|e| matches!(
        e,
        Effect::SpawnAgent { .. } | Effect::ResumeSession { .. } | Effect::LoadSession { .. }
    )));
    assert!(fx
        .iter()
        .any(|e| matches!(e, Effect::ActionResolved { request: 7, .. })));
}
#[test]
fn idle_host_session_attaches_without_spawn_resume_or_load() {
    let (mut state, id) = opening(false);
    let fx = listed(&mut state, id, owners("config"));
    assert_attached(&state, &fx);
    assert!(!state.sessions["s1"].active_turn);
    assert_eq!(state.sessions["s1"].agent_working, Some(true));
    assert_eq!(
        state.sessions["s1"].background_commands.as_ref().unwrap()["revision"],
        json!(3)
    );
    assert!(state.agents["host"]["capabilities"]["loadSession"] == json!(true));
    assert_eq!(
        state.config_to_live_agent
            [&agent_reuse_key("config", "/home/member", Some("home-project"), None)],
        json!("host")
    );
}
#[test]
fn an_adopted_idle_chat_does_not_take_the_model_picked_in_another_chat() {
    let (mut state, id) = opening(false);
    listed(&mut state, id, owners("config"));
    let update = json!({ "_onConfigOptionsUpdate": { "agentId": "host", "sessionId": "s1", "configOptions": [{
        "id": "model", "name": "Model", "category": "model", "type": "select", "currentValue": "own",
        "options": [{ "value": "own", "name": "Own" }, { "value": "other", "name": "Other" }]
    }] } });
    let read = run(&mut state, serde_json::from_value(update).unwrap())
        .into_iter()
        .find(|e| matches!(e, Effect::ReadComposerOptions { .. }))
        .expect("the agent's saved picks are read");
    let fx = run(
        &mut state,
        Event::ComposerOptionsRead(read, json!({ "modelId": "other" })),
    );
    assert!(!fx
        .iter()
        .any(|e| matches!(e, Effect::SetConfigOption { .. } | Effect::SetModel { .. })));
}
#[test]
fn an_idle_chat_outside_crew_reopens_on_its_own_model_though_the_host_has_an_owner() {
    let model = |current: &str| {
        json!([{ "id": "model", "name": "Model", "category": "model", "type": "select", "currentValue": current,
            "options": [{ "value": "own", "name": "Own" }, { "value": "default", "name": "Default" }] }])
    };
    let (mut state, id) = opening_of(json!({ "turnActive": false }), model("own"));
    let fx = listed(&mut state, id, owners("config"));
    let resume = finish_spawn_and_expect_resume(&mut state, fx);
    let fx = run(
        &mut state,
        Event::AgentCommandDone(resume, json!({ "configOptions": model("default") })),
    );
    assert!(
        fx.iter().any(|e| matches!(e, Effect::SetConfigOption { config_id, value, .. }
            if config_id == "model" && *value == json!("own"))),
        "{fx:?}"
    );
}
#[test]
fn a_running_turn_outside_crew_attaches_to_its_host_owner() {
    let (mut state, id) = opening_of(json!({ "turnActive": true }), json!([]));
    let fx = listed(&mut state, id, owners("config"));
    assert_attached(&state, &fx);
    assert!(state.sessions["s1"].active_turn);
}
#[test]
fn an_owner_that_is_being_stopped_is_not_adopted() {
    let (mut state, id) = opening(false);
    run(&mut state, Event::KillAgent("host".into()));
    let fx = listed(&mut state, id, owners("config"));
    finish_spawn_and_expect_resume(&mut state, fx);
}
#[test]
fn live_turn_attaches_to_its_host_owner() {
    let (mut state, id) = opening(true);
    let fx = listed(&mut state, id, owners("config"));
    assert_attached(&state, &fx);
    assert!(state.sessions["s1"].active_turn);
}
fn finish_spawn_and_expect_resume(state: &mut State, fx: Vec<Effect>) -> Effect {
    let spawn = fx
        .into_iter()
        .find(|e| matches!(e, Effect::SpawnAgent { .. }))
        .expect("normal spawn path");
    let fx = run(
        state,
        Event::AgentCommandDone(
            spawn,
            json!({
                "agentId": "fresh", "capabilities": { "sessionCapabilities": { "resume": {} } }
            }),
        ),
    );
    fx.into_iter()
        .find(|e| matches!(e, Effect::ResumeSession { agent_id, .. } if agent_id == "fresh"))
        .expect("the chat is resumed on the new agent")
}
#[test]
fn no_owner_falls_back_to_resume() {
    let (mut state, id) = opening(false);
    let fx = listed(&mut state, id, json!([]));
    finish_spawn_and_expect_resume(&mut state, fx);
}
#[test]
fn owner_dies_during_lookup_falls_back_to_resume() {
    let (mut state, id) = opening(true);
    run(
        &mut state,
        Event::AgentDisconnected(super::agents::AgentDisconnectedEvent {
            agent_id: "host".into(),
            reason: "killed".into(),
        }),
    );
    let fx = listed(&mut state, id, owners("config"));
    assert!(!state.agents.contains_key("host"));
    assert!(!state.sessions["s1"].active_turn);
    finish_spawn_and_expect_resume(&mut state, fx);
}
#[test]
fn mismatched_owner_is_adopted_without_poisoning_reuse_key() {
    let (mut state, id) = opening(false);
    let fx = listed(&mut state, id, owners("other-config"));
    assert_attached(&state, &fx);
    assert!(state.config_to_live_agent.is_empty());
}
#[test]
fn preferred_config_wins_among_owners() {
    let (mut state, id) = opening(false);
    let mut entries = owners("other").as_array().unwrap().clone();
    entries[0]["id"] = json!("other");
    entries.extend(owners("config").as_array().unwrap().clone());
    let fx = listed(&mut state, id, json!(entries));
    assert_attached(&state, &fx);
}
#[test]
fn own_account_and_other_project_keep_their_reuse_scope() {
    let (mut state, id) = opening(false);
    state.book.own_account_chats.insert("s1".into());
    state.book.projects = vec![json!({"id": "selected-project", "path": "/elsewhere"})];
    let fx = listed(&mut state, id, owners("config"));
    assert_attached(&state, &fx);
    assert_eq!(
        state.config_to_live_agent
            [&agent_reuse_key("config", "/home/member", Some("home-project"), Some("s1"))],
        json!("host")
    );
}
#[test]
fn stale_reply_does_not_seed_owner_or_reuse_key() {
    let (mut state, id) = opening(false);
    state.invalidate_session_reopen("s1");
    let fx = listed(&mut state, id, owners("config"));
    assert!(!state.agents.contains_key("host"));
    assert!(state.config_to_live_agent.is_empty());
    assert!(!fx.iter().any(|e| matches!(e, Effect::SpawnAgent { .. })));
}
#[test]
fn listing_failure_keeps_normal_resume_path() {
    let (mut state, id) = opening(false);
    let fx = run(
        &mut state,
        Event::AgentCommandFailed(Effect::ListHostAgents { open: id }, "offline".into(), None),
    );
    finish_spawn_and_expect_resume(&mut state, fx);
}

#[test]
fn host_reports_during_listing_win_over_its_snapshot() {
    let (mut state, id) = opening(false);
    run(
        &mut state,
        Event::AgentWorking(super::turn::AgentWorkingEvent {
            agent_id: "host".into(),
            session_id: "s1".into(),
            working: false,
        }),
    );
    run(
        &mut state,
        Event::BackgroundCommands(super::turn::BackgroundCommandsEvent {
            agent_id: "host".into(),
            session_id: "s1".into(),
            revision: 4.0,
            commands: json!([{ "toolCallId": "cmd", "status": "running" }]),
        }),
    );
    let fx = listed(&mut state, id, owners("config"));
    assert_attached(&state, &fx);
    assert_eq!(state.sessions["s1"].agent_working, Some(false));
    let commands = state.sessions["s1"].background_commands.as_ref().unwrap();
    assert_eq!(commands["revision"].as_f64(), Some(4.0));
    assert_eq!(commands["commands"][0]["toolCallId"], json!("cmd"));
}

#[test]
fn authoritative_empty_listing_does_not_attach_a_connected_non_owner() {
    let (mut state, id) = opening(true);
    state.agents.insert("old".into(), json!({ "id": "old" }));
    state.agent_status.insert("old".into(), json!("connected"));
    let fx = listed(&mut state, id, json!([]));
    assert!(!state.sessions["s1"].active_turn);
    finish_spawn_and_expect_resume(&mut state, fx);
}
