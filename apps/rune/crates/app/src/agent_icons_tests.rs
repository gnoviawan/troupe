//! `agent_ref_data`: a live agent's id resolves through the config it was started from
//! (`selectAgentIdentity`), so a native subagent's avatar wears its chat's icon, not `Bot`.

use serde_json::json;

use crate::agent_icons::agent_ref_data;

fn state() -> crate::State {
    let mut s = crate::tests::showing_alpha();
    s.agents_loaded(Some(json!([
        { "id": "cfg-claude", "name": "Claude", "templateId": "claude-acp", "icon": "bundled:spark", "command": "claude-acp", "args": [], "env": {} }
    ])));
    s
}

#[test]
fn a_live_agent_id_resolves_through_its_reuse_key() {
    let mut s = state();
    let before = agent_ref_data(&s, "agent-7", None);
    assert_eq!(before.icon, None, "unmapped, the live id names no config (the robot showed)");
    s.session.chat.acp.config_to_live_agent.insert("cfg-claude\0/w/alpha\0p-a".into(), json!("agent-7"));
    let data = agent_ref_data(&s, "agent-7", None);
    assert_eq!(data.agent_id.as_deref(), Some("cfg-claude"));
    assert_eq!(data.template_id.as_deref(), Some("claude-acp"));
    assert_eq!(data.icon.as_deref(), Some("bundled:spark"));
}

#[test]
fn a_live_agent_id_resolves_through_the_chat_index() {
    let mut s = state();
    // The first row this agent runs may carry no config; a later one that does still counts.
    s.session.chat.acp.session_index.push(serde_json::from_value(json!({ "id": "chat-0", "agentId": "agent-9" })).expect("a row"));
    s.session.chat.acp.session_index.push(serde_json::from_value(json!({ "id": "chat-1", "agentId": "agent-9", "agentConfigId": "cfg-claude" })).expect("a row"));
    let data = agent_ref_data(&s, "agent-9", None);
    assert_eq!(data.agent_id.as_deref(), Some("cfg-claude"));
    assert_eq!(data.icon.as_deref(), Some("bundled:spark"));
}

#[test]
fn a_config_id_still_resolves_directly() {
    let s = state();
    assert_eq!(agent_ref_data(&s, "cfg-claude", None).icon.as_deref(), Some("bundled:spark"));
}
