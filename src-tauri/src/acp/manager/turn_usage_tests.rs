//! The turns and tokens a real driver reports to usage stats: which agent and
//! model a turn counts under, and which turns do not count. Drives the
//! production command loop through a scripted mock agent.

use std::sync::Arc;

use agent_client_protocol::v1::schema::TextContent;

use super::real_loop_tests::{find_python, IdleTimeoutGuard, SKIP_ENV, TIMEOUT_TEST_LOCK};
use super::*;
use crate::telemetry::agent_usage::{FinishedTurn, TokenCounts};
use crate::telemetry::FINISHED_TURNS;

const MOCK_USAGE_AGENT: &str = r#"
import json, sys

def send(obj):
    sys.stdout.write(json.dumps(obj) + "\n")
    sys.stdout.flush()

def options(model):
    return [{"id": "model", "name": "Model", "category": "model", "type": "select",
             "currentValue": model, "options": [
                 {"value": name, "name": name}
                 for name in ("opus[1m]", "gpt-6.1-sol", "acme/secret-finetune", "haiku")]}]

hung = None
for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    msg = json.loads(line)
    method, rid, params = msg.get("method"), msg.get("id"), msg.get("params", {})
    if method == "initialize":
        send({"jsonrpc": "2.0", "id": rid, "result": {
            "protocolVersion": 1, "agentCapabilities": {}, "authMethods": []}})
    elif method == "session/new":
        send({"jsonrpc": "2.0", "id": rid, "result": {
            "sessionId": "sess-usage", "configOptions": options("opus[1m]")}})
    elif method == "session/set_config_option":
        send({"jsonrpc": "2.0", "id": rid,
              "result": {"configOptions": options(params["value"])}})
    elif method == "session/cancel" and hung is not None:
        send({"jsonrpc": "2.0", "id": hung, "result": {"stopReason": "cancelled"}})
        hung = None
    elif method == "session/prompt":
        text = params["prompt"][0]["text"]
        if text == "hang":
            hung = rid
            continue
        if text == "fail":
            send({"jsonrpc": "2.0", "id": rid,
                  "error": {"code": -32000, "message": "mock failure"}})
            continue
        if text == "agent switches model":
            send({"jsonrpc": "2.0", "method": "session/update", "params": {
                "sessionId": params["sessionId"], "update": {
                    "sessionUpdate": "config_option_update",
                    "configOptions": options("haiku")}}})
        if text == "plan limit":
            send({"jsonrpc": "2.0", "id": rid, "error": {
                "code": -32003, "message": "You have hit your usage limit.",
                "data": {"poolId": "codex", "meterId": "primary",
                         "resetsAt": "2099-01-01T00:00:00.000Z"}}})
            continue
        result = {"stopReason": "end_turn"}
        if text == "legacy plan limit":
            result["_meta"] = {"codexErrorInfo": "usageLimitExceeded"}
        if text == "with usage":
            result["usage"] = {"totalTokens": 66, "inputTokens": 10, "outputTokens": 20,
                               "cachedReadTokens": 30, "cachedWriteTokens": 5,
                               "thoughtTokens": 1}
        send({"jsonrpc": "2.0", "id": rid, "result": result})
"#;

struct Lab {
    acp: Arc<AcpManager>,
    agent: AgentId,
    kind: AgentKind,
    root: tempfile::TempDir,
}

impl Lab {
    /// `config_id` must be one no other test prompts: every test in the
    /// process reports to the same list.
    async fn start(config_id: &str) -> Self {
        let python = find_python().expect("python3 on PATH");
        let root = tempfile::tempdir().expect("tempdir");
        let script = root.path().join("agent.py");
        std::fs::write(&script, MOCK_USAGE_AGENT).expect("script");
        let acp = Arc::new(AcpManager::new(Vec::new()));
        let agent = acp
            .spawn(AgentConfig {
                config_id: Some(config_id.to_string()),
                name: "usage-mock".to_string(),
                command: python.to_string(),
                args: vec!["-u".to_string(), script.to_string_lossy().into_owned()],
                env: HashMap::new(),
                allow_terminal: false,
            })
            .await
            .expect("mock agent initializes")
            .agent_id;
        Self {
            acp,
            agent,
            kind: AgentKind::of_config_id(Some(config_id)),
            root,
        }
    }

    async fn session(&self, context: SessionCreationContext) -> SessionId {
        let cwd = self.root.path().to_string_lossy().into_owned();
        self.acp
            .new_session_with_context(&self.agent, cwd, vec![], context)
            .await
            .expect("session")
            .session_id
    }

    async fn prompt(&self, session: &SessionId, text: &str) -> Result<StopReason, String> {
        let content = vec![ContentBlock::Text(TextContent::new(text))];
        let started = self
            .acp
            .start_prompt(&self.agent, session.clone(), content, None, None)
            .await?;
        self.acp.wait_prompt(started).await
    }

