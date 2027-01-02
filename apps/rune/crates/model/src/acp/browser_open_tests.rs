//! `_onBrowserOpenRequest` with `agentOpened`: a URL the agent opened itself
//! carries the flag and the agent's name into the prompt and never auto-opens.

use serde_json::{Value, json};

use super::{Effect, Env, Event, State, step};
use crate::Ids;

struct NoIds;

impl Ids for NoIds {
    fn next_id(&mut self) -> String {
        "id".into()
    }
}

fn apply(state: &mut State, event: Value) -> Vec<Effect> {
    let event: Event = serde_json::from_value(event).expect("an event");
    let mut ids = NoIds;
    let mut env = Env { now: 1_000.0, ids: &mut ids, server_history: true };
    step(state, event, &mut env)
}

fn registered() -> State {
    let mut state = State::default();
    state.agents.insert("agent-1".into(), json!({ "id": "agent-1", "authMethods": [{ "id": "oauth", "type": "agent" }] }));
    state
}

/// The agent's own sign-in flight, so a capture may auto-open.
fn in_flight(state: &mut State) {
    apply(state, json!({ "authenticateAgent": ["agent-1", "oauth"] }));
    assert!(state.current_auth_flight("agent-1").is_some(), "a sign-in is in flight");
}

#[test]
fn an_agent_opened_url_carries_the_flag_and_name_and_never_auto_opens() {
    let mut state = registered();
    in_flight(&mut state);
    apply(&mut state, json!({ "_onBrowserOpenRequest": { "agentId": "agent-1", "url": "https://login.example/a", "agentOpened": true, "agentName": "Codex" } }));
    assert_eq!(
        state.pending_sign_in.get("agent-1"),
        Some(&json!({ "kind": "browser", "url": "https://login.example/a", "agentOpened": true, "agentName": "Codex" }))
    );
    assert_eq!(state.auto_open_browser_url.get("agent-1"), None, "the agent already opened it");
}

#[test]
fn a_shim_capture_in_a_flight_auto_opens_without_the_flag() {
    let mut state = registered();
    in_flight(&mut state);
    apply(&mut state, json!({ "_onBrowserOpenRequest": { "agentId": "agent-1", "url": "https://login.example/a", "agentName": "" } }));
    assert_eq!(state.pending_sign_in.get("agent-1"), Some(&json!({ "kind": "browser", "url": "https://login.example/a" })));
    assert_eq!(state.auto_open_browser_url.get("agent-1"), Some(&json!("https://login.example/a")));
}

#[test]
fn an_agent_opened_repeat_revokes_an_earlier_auto_open() {
    let mut state = registered();
    in_flight(&mut state);
    apply(&mut state, json!({ "_onBrowserOpenRequest": { "agentId": "agent-1", "url": "https://login.example/a" } }));
    apply(&mut state, json!({ "_onBrowserOpenRequest": { "agentId": "agent-1", "url": "https://login.example/a", "agentOpened": true } }));
    assert_eq!(state.auto_open_browser_url.get("agent-1"), None);
}

#[test]
fn an_early_capture_keeps_its_flag_until_the_agent_registers() {
    let mut state = State::default();
    apply(&mut state, json!({ "_onBrowserOpenRequest": { "agentId": "agent-1", "url": "https://login.example/a", "agentOpened": true, "agentName": "Codex" } }));
    assert!(state.pending_sign_in.is_empty(), "buffered until agent_spawned");
    apply(&mut state, json!({ "_onAgentSpawned": { "agentId": "agent-1" } }));
    assert_eq!(
        state.pending_sign_in.get("agent-1"),
        Some(&json!({ "kind": "browser", "url": "https://login.example/a", "agentOpened": true, "agentName": "Codex" }))
    );
}

#[test]
fn the_agent_name_comes_from_its_config_or_is_factory_droid() {
    let mut state = registered();
    state.config_to_live_agent.insert("cfg-codex\0/work".into(), json!("agent-1"));
    state.agent_configs = vec![json!({ "id": "cfg-codex", "name": "Codex" }).as_object().cloned().unwrap()];
    assert_eq!(state.agent_display_name("agent-1").as_deref(), Some("Codex"));
    state.config_to_live_agent.insert("factory-droid\0/work".into(), json!("agent-2"));
    assert_eq!(state.agent_display_name("agent-2").as_deref(), Some("Factory Droid"), "before its config is saved");
    state.config_to_live_agent.insert("acp-registry:factory-droid\0/work".into(), json!("agent-4"));
    assert_eq!(state.agent_display_name("agent-4").as_deref(), Some("Factory Droid"), "a registry config id too");
    assert_eq!(state.agent_display_name("agent-3"), None);
}

#[test]
fn agent_names_lose_bidi_and_zero_width_marks() {
    let mut state = registered();
    state.config_to_live_agent.insert("cfg-x\0/work".into(), json!("agent-1"));
    state.agent_configs = vec![json!({ "id": "cfg-x", "name": "Co\u{202E}dex\u{200B}" }).as_object().cloned().unwrap()];
    assert_eq!(state.agent_display_name("agent-1").as_deref(), Some("Codex"));
    apply(&mut state, json!({ "_onBrowserOpenRequest": { "agentId": "agent-1", "url": "https://login.example/a", "agentName": "\u{2066}Claude\u{2069}" } }));
    assert_eq!(state.pending_sign_in["agent-1"]["agentName"], json!("Claude"));
}

#[test]
fn a_paste_code_prompt_carries_its_flag_only_when_set() {
    let mut state = registered();
    in_flight(&mut state);
    apply(&mut state, json!({ "_onBrowserOpenRequest": { "agentId": "agent-1", "url": "https://login.example/a", "pasteCode": true, "agentName": "Antigravity" } }));
    assert_eq!(
        state.pending_sign_in.get("agent-1"),
        Some(&json!({ "kind": "browser", "url": "https://login.example/a", "pasteCode": true, "agentName": "Antigravity" }))
    );
    for unset in [json!(false), json!(null), json!("true")] {
        apply(&mut state, json!({ "_onBrowserOpenRequest": { "agentId": "agent-1", "url": "https://login.example/a", "pasteCode": unset } }));
        assert_eq!(state.pending_sign_in.get("agent-1"), Some(&json!({ "kind": "browser", "url": "https://login.example/a" })));
    }
}

#[test]
fn an_early_paste_code_capture_keeps_its_flag() {
    let mut state = State::default();
    apply(&mut state, json!({ "_onBrowserOpenRequest": { "agentId": "agent-1", "url": "https://login.example/a", "pasteCode": true } }));
    apply(&mut state, json!({ "_onAgentSpawned": { "agentId": "agent-1" } }));
    assert_eq!(state.pending_sign_in["agent-1"]["pasteCode"], json!(true));
}
