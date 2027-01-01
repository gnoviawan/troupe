use serde_json::json;

use super::*;
use crate::acp::session_persistence::{
    PersistedEventRecord, SessionRegistration, SESSION_SCHEMA_VERSION,
};

fn effort(value: &str) -> Value {
    json!([{
        "id": "effort",
        "name": "Effort",
        "category": "thought_level",
        "type": "select",
        "currentValue": value,
        "options": [{ "value": "low", "name": "Low" }, { "value": "high", "name": "High" }],
    }])
}

/// The record of the chat `s1`, whose agent named its options once.
async fn recorded(root: &std::path::Path) -> Arc<SessionPersistence> {
    let persistence = SessionPersistence::open(root.join("sessions"))
        .await
        .unwrap();
    persistence
        .register_session(SessionRegistration {
            session_id: "s1".to_string(),
            runtime_agent_id: Some("agent-1".to_string()),
            cwd: root.to_path_buf(),
            ..Default::default()
        })
        .await
        .unwrap();
    persistence
        .enqueue_event(PersistedEventRecord {
            schema_version: SESSION_SCHEMA_VERSION,
            session_id: "s1".to_string(),
            seq: 1,
            type_: "config_options_update".to_string(),
            recorded_at: 1_000,
            payload: json!({
                "agentId": "agent-1",
                "sessionId": "s1",
                "configOptions": effort("low"),
            }),
        })
        .unwrap();
    persistence
}

/// An agent that reopened the chat without naming its options leaves the ones
/// in the record. Once the session closed, a late answer says nothing about the
/// chat any more.
#[tokio::test]
async fn an_answer_after_the_session_closed_brings_back_no_options() {
    let root = tempfile::tempdir().unwrap();
    let persistence = recorded(root.path()).await;
    let state = Mutex::new(DriverState::new());
    let high = json!("high");
    let after_ack = || options_after_ack(&state, Some(&persistence), "s1", "effort", &high);

    let named_none = ReportedControls::default();
    state.lock().mode_switches().follow("s1", named_none);
    let open = after_ack().await.expect("the options of the record");
    assert_eq!(json!(open)[0]["currentValue"], "high");

    state.lock().mode_switches().forget("s1");
    assert!(after_ack().await.is_none());
}
