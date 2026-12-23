use serde_json::{Value, json};

use super::*;

fn member(brain: Value) -> CrewMemberView {
    serde_json::from_value(json!({"id": "sari", "name": "Sari", "brain": brain})).expect("a member")
}

#[test]
fn without_a_mode_the_agents_own_start_counts() {
    let asks = |agent: &str| member_asks(&member(json!({"agentId": agent, "mode": null, "configOptions": {}})));
    assert_eq!(asks("acp-registry:claude-acp"), Asks::First);
    assert_eq!(asks("claude-acp"), Asks::First);
    for agent in ["acp-registry:codex-acp", "cursor", "devin"] {
        assert_eq!(asks(agent), Asks::SomeThings, "{agent}");
    }
    assert_eq!(asks("my-agent"), Asks::Unsaid, "nobody told us how it starts");
    let bare: CrewMemberView = serde_json::from_value(json!({"id": "sari", "name": "Sari"})).expect("a member");
    assert_eq!(member_asks(&bare), Asks::Unsaid);
}

#[test]
fn a_picked_mode_counts_instead_of_the_agents_start() {
    let asks = |mode: &str| member_asks(&member(json!({"agentId": "codex-acp", "mode": mode})));
    assert_eq!(asks("read-only"), Asks::First);
    assert_eq!(asks("agent"), Asks::SomeThings);
    assert_eq!(asks("agent-full-access"), Asks::Never);
    assert_eq!(asks("brand-new"), Asks::Unsaid);
    let as_option = member(json!({"agentId": "codex-acp", "configOptions": {"mode": "read-only", "effort": "high"}}));
    assert_eq!(member_asks(&as_option), Asks::First);
}

#[test]
fn the_least_careful_option_counts() {
    let asks = |options: Value| member_asks(&member(json!({"agentId": "claude-acp", "mode": "plan", "configOptions": options})));
    assert_eq!(asks(json!({"approval_policy": "on-request", "sandbox": "on"})), Asks::First);
    assert_eq!(asks(json!({"approval_policy": "on-failure"})), Asks::SomeThings);
    assert_eq!(asks(json!({"approval_policy": "on-failure", "skip_permissions": "true"})), Asks::Never);
}
