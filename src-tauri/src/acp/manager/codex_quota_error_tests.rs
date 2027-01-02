use std::collections::HashMap;
use std::sync::Arc;

use agent_client_protocol::v1::schema::{ContentBlock, TextContent};
use agent_client_protocol::Error;

use super::*;
use crate::acp::events::EVENT_AGENT_ERROR;
use crate::acp::manager::real_loop_tests::{find_python, MOCK_AGENT, SKIP_ENV, TIMEOUT_TEST_LOCK};
use crate::acp::AcpManager;
use crate::web::sink::{AcpEvent, EventSink};

fn quota(data: Option<Value>) -> Error {
    let error = Error::new(-32003, "You have hit your usage limit.");
    match data {
        Some(data) => error.data(data),
        None => error,
    }
}

fn config(id: Option<&str>, command: &str, args: &[&str]) -> AgentConfig {
    AgentConfig {
        config_id: id.map(str::to_string),
        name: "agent".to_string(),
        command: command.to_string(),
        args: args.iter().map(ToString::to_string).collect(),
        env: HashMap::new(),
        allow_terminal: false,
    }
}

#[test]
fn a_codex_quota_error_is_marked_and_keeps_its_data() {
    let named = json!({ "poolId": "codex", "meterId": "secondary", "resetsAt": "2099-01-01T00:00:00.000Z" });
    let detail = prompt_error(quota(Some(named)), true);
    assert_eq!(detail.code, Some(-32003));
    assert_eq!(detail.client_message(), "You have hit your usage limit.");
    assert_eq!(
        detail.data,
        Some(json!({ "errorKind": "quota_exhausted", "poolId": "codex",
            "meterId": "secondary", "resetsAt": "2099-01-01T00:00:00.000Z" }))
    );
    for bare in [None, Some(Value::Null)] {
        assert_eq!(
            prompt_error(quota(bare), true).data,
            Some(json!({ "errorKind": "quota_exhausted" }))
        );
    }
    assert_eq!(
        prompt_error(quota(Some(json!("spent"))), true).data,
        Some(json!({ "errorKind": "quota_exhausted", "details": "spent" }))
    );
}

#[test]
fn other_agents_and_other_errors_stay_as_they_are() {
    let other = || quota(Some(json!({ "poolId": "x" })));
    assert_eq!(prompt_error(other(), false), AcpErrorDetail::from(other()));
    let legacy = || {
        Error::new(-32603, "Internal error").data(json!({ "codexErrorInfo": "rateLimitExceeded" }))
    };
    assert_eq!(prompt_error(legacy(), true), AcpErrorDetail::from(legacy()));
}

#[test]
fn codex_agents_are_known_by_id_or_package() {
    assert!(is_codex_agent(&config(
        Some("acp-registry:codex-acp"),
        "node",
        &[]
    )));
    assert!(is_codex_agent(&config(
        None,
        "npx",
        &["-y", "@agentclientprotocol/codex-acp@2.18.0"]
    )));
    assert!(is_codex_agent(&config(None, r"C:\npm\codex-acp.cmd", &[])));
    assert!(!is_codex_agent(&config(
        Some("acp-registry:claude-acp"),
        "claude-agent-acp",
        &[]
    )));
    assert!(!is_codex_agent(&config(None, "my-codex-acp-wrapper", &[])));
}

#[derive(Default)]
struct Errors(parking_lot::Mutex<Vec<Value>>);

impl EventSink for Errors {
    fn emit(&self, event: &AcpEvent) {
        if event.type_ == EVENT_AGENT_ERROR {
            self.0.lock().push(event.payload.clone());
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_driver_marks_a_codex_quota_error_for_clients() {
    let Some(python) = find_python() else {
        assert_eq!(std::env::var(SKIP_ENV).as_deref(), Ok("1"), "needs python3");
        return;
    };
    let _serial = TIMEOUT_TEST_LOCK.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let script = dir.path().join("agent.py");
    std::fs::write(&script, MOCK_AGENT).unwrap();
    let errors = Arc::new(Errors::default());
    let acp = Arc::new(AcpManager::new(vec![errors.clone()]));
    let script = script.to_string_lossy().into_owned();
    let agent = acp
        .spawn(config(
            Some("acp-registry:codex-acp"),
            python,
            &["-u", &script],
        ))
        .await
        .unwrap()
        .agent_id;
    let session = acp
        .new_session(&agent, dir.path().to_string_lossy().into_owned(), vec![])
        .await
        .unwrap()
        .session_id;
    let prompt = vec![ContentBlock::Text(TextContent::new(
        "codexlimit primary 2099-01-01T00:00:00.000Z",
    ))];
    let started = acp
        .start_prompt(&agent, session, prompt, None, None)
        .await
        .unwrap();
    let error = acp.wait_prompt(started).await.unwrap_err();
    assert!(
        error.starts_with("ACP_PROVIDER_QUOTA_EXCEEDED: "),
        "{error}"
    );
    let event = errors.0.lock().last().cloned().expect("an agent error");
    assert_eq!(event["code"], -32003);
    assert_eq!(event["providerCode"], "provider_quota_exceeded");
    assert_eq!(
        event["data"],
        json!({ "errorKind": "quota_exhausted", "poolId": "codex",
            "meterId": "primary", "resetsAt": "2099-01-01T00:00:00.000Z" })
    );
    let _ = acp.kill(&agent).await;
}
