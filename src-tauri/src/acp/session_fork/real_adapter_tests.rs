//! Forking through the real Claude adapter, against a scripted model.
//!
//! `TROUPE_TEST_CLAUDE_ACP=<path to claude-agent-acp> cargo test --lib
//! real_adapter_tests -- --ignored --nocapture`

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};

use agent_client_protocol::v1::schema::{ContentBlock, TextContent};
use axum::response::IntoResponse;
use serde_json::{json, Value};

use super::*;
use crate::acp::config::AgentConfig;
use crate::acp::manager::{ConfigOptionValue, SessionCreationContext};
use crate::acp::{AgentId, SpawnScope};
use crate::web::prompt_turn::{run_prompt_turn, PromptTurnRequest, TurnOrigin};
use crate::web::WsRelaySink;

#[derive(Default)]
struct Model {
    answers: AtomicUsize,
    /// The messages of each request that offered tools.
    seen: Mutex<Vec<String>>,
}

/// The newest user text of a request, or `None` after a tool result.
fn newest(body: &Value) -> Option<String> {
    let last = body["messages"].as_array()?.last()?;
    let blocks = match &last["content"] {
        Value::Array(blocks) => blocks.clone(),
        text => vec![json!({ "type": "text", "text": text })],
    };
    if blocks.iter().any(|block| block["type"] == "tool_result") {
        return None;
    }
    Some(
        blocks
            .iter()
            .filter_map(|b| b["text"].as_str())
            .collect::<Vec<_>>()
            .join("\n"),
    )
}

/// A prompt `READ <id> <path>` makes the model read that file once.
fn answer(model: &Model, body: &Value) -> axum::response::Response {
    let talks = body["tools"]
        .as_array()
        .is_some_and(|tools| !tools.is_empty());
    if talks {
        model.seen.lock().push(body["messages"].to_string());
    }
    let text = newest(body).filter(|_| talks).unwrap_or_default();
    let read = text
        .lines()
        .find_map(|line| line.strip_prefix("READ ")?.split_once(' '));
    let (block, delta, stop) = match read {
        Some((id, path)) => (
            json!({ "type": "tool_use", "id": id, "name": "Read", "input": {} }),
            json!({ "type": "input_json_delta", "partial_json": json!({ "file_path": path }).to_string() }),
            "tool_use",
        ),
        None => (
            json!({ "type": "text", "text": "" }),
            json!({ "type": "text_delta", "text": "fine" }),
            "end_turn",
        ),
    };
    let id = format!("msg_{}", model.answers.fetch_add(1, Ordering::SeqCst));
    let mut message = json!({ "id": id, "type": "message", "role": "assistant", "model": body["model"],
        "content": [], "stop_reason": null, "stop_sequence": null,
        "usage": { "input_tokens": 10, "output_tokens": 10 } });
    if body["stream"] != true {
        message["content"] = json!([{ "type": "text", "text": "fine" }]);
        message["stop_reason"] = json!("end_turn");
        return axum::Json(message).into_response();
    }
    let events = [
        json!({ "type": "message_start", "message": message }),
        json!({ "type": "content_block_start", "index": 0, "content_block": block }),
        json!({ "type": "content_block_delta", "index": 0, "delta": delta }),
        json!({ "type": "content_block_stop", "index": 0 }),
        json!({ "type": "message_delta", "delta": { "stop_reason": stop, "stop_sequence": null },
            "usage": { "output_tokens": 10 } }),
        json!({ "type": "message_stop" }),
    ];
    let stream: String = events
        .iter()
        .map(|e| format!("event: {}\ndata: {e}\n\n", e["type"].as_str().unwrap()))
        .collect();
    ([("content-type", "text/event-stream")], stream).into_response()
}

