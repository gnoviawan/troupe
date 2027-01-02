//! OpenCode's modes and attachments through the production connection.

use std::time::Duration;

use serde_json::{json, Value};

use super::*;
use crate::web::prompt_turn::{
    accept_prompt_turn, complete_prompt_turn, PromptAdmission, PromptTurnRequest,
};
use crate::web::WsRelaySink;

/// OpenCode 2.7 sends both views of the mode, 2.6 the option alone. Neither
/// echoes a switch, and 2.6 here knows no `session/set_mode`.
const MOCK_AGENT: &str = r#"
import json, sys

version = sys.argv[1]
legacy = version != "2.6.0"
mode = "build"
choices = [("build", "Build"), ("plan", "Plan")]

def send(obj):
    obj["jsonrpc"] = "2.0"
    sys.stdout.write(json.dumps(obj) + "\n")
    sys.stdout.flush()

def options():
    return [
        {"id": "model", "name": "Model", "category": "model", "type": "select", "currentValue": "mock/m1",
         "options": [{"value": "mock/m1", "name": "Mock / M1"}]},
        {"id": "mode", "name": "Session Mode", "category": "mode", "type": "select", "currentValue": mode,
         "options": [{"value": v, "name": n} for v, n in choices]},
    ]

def opened():
    out = {"configOptions": options()}
    if legacy:
        out["modes"] = {"currentModeId": mode, "availableModes": [{"id": v, "name": n} for v, n in choices]}
    return out

