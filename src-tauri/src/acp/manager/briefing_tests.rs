//! The contract through the production connection: a scripted agent (python3,
//! stdio JSON-RPC) writes down what it gets.
//! `TERMUL_SKIP_REAL_LOOP_TESTS=1` skips, as in `real_loop_tests.rs`.

use super::*;
use crate::acp::manager::*;
use agent_client_protocol::v1::schema::{ContentBlock, TextContent};

const MOCK_AGENT: &str = r#"
import json, sys

mode, log = sys.argv[1], sys.argv[2]
caps = {"loadSession": True, "sessionCapabilities": {"close": {}}}
if mode in ("standard", "refuses"):
    caps["sessionCapabilities"]["systemPrompt"] = {}
if mode == "antigravity":
    caps["_meta"] = {"antigravity": {"systemPrompt": {"append": True}}}

for line in sys.stdin:
    if not line.strip():
        continue
    msg = json.loads(line)
    method, rid, params = msg.get("method"), msg.get("id"), msg.get("params") or {}
    if method and method.startswith("session/"):
        with open(log, "a") as out:
            out.write(json.dumps({"method": method, "params": params}) + "\n")
    if rid is None:
        continue
    reply = {"result": {}}
    if method == "initialize":
        reply = {"result": {"protocolVersion": 1, "agentCapabilities": caps, "authMethods": []}}
    elif mode == "refuses" and "systemPrompt" in params:
        reply = {"error": {"code": -32602, "message": "Invalid params",
                           "data": "systemPrompt cannot change now"}}
    elif method == "session/new":
        reply = {"result": {"sessionId": "mock-1"}}
    elif method == "session/prompt":
        reply = {"result": {"stopReason": "end_turn"}}
    print(json.dumps({"jsonrpc": "2.0", "id": rid, **reply}), flush=True)
"#;

async fn say(acp: &Arc<AcpManager>, agent: &AgentId, session: &SessionId, words: &str) {
    let content = vec![ContentBlock::Text(TextContent::new(words))];
    let started = acp
        .start_prompt(agent, session.clone(), content, None, None)
        .await
        .expect("prompt accepted");
    acp.wait_prompt(started).await.expect("turn");
}

/// Opens a chat, sends two prompts, closes it, opens it again and sends a third. Returns
/// what the agent got. `None` when the host opted out.
async fn run_mock(mode: &str) -> Option<Vec<Value>> {
    let Some(python) = crate::acp::manager::real_loop_tests::find_python() else {
        if std::env::var("TERMUL_SKIP_REAL_LOOP_TESTS").as_deref() == Ok("1") {
            return None;
        }
        panic!("these tests need python3 on PATH");
    };
    let _serial = crate::acp::manager::real_loop_tests::TIMEOUT_TEST_LOCK
        .lock()
        .await;
    let root = tempfile::tempdir().expect("tempdir");
    let script = root.path().join("mock_agent.py");
    let log = root.path().join("log.jsonl");
    std::fs::write(&script, MOCK_AGENT).expect("script");
    let cwd = root.path().to_string_lossy().into_owned();

    let acp = Arc::new(AcpManager::new(vec![]));
    let agent = acp
        .spawn(AgentConfig {
            config_id: (mode == "pi").then(|| "acp-registry:pi-acp".to_string()),
            name: format!("mock-{mode}"),
            command: python.to_string(),
            args: vec![
                "-u".to_string(),
                script.to_string_lossy().into_owned(),
                mode.to_string(),
                log.to_string_lossy().into_owned(),
            ],
            env: HashMap::from([("PI_ACP_PI_COMMAND".to_string(), format!("{cwd}/no-pi"))]),
            allow_terminal: false,
        })
        .await
        .expect("mock agent initializes")
        .agent_id;
    let session = acp
        .new_session(&agent, cwd.clone(), vec![])
        .await
        .expect("session")
        .session_id;
    say(&acp, &agent, &session, "one").await;
    say(&acp, &agent, &session, "two").await;
    acp.close_session(&agent, session.clone())
        .await
        .expect("close");
    acp.load_session(&agent, session.clone(), cwd, vec![], None)
        .await
        .expect("load");
    say(&acp, &agent, &session, "three").await;
    let _ = acp.kill(&agent).await;
    let text = std::fs::read_to_string(&log).expect("log");
    Some(
        text.lines()
            .map(|line| serde_json::from_str(line).expect("json"))
            .filter(|sent: &Value| sent["method"] != "session/close")
            .collect(),
    )
}