async fn serve(model: Arc<Model>) -> String {
    let app = axum::Router::new()
        .route(
            "/v1/messages/count_tokens",
            axum::routing::post(|| async { axum::Json(json!({ "input_tokens": 10 })) }),
        )
        .route(
            "/v1/messages",
            axum::routing::post(move |axum::Json(body): axum::Json<Value>| async move {
                answer(&model, &body)
            }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    url
}

struct World {
    acp: Arc<AcpManager>,
    relay: Arc<WsRelaySink>,
    store: Arc<SessionPersistence>,
    model: Arc<Model>,
    config: AgentConfig,
    cwd: String,
    _dir: tempfile::TempDir,
}

fn scope(chat: crate::acp::claude_agent::LaunchChat) -> SpawnScope {
    SpawnScope {
        project_id: Some("p".into()),
        chat,
    }
}

impl World {
    async fn new() -> Self {
        let bin = std::env::var("TROUPE_TEST_CLAUDE_ACP").expect("TROUPE_TEST_CLAUDE_ACP");
        let dir = tempfile::tempdir().unwrap();
        let sub = |name: &str| {
            let path = dir.path().join(name);
            std::fs::create_dir_all(&path).unwrap();
            path.canonicalize().unwrap().to_string_lossy().into_owned()
        };
        let (home, cwd, tmp) = (sub("home"), sub("project"), sub("tmp"));
        std::fs::write(format!("{cwd}/a.txt"), "hello").unwrap();
        let model = Arc::new(Model::default());
        let url = serve(model.clone()).await;
        let env: HashMap<String, String> = [
            ("HOME", home.as_str()),
            ("CLAUDE_CONFIG_DIR", &format!("{home}/.claude")),
            ("TMPDIR", &tmp),
            ("ANTHROPIC_BASE_URL", &url),
            ("ANTHROPIC_API_KEY", "no-key"),
            ("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "1"),
            ("DISABLE_AUTOUPDATER", "1"),
            ("ENABLE_TOOL_SEARCH", "false"),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
        let config = AgentConfig {
            config_id: Some("real-claude".into()),
            name: "Claude".into(),
            command: bin,
            args: vec![],
            env,
            allow_terminal: false,
        };
        let store = SessionPersistence::open(dir.path().join("store"))
            .await
            .unwrap();
        let relay = Arc::new(WsRelaySink::with_persistence(256, store.clone()));
        let acp = Arc::new(AcpManager::with_persistence(
            vec![relay.clone()],
            store.clone(),
        ));
        Self {
            acp,
            relay,
            store,
            model,
            config,
            cwd,
            _dir: dir,
        }
    }

    async fn open(&self) -> (AgentId, SessionId) {
        let spawned = self
            .acp
            .spawn_with_command_id(self.config.clone(), None, scope(Default::default()))
            .await
            .unwrap();
        let caps = json!(spawned.capabilities);
        println!("advertised: {}", caps["_meta"]["troupe/fork"]);
        assert_eq!(
            caps["_meta"]["troupe/fork"],
            json!({ "supported": true, "atMessage": true })
        );
        let context = SessionCreationContext {
            project_id: Some("p".into()),
            ..Default::default()
        };
        let made = self
            .acp
            .new_session_with_context(&spawned.agent_id, self.cwd.clone(), vec![], context)
            .await
            .unwrap();
        (spawned.agent_id, made.session_id)
    }

    async fn reopen(&self, chat: &SessionId) -> (AgentId, Value) {
        let launch = crate::acp::claude_agent::LaunchChat::Existing(chat.clone());
        let agent = self
            .acp
            .spawn_with_command_id(self.config.clone(), None, scope(launch))
            .await
            .unwrap()
            .agent_id;
        let opened = self
            .acp
            .resume_session(&agent, chat.clone(), self.cwd.clone(), vec![], Some(vec![]))
            .await
            .unwrap();
        (agent, json!(opened.config_options))
    }

    async fn say(&self, agent: &AgentId, chat: &SessionId, turn: &str, text: &[&str]) {
        let blocks: Vec<ContentBlock> = text
            .iter()
            .map(|t| ContentBlock::Text(TextContent::new(*t)))
            .collect();
        let request = PromptTurnRequest {
            agent_id: agent.clone(),
            session_id: chat.clone(),
            content: blocks.clone(),
            record_content: blocks,
            turn_id: Some(turn.into()),
            origin: TurnOrigin::User,
        };
        run_prompt_turn(&self.acp, &self.relay, request)
            .await
            .unwrap();
    }

    async fn fork(&self, chat: &SessionId, before: Option<&str>) -> Result<SessionId, ForkError> {
        let request = ForkRequest {
            session_id: chat.0.clone(),
            before_message_id: before.map(|turn| format!("turn:{turn}")),
            command_id: None,
        };
        let made = fork_session(&self.acp, &self.store, request, || Ok(())).await;
        println!(
            "fork before {before:?}: {:?}",
            made.as_ref().map(|m| (&m.title, m.message_count))
        );
        made.map(|made| SessionId(made.session_id))
    }

    async fn log(&self, chat: &SessionId) -> Vec<PersistedEventRecord> {
        self.store.flush_session(&chat.0).await.unwrap();
        self.store.replay_after(&chat.0, 0).unwrap()
    }

    async fn turns(&self, chat: &SessionId) -> Vec<String> {
        saved_turns(&self.log(chat).await)
            .into_iter()
            .map(|t| t.id.replace("turn:", ""))
            .collect()
    }

    /// What Claude itself holds for the chat.
    async fn claude_holds(&self, chat: &SessionId) -> Vec<String> {
        let launch = ForkLaunch {
            config: self.config.clone(),
            profile: None,
            project_id: None,
            init_timeout: std::time::Duration::from_secs(60),
            open_timeout: std::time::Duration::from_secs(60),
        };
        let mut adapter = Adapter::start(&launch).await.unwrap();
        let turns = adapter.read(&chat.0, &self.cwd).await.unwrap();
        adapter.stop().await;
        let held: Vec<String> = turns.iter().map(|t| t.text().to_string()).collect();
        println!("claude holds: {held:?}");
        held
    }

    fn last_seen(&self) -> String {
        self.model.seen.lock().last().cloned().unwrap()
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "runs the real Claude adapter"]
async fn the_real_adapter_forks_at_the_end_and_before_a_message() {
    let w = World::new().await;
    let (agent, chat) = w.open().await;
    let sonnet = ConfigOptionValue::from_json(&json!("sonnet")).unwrap();
    w.acp
        .set_config_option(&agent, chat.clone(), "model".into(), sonnet)
        .await
        .unwrap();
    w.say(&agent, &chat, "t1", &["alpha question"]).await;
    w.say(
        &agent,
        &chat,
        "t2",
        &[&format!("READ toolu_one {}/a.txt", w.cwd), "bravo block"],
    )
    .await;
    w.say(&agent, &chat, "t3", &["/context"]).await;
    w.say(&agent, &chat, "t4", &["again"]).await;
    w.say(&agent, &chat, "t5", &["again"]).await;
    w.say(&agent, &chat, "t6", &["charlie question"]).await;

    assert_eq!(
        w.fork(&chat, Some("t1")).await,
        Err(ForkError::Refused(FIRST))
    );
    assert!(matches!(
        w.fork(&chat, Some("t3")).await,
        Err(ForkError::Refused(_))
    ));

    let fork = w.fork(&chat, Some("t5")).await.unwrap();
    assert_eq!(w.turns(&fork).await, ["t1", "t2", "t3", "t4"]);
    assert!(w
        .log(&fork)
        .await
        .iter()
        .any(|r| r.payload["toolCall"]["toolCallId"] == "toolu_one"));
    assert_eq!(w.claude_holds(&fork).await.len(), 3);

    let (other, options) = w.reopen(&fork).await;
    let model = options
        .as_array()
        .unwrap()
        .iter()
        .find(|o| o["id"] == "model")
        .unwrap();
    assert_eq!(model["currentValue"], "sonnet");
    w.say(&other, &fork, "t7", &["delta question"]).await;
    let seen = w.last_seen();
    assert!(
        seen.contains("alpha question") && seen.contains("toolu_one"),
        "{seen}"
    );
    assert_eq!(seen.matches("again").count(), 1, "{seen}");
    assert!(!seen.contains("charlie question"), "{seen}");

    // The source goes on as before.
    w.say(&agent, &chat, "t8", &["echo question"]).await;
    let seen = w.last_seen();
    assert!(
        seen.contains("charlie question") && !seen.contains("delta question"),
        "{seen}"
    );

    let nested = w.fork(&fork, Some("t2")).await.unwrap();
    assert_eq!(w.turns(&nested).await, ["t1"]);
    assert_eq!(w.claude_holds(&nested).await.len(), 1);

    // After a restart the live cursors are gone.
    w.acp.kill(&agent).await.unwrap();
    let whole = w.fork(&chat, None).await.unwrap();
    assert_eq!(w.turns(&whole).await, w.turns(&chat).await);
    assert_eq!(w.claude_holds(&whole).await.len(), 6);
    let (agent, _) = w.reopen(&chat).await;
    let late = w.fork(&chat, Some("t6")).await.unwrap();
    assert_eq!(w.claude_holds(&late).await.len(), 4);

    w.say(&agent, &chat, "t9", &["/compact"]).await;
    w.say(&agent, &chat, "t10", &["foxtrot question"]).await;
    w.say(&agent, &chat, "t11", &["golf question"]).await;
    assert_eq!(w.claude_holds(&chat).await.len(), 8);
    let after = w.fork(&chat, Some("t11")).await.unwrap();
    assert_eq!(w.turns(&after).await.last().unwrap(), "t10");
    let held = w.claude_holds(&after).await;
    assert!(held.last().unwrap().contains("foxtrotquestion"));
    w.acp.kill_all().await;
}
