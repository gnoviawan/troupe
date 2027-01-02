use agent_client_protocol::JsonRpcMessage as _;

use super::*;
use crate::web::sink::AcpEvent;

#[derive(Default)]
struct Recorder(Mutex<Vec<(String, Value)>>);

impl EventSink for Recorder {
    fn emit(&self, event: &AcpEvent) {
        self.0
            .lock()
            .push((event.type_.to_string(), event.payload.clone()));
    }
}

fn config(id: &str) -> AgentConfig {
    AgentConfig {
        config_id: Some(id.to_string()),
        name: "Claude".to_string(),
        command: "node".to_string(),
        args: Vec::new(),
        env: HashMap::new(),
        allow_terminal: false,
    }
}

fn attached() -> (AgentId, Attached, Arc<Recorder>, Vec<Arc<dyn EventSink>>) {
    let agent = AgentId::new();
    let recorder = Arc::new(Recorder::default());
    let sinks: Vec<Arc<dyn EventSink>> = vec![recorder.clone()];
    let claude = Arc::new(ClaudeAgentService::without_host_state());
    let config = config(crate::acp::claude_limit::CLAUDE_CONFIG_ID);
    attach(&claude, &config, true, &agent, &sinks);
    (agent.clone(), Attached::of(&agent), recorder, sinks)
}

fn quota() -> Value {
    json!({ "pools": [{ "poolId": "plan", "meters": [
        { "meterId": "five_hour", "usedPercent": 40, "resetsAt": "2099-01-01T00:00:00Z" } ] }] })
}

#[test]
fn only_a_managed_claude_agent_is_watched() {
    let claude = Arc::new(ClaudeAgentService::without_host_state());
    let agent = AgentId::new();
    attach(
        &claude,
        &config("acp-registry:claude-acp"),
        false,
        &agent,
        &[],
    );
    attach(
        &claude,
        &config("acp-registry:codex-acp"),
        true,
        &agent,
        &[],
    );
    assert!(link(&agent).is_none());
    let (agent, guard, ..) = attached();
    assert!(link(&agent).is_some());
    drop(guard);
    assert!(link(&agent).is_none());
}

#[test]
fn early_reports_wait_for_the_account() {
    let (agent, _guard, recorder, _) = attached();
    deliver_quota(&agent, &quota());
    assert!(recorder.0.lock().is_empty());
    bind(&agent, &ClaudeLaunchAuth::Account("ab12".into()));
    let events = recorder.0.lock();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].0, "acp:claude_usage_update");
    assert_eq!(events[0].1["usage"]["accountId"], "ab12");
}

#[test]
fn fixed_credentials_count_for_no_account() {
    let (agent, _guard, recorder, _) = attached();
    deliver_quota(&agent, &quota());
    bind(&agent, &ClaudeLaunchAuth::Fixed);
    deliver_quota(&agent, &quota());
    assert!(recorder.0.lock().is_empty());
}

#[test]
fn both_auth_forms_count_once_and_keep_no_identity() {
    let (agent, _guard, recorder, _) = attached();
    bind(&agent, &ClaudeLaunchAuth::Account("ab12".into()));
    let signed_in = AuthStatusUpdate::parse_message(
        AUTH_METHOD,
        &json!({ "state": "authenticated", "accounts": [{ "label": "Claude Max",
            "email": "me@example.com", "_meta": { "claudeCode": { "kind": "account", "plan": "max" } } }] }),
    )
    .unwrap();
    assert!(!format!("{signed_in:?}").contains("example.com"));
    deliver_auth(&agent, &signed_in);
    deliver_quota(&agent, &quota());
    let legacy = json!({ "authStatus": { "kind": "none", "label": "Not logged in" } });
    deliver_auth(
        &agent,
        &AuthStatusUpdate::parse_message(LEGACY_AUTH_METHOD, &legacy).unwrap(),
    );
    deliver_auth(
        &agent,
        &AuthStatusUpdate::parse_message(AUTH_METHOD, &json!({ "state": "unauthenticated" }))
            .unwrap(),
    );
    let events = recorder.0.lock();
    assert_eq!(events.len(), 2);
    assert_eq!(events[0].1["usage"]["subscriptionType"], "max");
    assert_eq!(events[1].1, json!({ "invalidated": "ab12" }));
}

#[test]
fn a_limit_seen_outside_a_turn_does_not_hide_the_next_error() {
    let (agent, _guard, recorder, sinks) = attached();
    let limit = json!({ "status": "rejected", "resetsAt": 4_000_000_000_i64, "rateLimitType": "five_hour" });
    let update: SessionNotification = serde_json::from_value(json!({ "sessionId": "s1", "update": {
        "sessionUpdate": "usage_update", "used": 1, "size": 2, "_meta": { "_claude/rateLimit": limit } } }))
    .unwrap();
    let error = events::AcpErrorDetail::from(
        agent_client_protocol::Error::internal_error()
            .data(json!({ "errorKind": "rate_limit", "rateLimit": limit })),
    );
    let session = SessionId("s1".into());

    note_update(&agent, &update, |_| true);
    turn_ended(&sinks, &agent, &session, Some(&error));
    assert!(recorder.0.lock().is_empty());

    note_update(&agent, &update, |_| false);
    turn_ended(&sinks, &agent, &session, Some(&error));
    let events = recorder.0.lock();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].1["used"], 0);
    assert_eq!(events[0].1["limitReached"]["kind"], "five_hour");
}

#[test]
fn a_private_agents_error_adds_no_usage_update() {
    let (agent, _guard, recorder, sinks) = attached();
    bind_private(&agent, &ClaudeLaunchAuth::Account("ab12".into()));
    let error = events::AcpErrorDetail::from(agent_client_protocol::Error::internal_error().data(
        json!({ "errorKind": "rate_limit", "rateLimit": { "status": "rejected" } }),
    ));
    turn_ended(&sinks, &agent, &SessionId("s1".into()), Some(&error));
    assert!(recorder.0.lock().is_empty());
    deliver_quota(&agent, &quota());
    assert_eq!(recorder.0.lock().len(), 1, "its quota still counts");
}
