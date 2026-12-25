//! Host ownership is authoritative for idle sessions as well as running turns.
use serde_json::{json, Value};

use super::history::OpenId;
use super::reuse_key::agent_reuse_key;
use super::types::SessionStatus;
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
fn opening(turn_live: bool) -> (State, OpenId) {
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
    let id = read_history(&mut state, fx, turn_live);
    (state, id)
}
/// Answers the history read in `fx`, which ends at the owner lookup.
fn read_history(state: &mut State, fx: Vec<Effect>, turn_live: bool) -> OpenId {
    let read = fx
        .into_iter()
        .find(|e| matches!(e, Effect::ReadSessionPayload { .. }))
        .unwrap();
    let fx = run(
        state,
        Event::SessionPayloadRead(
            read,
            Ok(Some(json!({
                "metadata": { "id": "s1", "agentId": "old", "agentConfigId": "config",
                    "cwd": "/home/member", "projectId": "home-project", "turnActive": turn_live },
                "messages": [], "toolCalls": []
            }))),
        ),
    );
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
    id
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
/// Answers the resume of an idle chat on `host`, which was not started for it.
fn resumed_on_host(state: &mut State, fx: Vec<Effect>) -> Vec<Effect> {
    assert!(!fx.iter().any(|e| matches!(e, Effect::SpawnAgent { .. })), "{fx:?}");
    let resume = fx
        .into_iter()
        .find(|e| matches!(e, Effect::ResumeSession { agent_id, .. } if agent_id == "host"))
        .expect("the owner is asked to resume an idle chat");
    run(state, Event::AgentCommandDone(resume, json!({})))
}
#[test]
fn idle_host_session_resumes_on_its_owner_without_a_spawn() {
    let (mut state, id) = opening(false);
    let fx = listed(&mut state, id, owners("config"));
    let fx = resumed_on_host(&mut state, fx);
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
fn an_idle_owner_that_can_neither_resume_nor_load_keeps_the_chat() {
    let (mut state, id) = opening(false);
    let mut owner = owners("config");
    owner[0]["capabilities"] = Value::Null;
    let fx = listed(&mut state, id, owner);
    assert_attached(&state, &fx);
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
    let resume = fx
        .iter()
        .find(|e| matches!(e, Effect::ResumeSession { agent_id, .. } if agent_id == "fresh"));
    resume.unwrap_or_else(|| panic!("{fx:?}")).clone()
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
    let fx = resumed_on_host(&mut state, fx);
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
    let fx = resumed_on_host(&mut state, fx);
    assert_attached(&state, &fx);
}
#[test]
fn own_account_and_other_project_keep_their_reuse_scope() {
    let (mut state, id) = opening(false);
    state.book.own_account_chats.insert("s1".into());
    state.book.projects = vec![json!({"id": "selected-project", "path": "/elsewhere"})];
    let fx = listed(&mut state, id, owners("config"));
    let fx = resumed_on_host(&mut state, fx);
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
    let fx = resumed_on_host(&mut state, fx);
    assert_attached(&state, &fx);
    assert_eq!(state.sessions["s1"].agent_working, Some(false));
    let commands = state.sessions["s1"].background_commands.as_ref().unwrap();
    assert_eq!(commands["revision"].as_f64(), Some(4.0));
    assert_eq!(commands["commands"][0]["toolCallId"], json!("cmd"));
}

#[test]
fn authoritative_empty_listing_does_not_attach_a_connected_non_owner() {
    let (mut state, id) = opening(true);
    // As in the app.
    state.book.desktop = true;
    state.agents.insert("old".into(), json!({ "id": "old" }));
    state.agent_status.insert("old".into(), json!("connected"));
    let fx = listed(&mut state, id, json!([]));
    assert!(!state.sessions["s1"].active_turn);
    finish_spawn_and_expect_resume(&mut state, fx);
}

/// The host refuses the resume, since `host` runs a turn in the chat.
fn refused(state: &mut State, resume: Effect) -> Vec<Effect> {
    let message = "ACP_SESSION_OWNED_BY_OTHER: session s1 is owned by live agent host with a turn in flight; stop that agent or wait for the turn to complete";
    run(
        state,
        Event::AgentCommandFailed(resume, message.into(), Some("session_owned_by_other".into())),
    )
}
fn rejected(fx: &[Effect]) -> bool {
    fx.iter()
        .any(|e| matches!(e, Effect::ActionRejected { request: Some(7), .. }))
}

#[test]
fn a_chat_another_agent_takes_during_the_resume_attaches_to_that_agent() {
    for still_running in [true, false] {
        let (mut state, id) = opening(false);
        let fx = listed(&mut state, id, json!([]));
        let resume = finish_spawn_and_expect_resume(&mut state, fx);
        let fx = refused(&mut state, resume);
        assert!(!rejected(&fx), "{fx:?}");
        assert_eq!(read_history(&mut state, fx, still_running), id, "the same open goes on");
        let mut fx = listed(&mut state, id, owners("config"));
        if !still_running {
            fx = resumed_on_host(&mut state, fx);
        }
        assert_attached(&state, &fx);
        assert_eq!(state.sessions["s1"].active_turn, still_running);
        assert_eq!(state.sessions["s1"].last_error, Some(None));
    }
}

#[test]
fn the_agent_the_host_names_wins_over_another_that_lists_the_chat() {
    let (mut state, id) = opening(false);
    let fx = listed(&mut state, id, json!([]));
    let resume = finish_spawn_and_expect_resume(&mut state, fx);
    let fx = refused(&mut state, resume);
    read_history(&mut state, fx, true);
    let host = owners("config")[0].clone();
    let mut copy = host.clone();
    copy["id"] = json!("copy");
    let fx = listed(&mut state, id, json!([copy, host]));
    assert_attached(&state, &fx);
}

#[test]
fn a_lookup_that_fails_after_a_refusal_never_attaches_to_the_stored_agent() {
    let (mut state, id) = opening(false);
    let fx = listed(&mut state, id, json!([]));
    let resume = finish_spawn_and_expect_resume(&mut state, fx);
    let fx = refused(&mut state, resume);
    read_history(&mut state, fx, true);
    state.agents.insert("old".into(), json!({ "id": "old" }));
    state.agent_status.insert("old".into(), json!("connected"));
    let fx = run(
        &mut state,
        Event::AgentCommandFailed(Effect::ListHostAgents { open: id }, "offline".into(), None),
    );
    assert!(rejected(&fx), "{fx:?}");
    assert_ne!(state.sessions["s1"].status, SessionStatus::Active);
    assert!(!state.sessions["s1"].active_turn, "a stopped chat runs no turn");
}

#[test]
fn a_chat_refused_twice_shows_the_hosts_reason() {
    let (mut state, id) = opening(false);
    let fx = listed(&mut state, id, json!([]));
    let resume = finish_spawn_and_expect_resume(&mut state, fx);
    let fx = refused(&mut state, resume);
    read_history(&mut state, fx, true);
    let fx = listed(&mut state, id, json!([]));
    let resume = finish_spawn_and_expect_resume(&mut state, fx);
    let fx = refused(&mut state, resume);
    assert!(rejected(&fx), "{fx:?}");
    let shown = state.sessions["s1"].last_error.clone().flatten().unwrap_or_default();
    assert!(
        shown.starts_with("Resume failed: ") && shown.contains("ACP_SESSION_OWNED_BY_OTHER"),
        "{shown}"
    );
}