/// The number of blocks in each prompt: 2 when a note follows the words.
fn prompt_blocks(sent: &[Value]) -> Vec<usize> {
    sent.iter()
        .filter(|sent| sent["method"] == "session/prompt")
        .map(|sent| sent["params"]["prompt"].as_array().expect("blocks").len())
        .collect()
}

fn opened(sent: &[Value]) -> Vec<&Value> {
    sent.iter()
        .filter(|sent| sent["method"] != "session/prompt")
        .collect()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_agent_with_a_system_prompt_gets_the_contract_there_each_time() {
    let Some(sent) = run_mock("standard").await else {
        return;
    };
    let opened = opened(&sent);
    assert_eq!(opened.len(), 2);
    for request in opened {
        let prompt = &request["params"]["systemPrompt"];
        assert_eq!(prompt["mode"], "append");
        assert_eq!(prompt["content"][0]["type"], "text");
        assert_eq!(prompt["content"][0]["text"], contract(false));
    }
    // Claude and Codex read a changed prompt late, so the third says it again.
    assert_eq!(prompt_blocks(&sent), [1, 1, 2]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn antigravity_gets_it_in_its_own_field() {
    let Some(sent) = run_mock("antigravity").await else {
        return;
    };
    for request in opened(&sent) {
        let params = &request["params"];
        assert!(params.get("systemPrompt").is_none());
        let text = &params["_meta"]["antigravity"]["systemPrompt"]["append"];
        assert_eq!(text, &contract(false));
    }
    // Claude and Codex read a changed prompt late, so the third says it again.
    assert_eq!(prompt_blocks(&sent), [1, 1, 2]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn any_other_agent_gets_it_after_the_first_words_of_each_opening() {
    let Some(sent) = run_mock("plain").await else {
        return;
    };
    for request in opened(&sent) {
        assert!(request["params"].get("systemPrompt").is_none());
    }
    assert_eq!(prompt_blocks(&sent), [2, 1, 2]);
    let first = sent
        .iter()
        .find(|sent| sent["method"] == "session/prompt")
        .expect("a prompt");
    assert_eq!(first["params"]["prompt"][0]["text"], "one");
    let note = first["params"]["prompt"][1]["text"].as_str().expect("text");
    assert!(note.contains(&contract(false)), "{note}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_refused_contract_does_not_keep_the_chat_closed() {
    let Some(sent) = run_mock("refuses").await else {
        return;
    };
    let carried: Vec<bool> = opened(&sent)
        .iter()
        .map(|sent| sent["params"].get("systemPrompt").is_some())
        .collect();
    assert_eq!(carried, [true, false, true, false]);
    // What did not go with the request goes with the first prompt.
    assert_eq!(prompt_blocks(&sent), [2, 1, 2]);
}

#[test]
fn a_session_without_the_hosts_tools_has_no_contract() {
    assert!(Briefing::of(Channel::SystemPrompt, &[]).is_none());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn pi_without_its_bridge_hears_nothing_of_the_hosts_tools() {
    let Some(sent) = run_mock("pi").await else {
        return;
    };
    for request in opened(&sent) {
        assert_eq!(request["params"]["mcpServers"], json!([]));
    }
    assert_eq!(prompt_blocks(&sent), [1, 1, 1]);
}
