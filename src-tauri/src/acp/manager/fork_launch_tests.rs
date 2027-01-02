use super::*;

fn noted(initialized: Value) -> Option<Value> {
    let mut caps = AgentCapabilities::default();
    note_fork_support(&mut caps, &initialized);
    caps.meta?.get(FORK_META_KEY).cloned()
}

#[test]
fn clients_hear_what_the_adapter_offers() {
    let mut init = json!({
        "agentInfo": { "name": "@agentclientprotocol/claude-agent-acp" },
        "agentCapabilities": { "sessionCapabilities": { "fork": {} } },
    });
    assert_eq!(
        noted(init.clone()),
        Some(json!({ "supported": true, "atMessage": false }))
    );
    init["_meta"] = json!({ "sessionRead": { "supported": true } });
    assert_eq!(
        noted(init.clone()),
        Some(json!({ "supported": true, "atMessage": true }))
    );
    let mut other = init.clone();
    other["agentInfo"]["name"] = json!("codex-acp");
    assert_eq!(noted(other), None);
    init["agentCapabilities"]["sessionCapabilities"] = json!({});
    assert_eq!(noted(init), None);
}