for line in sys.stdin:
    msg = json.loads(line)
    method, rid, params = msg.get("method"), msg.get("id"), msg.get("params") or {}
    result = {}
    if method == "initialize":
        result = {"protocolVersion": 1, "agentInfo": {"name": "OpenCode", "version": version},
                  "agentCapabilities": {"loadSession": True, "promptCapabilities": {"image": True, "embeddedContext": True},
                                        "sessionCapabilities": {"resume": {}, "close": {}}}}
    elif method == "session/new":
        result = dict(opened(), sessionId="ses_1")
    elif method in ("session/resume", "session/load"):
        result = opened()
    elif method == "session/set_config_option":
        if params["configId"] == "mode":
            mode = params["value"]
        result = {"configOptions": options()}
    elif method == "session/set_mode":
        if not legacy:
            send({"id": rid, "error": {"code": -32601, "message": "no set_mode"}})
            continue
        mode = params["modeId"]
    elif method == "session/prompt":
        update = {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": json.dumps(params["prompt"])}}
        send({"method": "session/update", "params": {"sessionId": "ses_1", "update": update}})
        result = {"stopReason": "end_turn"}
    if rid is not None and method is not None:
        send({"id": rid, "result": result})
"#;

#[derive(Default)]
struct EventLog(Mutex<Vec<(String, Value)>>);

impl EventSink for EventLog {
    fn emit(&self, event: &crate::web::sink::AcpEvent) {
        self.0.lock().push((event.type_.to_string(), event.payload.clone()));
    }
}

struct Host {
    acp: Arc<AcpManager>,
    relay: Arc<WsRelaySink>,
    log: Arc<EventLog>,
    agent: AgentId,
    cwd: String,
}

impl Host {
    async fn spawn(command: String, args: Vec<String>, env: HashMap<String, String>, cwd: String) -> Self {
        let log = Arc::new(EventLog::default());
        let relay = Arc::new(WsRelaySink::new());
        let acp = Arc::new(AcpManager::new(vec![relay.clone(), log.clone()]));
        let config = AgentConfig {
            config_id: Some("acp-registry:opencode".into()),
            name: "OpenCode".into(),
            command,
            args,
            env,
            allow_terminal: false,
        };
        let spawned = acp.spawn(config).await.expect("the agent initializes");
        Self { acp, relay, log, agent: spawned.agent_id, cwd }
    }

    async fn open(&self) -> (SessionId, Value) {
        let session = self.acp.new_session(&self.agent, self.cwd.clone(), vec![]).await.unwrap();
        self.relay.seed_session_for_test(&session.session_id.0);
        (session.session_id, serde_json::to_value(session.modes).unwrap())
    }

    /// The mode each event since the last call told.
    fn told(&self) -> Vec<String> {
        std::mem::take(&mut *self.log.0.lock())
            .into_iter()
            .filter_map(|(kind, e)| match kind.as_str() {
                "acp:mode_update" => Some(format!("mode={}", e["currentModeId"].as_str()?)),
                "acp:config_options_update" => {
                    let options = e["configOptions"].as_array()?;
                    let mode = options.iter().find(|o| o["id"] == "mode")?;
                    Some(format!("option={}", mode["currentValue"].as_str()?))
                }
                _ => None,
            })
            .collect()
    }

    async fn switches(&self, sid: &SessionId) -> (Vec<String>, Vec<String>) {
        tokio::time::sleep(Duration::from_millis(300)).await;
        self.told();
        let plan = ConfigOptionValue::Text("plan".into());
        self.acp.set_config_option(&self.agent, sid.clone(), "mode".into(), plan).await.unwrap();
        tokio::time::sleep(Duration::from_millis(300)).await;
        let by_option = self.told();
        self.acp.set_mode(&self.agent, sid.clone(), "build".into()).await.unwrap();
        tokio::time::sleep(Duration::from_millis(300)).await;
        (by_option, self.told())
    }

    async fn turn(&self, sid: &SessionId, blocks: Value) -> Result<StopReason, String> {
        let blocks: Vec<ContentBlock> = serde_json::from_value(blocks).unwrap();
        let request = PromptTurnRequest {
            agent_id: self.agent.clone(),
            session_id: sid.clone(),
            content: blocks.clone(),
            record_content: blocks,
            turn_id: Some("t1".into()),
            origin: crate::web::prompt_turn::TurnOrigin::User,
        };
        let turn = async {
            match accept_prompt_turn(&self.acp, &self.relay, request).await {
                Ok(PromptAdmission::Running(running)) => complete_prompt_turn(&self.acp, running).await,
                Ok(PromptAdmission::Receipt(_)) => Err("unexpected receipt".to_string()),
                Err(error) => Err(error.into_message()),
            }
        };
        tokio::time::timeout(Duration::from_secs(40), turn).await.expect("turn finishes")
    }

    fn all(&self) -> String {
        self.log.0.lock().iter().map(|(k, e)| format!("{k} {e}\n")).collect()
    }
}

fn attachments(dir: &std::path::Path) -> Value {
    let big = dir.join("big.log");
    std::fs::File::create(&big).unwrap().set_len(21 * 1024 * 1024).unwrap();
    let hash = dir.join("c#.txt");
    std::fs::write(&hash, "HASHCONTENT").unwrap();
    let uri = |p: &std::path::Path| url::Url::from_file_path(p).unwrap().to_string().replace("%23", "#");
    json!([
        { "type": "text", "text": "look" },
        { "type": "resource_link", "uri": uri(&big), "name": "big.log", "mimeType": "text/plain" },
        { "type": "resource_link", "uri": uri(&hash), "name": "c#.txt", "mimeType": "text/plain" },
        { "type": "resource", "resource": { "uri": "attachment:///a.pdf", "mimeType": "application/pdf", "blob": "JVBERi0xLjcKJSVFT0YK" } },
    ])
}

async fn mock_run(version: &str) {
    let _serial = super::real_loop_tests::TIMEOUT_TEST_LOCK.lock().await;
    let Some(python) = super::real_loop_tests::find_python() else {
        assert_eq!(std::env::var("TERMUL_SKIP_REAL_LOOP_TESTS").as_deref(), Ok("1"), "needs python3");
        return;
    };
    let root = tempfile::tempdir().unwrap();
    let script = root.path().join("mock.py");
    std::fs::write(&script, MOCK_AGENT).unwrap();
    let home = root.path().to_string_lossy().into_owned();
    let env = HashMap::from([("HOME".to_string(), home.clone()), ("XDG_CONFIG_HOME".to_string(), home.clone())]);
    let args = vec!["-u".into(), script.to_string_lossy().into_owned(), version.into(), "acp".into()];
    let host = Host::spawn(python.to_string(), args, env, home).await;
    let (sid, modes) = host.open().await;
    assert_eq!(modes["currentModeId"], "build", "{version}: {modes}");
    let (by_option, by_mode) = host.switches(&sid).await;
    assert_eq!(by_option, ["mode=plan", "option=plan"]);
    assert_eq!(by_mode, ["option=build", "mode=build"]);

    host.turn(&sid, attachments(root.path())).await.unwrap();
    let said: String = host
        .log
        .0
        .lock()
        .iter()
        .filter(|(k, _)| k == "acp:message_chunk")
        .filter_map(|(_, e)| e["content"]["text"].as_str().map(str::to_string))
        .collect();
    assert!(said.contains("File not attached"), "{said}");
    assert!(said.contains("c%23.txt"), "{said}");
    assert!(said.contains("JVBERi0xLjcKJSVFT0YK"), "{said}");
    assert!(host.all().contains("big.log was sent as a path"));
    let _ = host.acp.kill(&host.agent).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn opencode_2_7_keeps_both_views_in_step() {
    mock_run("2.7.0").await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn opencode_2_6_gets_both_views() {
    mock_run("2.6.0").await;
}

/// Against a real `opencode` whose HOME has a working model:
/// `OPENCODE_BIN=... OPENCODE_HOME=... cargo test --lib real_opencode_composer -- --ignored --nocapture`
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore]
async fn real_opencode_composer() {
    let bin = std::env::var("OPENCODE_BIN").unwrap();
    let home = std::env::var("OPENCODE_HOME").unwrap();
    let env = [
        ("HOME", home.clone()),
        ("XDG_CONFIG_HOME", format!("{home}/.config")),
        ("XDG_DATA_HOME", format!("{home}/.local/share")),
        ("XDG_STATE_HOME", format!("{home}/.local/state")),
        ("XDG_CACHE_HOME", format!("{home}/.cache")),
        ("MOCK_KEY", "k".to_string()),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), v))
    .collect();
    let root = tempfile::tempdir().unwrap();
    let cwd = root.path().to_string_lossy().into_owned();
    let host = Host::spawn(bin, vec!["acp".into()], env, cwd.clone()).await;
    let (sid, modes) = host.open().await;
    println!("modes: {modes}");
    assert_eq!(modes["currentModeId"], "build");
    let (by_option, by_mode) = host.switches(&sid).await;
    println!("set_config_option mode=plan -> {by_option:?}");
    println!("set_mode build -> {by_mode:?}");
    assert_eq!(by_option, ["mode=plan", "option=plan"]);
    assert_eq!(by_mode, ["option=build", "mode=build"]);
    let stop = host.turn(&sid, attachments(root.path())).await;
    println!("prompt with a 21 MiB link, c#.txt and a PDF blob -> {stop:?}");
    assert_eq!(stop.unwrap(), StopReason::EndTurn);
    assert!(host.all().contains("big.log was sent as a path"));
    let _ = host.acp.kill(&host.agent).await;
}