    fn turns(&self) -> Vec<(&'static str, Vec<TokenCounts>)> {
        let turns: Vec<FinishedTurn> = FINISHED_TURNS.lock().clone();
        turns
            .into_iter()
            .filter(|turn| turn.agent == self.kind)
            .map(|turn| {
                let tokens = turn.tokens.into_iter().map(|(_, tokens)| tokens);
                (turn.model.as_str(), tokens.collect())
            })
            .collect()
    }
}

fn skipped() -> bool {
    find_python().is_none() && std::env::var(SKIP_ENV).as_deref() == Ok("1")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_finished_turn_counts_under_the_model_the_session_runs() {
    if skipped() {
        return;
    }
    let _serial = TIMEOUT_TEST_LOCK.lock().await;
    let lab = Lab::start("acp-registry:stakpak").await;
    let session = lab.session(SessionCreationContext::default()).await;

    lab.prompt(&session, "with usage").await.expect("turn");
    lab.acp
        .set_model(&lab.agent, session.clone(), "gpt-6.1-sol".to_string())
        .await
        .expect("model switch");
    lab.prompt(&session, "no usage").await.expect("turn");
    lab.prompt(&session, "fail").await.expect_err("agent error");
    lab.acp
        .set_config_option(
            &lab.agent,
            session.clone(),
            "model".to_string(),
            ConfigOptionValue::Text("acme/secret-finetune".to_string()),
        )
        .await
        .expect("option switch");
    lab.prompt(&session, "agent switches model")
        .await
        .expect("turn");
    lab.prompt(&session, "no usage").await.expect("turn");

    let used = TokenCounts {
        input: 10,
        output: 20,
        cache: 35,
        thought: 1,
    };
    assert_eq!(
        lab.turns(),
        vec![
            ("opus", vec![used]),
            ("gpt-6-1-sol", vec![]),
            ("custom", vec![]),
            ("haiku", vec![]),
        ],
        "a failed turn is not counted, and a switch counts from the next turn"
    );
    let _ = lab.acp.kill(&lab.agent).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_private_session_counts_but_an_account_limit_check_does_not() {
    if skipped() {
        return;
    }
    let _serial = TIMEOUT_TEST_LOCK.lock().await;
    let lab = Lab::start("acp-registry:sigit").await;
    let probe = lab
        .session(SessionCreationContext {
            ephemeral: true,
            quota_probe: true,
            ..SessionCreationContext::default()
        })
        .await;
    lab.prompt(&probe, "with usage").await.expect("turn");
    assert!(lab.turns().is_empty());

    let private = lab
        .session(SessionCreationContext {
            ephemeral: true,
            ..SessionCreationContext::default()
        })
        .await;
    lab.prompt(&private, "no usage").await.expect("turn");
    assert_eq!(lab.turns(), vec![("opus", vec![])]);
    let _ = lab.acp.kill(&lab.agent).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_turn_the_agent_answers_with_a_plan_limit_is_not_counted() {
    if skipped() {
        return;
    }
    let _serial = TIMEOUT_TEST_LOCK.lock().await;
    let lab = Lab::start("acp-registry:corust-agent").await;
    let session = lab.session(SessionCreationContext::default()).await;
    let error = lab.prompt(&session, "plan limit").await.expect_err("limit");
    assert!(
        error.starts_with("ACP_PROVIDER_QUOTA_EXCEEDED: "),
        "{error}"
    );
    assert!(lab.turns().is_empty());
    // An older adapter puts the limit on a normal result.
    lab.prompt(&session, "legacy plan limit")
        .await
        .expect_err("legacy limit");
    assert!(lab.turns().is_empty());

    lab.prompt(&session, "no usage").await.expect("turn");
    assert_eq!(lab.turns(), vec![("opus", vec![])]);
    let _ = lab.acp.kill(&lab.agent).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_turn_the_host_times_out_is_not_counted_though_the_agent_answers_the_cancel() {
    if skipped() {
        return;
    }
    let _serial = TIMEOUT_TEST_LOCK.lock().await;
    let lab = Lab::start("acp-registry:crow-cli").await;
    let session = lab.session(SessionCreationContext::default()).await;
    {
        let _idle = IdleTimeoutGuard::set(1);
        let error = lab.prompt(&session, "hang").await.expect_err("timeout");
        assert!(error.contains("idle timeout"), "{error}");
    }
    assert!(lab.turns().is_empty());

    lab.prompt(&session, "no usage").await.expect("turn");
    assert_eq!(lab.turns(), vec![("opus", vec![])]);
    let _ = lab.acp.kill(&lab.agent).await;
}
