use serde_json::json;

use super::*;

#[test]
fn only_the_hosts_mark_turns_it_on() {
    let mut state = State::default();
    let session = json!({ "id": "s", "agentId": "a", "status": "active", "title": null, "activeTurn": false, "openTurnId": null });
    state.sessions.insert("s".into(), serde_json::from_value(session).unwrap());
    state.config_to_live_agent.insert("acp-registry:opencode\0/w".into(), json!("a"));
    state.agents.insert("a".into(), json!({ "capabilities": {} }));
    assert!(!state.is_opencode("s"));
    assert!(state.opencode_config("acp-registry:opencode"));
    state.agents.insert("a".into(), json!({ "capabilities": { "_meta": { CAPABILITY: { "version": "2.7.0" } } } }));
    assert!(state.is_opencode("s"));
    assert!(state.opencode_live("acp-registry:opencode"));
}

#[test]
fn configs_are_known_by_id_or_command() {
    assert!(is_config("acp-registry:opencode-v2", None));
    assert!(!is_config("opencode", None));
    let config = json!({ "command": "C:\\bin\\opencode.exe", "args": ["acp"] });
    assert!(is_config("mine", config.as_object()));
    let config = json!({ "command": "opencode", "args": [] });
    assert!(!is_config("mine", config.as_object()));
}
