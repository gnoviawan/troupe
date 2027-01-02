use super::super::route_session_update;
use super::*;
use crate::acp::config::AgentConfig;
use crate::acp::manager::{AgentRuntimeProfile, SubagentSessions};

fn route(state: &Mutex<DriverState>, session: &str, update: Value) -> Vec<Value> {
    match route_session_update(state, &json!({ "sessionId": session, "update": update }), 1) {
        SessionRoute::Claimed(updates) => updates,
        SessionRoute::PassThrough => panic!("claimed"),
    }
}

fn spawn(state: &Mutex<DriverState>, parent: &str, child: &str) -> Value {
    let update = json!({ "sessionUpdate": "subagent_update", "sessionId": child,
        "title": child, "state": { "state": "running" } });
    record(&route(state, parent, update)[0])
}

fn record(routed: &Value) -> Value {
    routed["update"]["_meta"][SUBAGENT_META_KEY].clone()
}

fn message(
    state: &Mutex<DriverState>,
    view: &str,
    from: Option<&str>,
    to: &str,
    text: &str,
) -> Vec<Value> {
    let mut update = json!({ "sessionUpdate": "session_message", "messageId": "m",
        "recipientSessionId": to, "content": [{ "type": "text", "text": text }] });
    if let Some(from) = from {
        update["senderSessionId"] = json!(from);
    }
    route(state, view, update)
}

#[test]
fn the_first_message_from_the_parent_is_the_task() {
    let state = Mutex::new(DriverState::new());
    spawn(&state, "chat", "kid");
    spawn(&state, "kid", "inner");
    spawn(&state, "chat", "other");
    assert!(
        message(&state, "other", Some("chat"), "kid", "Find it").is_empty(),
        "neither side's view"
    );
    assert!(message(&state, "kid", Some("other"), "kid", "From a sibling").is_empty());
    assert!(message(&state, "kid", Some("chat"), "kid", "  ").is_empty());
    let kept = message(&state, "kid", Some("chat"), "kid", "Find it");
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0]["sessionId"], "chat");
    assert!(
        kept[0]["update"].get("content").is_none(),
        "a task is no result"
    );
    assert_eq!(record(&kept[0])["prompt"], "Find it");
    assert!(message(&state, "kid", Some("chat"), "kid", "And more").is_empty());

    let nested = message(&state, "inner", Some("kid"), "inner", "Look deeper");
    assert_eq!(nested[0]["update"]["toolCallId"], "termul-subagent:inner");
    assert_eq!(record(&nested[0])["prompt"], "Look deeper");

    let unnamed = message(&state, "other", None, "other", "Unnamed sender");
    assert_eq!(record(&unnamed[0])["prompt"], "Unnamed sender");
}

#[test]
fn a_claude_child_claims_usage_only_once_it_reports_some() {
    let state = Mutex::new(DriverState::new());
    state.lock().subagent_records().set_no_native_usage();
    assert_eq!(spawn(&state, "chat", "kid")["caps"]["usage"], false);
    let end = route(
        &state,
        "chat",
        json!({ "sessionUpdate": "subagent_update", "sessionId": "kid",
        "state": { "state": "idle", "stopReason": "end_turn", "usage": { "totalTokens": 9 } } }),
    );
    assert_eq!(record(&end[0])["caps"]["usage"], true);
}

#[test]
fn an_orchestrated_spawn_withholds_from_claude_only_and_is_not_headless() {
    let profile = |package: &str| {
        let config = AgentConfig {
            config_id: None,
            name: "agent".into(),
            command: "npx".into(),
            args: vec!["-y".into(), format!("@agentclientprotocol/{package}")],
            env: Default::default(),
            allow_terminal: false,
        };
        AgentRuntimeProfile::for_spawn(&config, SubagentSessions::Orchestrated)
    };
    let claude = profile("claude-agent-acp@0.120.1");
    assert!(!claude.native_subagents);
    assert!(!claude.headless);
    let codex = profile("codex-acp@2.5.0");
    assert!(codex.native_subagents);
    assert!(!codex.headless);
}
