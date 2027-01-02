//! An orchestrated Claude run is not offered native subagent sessions, so
//! Claude holds the run's one turn until its own subagents end.

use serde_json::json;

use super::run::{RunState, SendRequest};
use super::send::send_tests::{harness, start_req, wait_settled};
use crate::acp::config::AgentConfig;

const MOCK: &str = r#"
import json, sys

def send(obj):
    sys.stdout.write(json.dumps(obj) + "\n")
    sys.stdout.flush()

native, how = False, "new"
for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    msg = json.loads(line)
    method, rid = msg.get("method"), msg.get("id")
    if method == "initialize":
        native = "subagents" in msg["params"].get("clientCapabilities", {})
        send({"jsonrpc": "2.0", "id": rid, "result": {
            "protocolVersion": 1, "agentCapabilities": {"loadSession": True},
            "authMethods": []}})
    elif method == "session/new":
        send({"jsonrpc": "2.0", "id": rid, "result": {"sessionId": "run-1"}})
    elif method == "session/load":
        how = "load"
        send({"jsonrpc": "2.0", "id": rid, "result": {}})
    elif method == "session/prompt":
        text = "%s native=%s" % (how, "yes" if native else "no")
        send({"jsonrpc": "2.0", "method": "session/update", "params": {
            "sessionId": "run-1", "update": {"sessionUpdate": "agent_message_chunk",
            "content": {"type": "text", "text": text}}}})
        send({"jsonrpc": "2.0", "id": rid, "result": {"stopReason": "end_turn"}})
"#;

/// What a run of `package` at `version` says on its start and on its resume.
async fn offered(package: &str, version: &str) -> Option<(String, String)> {
    let test = harness(true, false)?;
    let _serial = crate::acp::manager::real_loop_tests::TIMEOUT_TEST_LOCK
        .lock()
        .await;
    let name = format!("@agentclientprotocol/{package}");
    let dir = test._data.path().join("node_modules").join(&name);
    std::fs::create_dir_all(dir.join("dist")).expect("package dir");
    std::fs::write(
        dir.join("package.json"),
        json!({ "name": name, "version": version }).to_string(),
    )
    .expect("manifest");
    let entry = dir.join("dist").join("index.py");
    std::fs::write(&entry, MOCK).expect("script");
    let agent = AgentConfig {
        config_id: Some("mock-sub".to_string()),
        name: "Mock Sub".to_string(),
        command: crate::acp::manager::real_loop_tests::find_python()
            .expect("python")
            .to_string(),
        args: vec!["-u".to_string(), entry.to_string_lossy().into_owned()],
        env: Default::default(),
        allow_terminal: false,
    };
    std::fs::write(
        test._data.path().join(crate::automation::agents::FILE_NAME),
        json!({"schema_version": 1, "agents": {"mock-sub": agent}}).to_string(),
    )
    .expect("registry");

    let started = test
        .engine
        .start(test.caller.clone(), start_req("go"))
        .await
        .expect("run starts");
    let first = wait_settled(&test.engine, &test.caller, &started.run).await;
    assert_eq!(first.state, RunState::Completed, "{first:?}");
    test.engine
        .send(
            test.caller.clone(),
            SendRequest {
                subagent_id: started.run.0.clone(),
                message: "again".to_string(),
                interrupt: false,
            },
        )
        .await
        .expect("run resumes");
    let second = wait_settled(&test.engine, &test.caller, &started.run).await;
    assert_eq!(second.state, RunState::Completed, "{second:?}");
    Some((
        first.result.expect("result"),
        second.result.expect("result"),
    ))
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_orchestrated_claude_run_is_not_offered_native_subagents() {
    let Some((first, second)) = offered("claude-agent-acp", "0.120.1").await else {
        return;
    };
    assert_eq!(first, "new native=no");
    assert_eq!(second, "load native=no");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_orchestrated_codex_run_keeps_native_subagents() {
    let Some((first, second)) = offered("codex-acp", "2.5.0").await else {
        return;
    };
    assert_eq!(first, "new native=yes");
    assert_eq!(second, "load native=yes");
}
