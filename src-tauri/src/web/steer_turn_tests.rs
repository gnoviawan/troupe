//! `steer_turn` against a scripted ACP agent (python3, stdio JSON-RPC) that
//! answers `_session/steering` the way OpenCode 2.6.1 does: `injected` while
//! a prompt is running, `promptRequired` otherwise, and no echo of the
//! steered text. The real driver, relay and durable store run.
//! `TERMUL_SKIP_REAL_LOOP_TESTS=1` skips when no interpreter is installed.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use agent_client_protocol::schema::v1::{ContentBlock, StopReason, TextContent};
use serde_json::{json, Value};
use tokio_util::sync::CancellationToken;

use crate::acp::manager::real_loop_tests::{find_python, SKIP_ENV, TIMEOUT_TEST_LOCK};
use crate::acp::{
    AcpManager, AgentConfig, AgentId, SessionCreationContext, SessionId, SessionPersistence,
    SteerResult,
};
use crate::web::prompt_turn::{
    accept_prompt_turn, complete_prompt_turn, PromptAdmission, PromptTurnRequest,
};
use crate::web::steer_turn::{steer_turn, SteerError, SteerRequest};
use crate::web::{EventStream, StreamItem, WsRelaySink};

const STEER_AGENT: &str = r#"
import json, os, sys

def send(obj):
    sys.stdout.write(json.dumps(obj) + "\n")
    sys.stdout.flush()

def chunk(sid, text):
    send({"jsonrpc": "2.0", "method": "session/update", "params": {
        "sessionId": sid,
        "update": {"sessionUpdate": "agent_message_chunk",
                   "content": {"type": "text", "text": text}}}})

running = None
for line in sys.stdin:
    msg = json.loads(line)
    method, rid = msg.get("method"), msg.get("id")
    if method == "initialize":
        result = {"protocolVersion": 1, "agentCapabilities": {"loadSession": True},
                  "authMethods": []}
        if os.environ.get("MOCK_STEERING") != "0":
            result["_meta"] = {"steering": {"supported": True}}
        send({"jsonrpc": "2.0", "id": rid, "result": result})
    elif method == "session/new":
        send({"jsonrpc": "2.0", "id": rid, "result": {"sessionId": "steer-1"}})
    elif method == "session/prompt":
        running = (rid, msg["params"]["sessionId"])
        chunk(running[1], "counting")
    elif method == "_session/steering":
        if running is None:
            send({"jsonrpc": "2.0", "id": rid,
                  "result": {"outcome": "promptRequired", "reason": "noRunningTurn"}})
        else:
            send({"jsonrpc": "2.0", "id": rid, "result": {"outcome": "injected"}})
            text = msg["params"]["prompt"][0]["text"]
            chunk(running[1], "followed " + text)
            send({"jsonrpc": "2.0", "id": running[0], "result": {"stopReason": "end_turn"}})
            running = None
    elif method == "session/cancel" and running is not None:
        send({"jsonrpc": "2.0", "id": running[0], "result": {"stopReason": "cancelled"}})
        running = None
"#;

struct SteerHarness {
    acp: Arc<AcpManager>,
    relay: Arc<WsRelaySink>,
    persistence: Arc<SessionPersistence>,
    agent_id: AgentId,
    session_id: SessionId,
    rx: EventStream,
    dir: PathBuf,
    _serial: tokio::sync::MutexGuard<'static, ()>,
}

impl SteerHarness {
    async fn start(steering: bool) -> Option<Self> {
        let Some(python) = find_python() else {
            if std::env::var(SKIP_ENV).as_deref() == Ok("1") {
                return None;
            }
            panic!("steer tests need python3 on PATH, or {SKIP_ENV}=1 to skip");
        };
        let serial = TIMEOUT_TEST_LOCK.lock().await;
        let dir = std::env::temp_dir().join(format!("troupe-steer-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let script = dir.join("steer_agent.py");
        std::fs::write(&script, STEER_AGENT).unwrap();
        let persistence = SessionPersistence::open(dir.join("sessions"))
            .await
            .unwrap();
        let relay = Arc::new(WsRelaySink::with_persistence(64, persistence.clone()));
        let acp = Arc::new(AcpManager::with_persistence(
            vec![relay.clone()],
            persistence.clone(),
        ));
        let mut env = std::collections::HashMap::new();
        env.insert(
            "MOCK_STEERING".to_string(),
            if steering { "1" } else { "0" }.to_string(),
        );
        let spawned = acp
            .spawn(AgentConfig {
                config_id: None,
                name: "steer-agent".to_string(),
                command: python.to_string(),
                args: vec!["-u".to_string(), script.to_string_lossy().to_string()],
                env,
                allow_terminal: false,
            })
            .await
            .expect("steer agent initializes");
        let session = acp
            .new_session_with_context(
                &spawned.agent_id,
                dir.to_string_lossy().to_string(),
                vec![],
                SessionCreationContext::default(),
            )
            .await
            .expect("steer session");
        relay.seed_session_for_test(&session.session_id.0);
        let (_client, rx, _replay, _) = relay
            .subscribe(&session.session_id.0, None, None, &CancellationToken::new())
            .await;
        Some(Self {
            acp,
            relay,
            persistence,
            agent_id: spawned.agent_id,
            session_id: session.session_id,
            rx,
            dir,
            _serial: serial,
        })
    }

    fn text(text: &str) -> Vec<ContentBlock> {
        vec![ContentBlock::Text(TextContent::new(text))]
    }

    async fn steer(&self, text: &str) -> Result<SteerResult, SteerError> {
        steer_turn(
            &self.acp,
            &self.relay,
            SteerRequest {
                agent_id: self.agent_id.clone(),
                session_id: self.session_id.clone(),
                content: Self::text(text),
                steer_id: Some("steer-a".to_string()),
            },
        )
        .await
    }

    /// Event types and payloads up to and including `prompt_complete`.
    async fn events_through_terminator(&mut self) -> Vec<(String, Value)> {
        let mut seen = Vec::new();
        loop {
            let item = tokio::time::timeout(Duration::from_secs(30), self.rx.recv())
                .await
                .expect("terminator arrives");
            let Some(StreamItem::Event(event)) = item else {
                panic!("subscription ended before the terminator");
            };
            let done = event.type_ == "prompt_complete";
            seen.push((event.type_.clone(), event.payload.clone()));
            if done {
                return seen;
            }
        }
    }

    async fn finish(self) {
        let _ = self.acp.kill(&self.agent_id).await;
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn steer_with_no_running_turn_needs_a_prompt_and_records_nothing() {
    let Some(h) = SteerHarness::start(true).await else {
        return;
    };
    let crew = crate::crew::installed_for_test();
    let _answering = crew.answers(&h.session_id.0, Some("turn-1"), None, None);
    assert_eq!(
        h.steer("put the total on top").await.unwrap(),
        SteerResult::PromptRequired {
            reason: Some("noRunningTurn".to_string())
        }
    );
    let said = crew.said_in(&h.session_id.0).unwrap();
    assert!(
        !said.proves("put the total on top"),
        "the agent never had it"
    );
    h.persistence.flush_all().await.unwrap();
    let records = h
        .persistence
        .replay_after_async(h.session_id.0.clone(), 0)
        .await
        .unwrap();
    assert!(
        records.iter().all(|record| record.type_ != "user_steer"),
        "a refused steer leaves no record"
    );
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn steer_joins_the_running_turn_and_replays_as_a_steered_bubble() {
    let Some(mut h) = SteerHarness::start(true).await else {
        return;
    };
    let caps = h.acp.list_agent_summaries();
    assert!(
        caps.iter()
            .any(|agent| crate::acp::manager::supports_steering(&agent.capabilities)),
        "list_agents carries the steering flag"
    );
    let blocks = SteerHarness::text("count to 200");
    let running = match accept_prompt_turn(
        &h.acp,
        &h.relay,
        PromptTurnRequest {
            agent_id: h.agent_id.clone(),
            session_id: h.session_id.clone(),
            content: blocks.clone(),
            record_content: blocks,
            turn_id: Some("turn-1".to_string()),
            origin: crate::web::prompt_turn::TurnOrigin::User,
        },
    )
    .await
    {
        Ok(PromptAdmission::Running(running)) => running,
        _ => panic!("the prompt starts"),
    };
    // As when a crew member answers in this chat.
    let crew = crate::crew::installed_for_test();
    let (chat, turn) = (h.session_id.0.as_str(), Some("turn-1"));
    let _answering = crew.answers(chat, turn, None, Some("count to 200"));

    let (agent, chat) = (&h.agent_id, h.session_id.clone());
    let (earlier, words) = (Some("turn-0".to_string()), SteerHarness::text("say LEMON"));
    let late = h.acp.steer_prompt(agent, chat, earlier, words).await;
    let another = SteerResult::PromptRequired {
        reason: Some("anotherTurn".to_string()),
    };
    assert_eq!(late.unwrap(), another, "the turn it was for is over");
    assert_eq!(
        h.steer("say PINEAPPLE").await.unwrap(),
        SteerResult::Injected {
            turn_id: Some("turn-1".to_string())
        }
    );
    let said = crew.said_in(&h.session_id.0).unwrap();
    assert!(said.proves("say PINEAPPLE"), "the user wrote that too");
    let stop = complete_prompt_turn(&h.acp, running).await.unwrap();
    assert_eq!(stop, StopReason::EndTurn);

    let events = h.events_through_terminator().await;
    let kinds: Vec<&str> = events
        .iter()
        .map(|(kind, _)| kind.as_str())
        .filter(|kind| {
            matches!(
                *kind,
                "user_prompt" | "user_steer" | "message_chunk" | "prompt_complete"
            )
        })
        .collect();
    assert_eq!(
        kinds,
        [
            "user_prompt",
            "message_chunk",
            "user_steer",
            "message_chunk",
            "prompt_complete"
        ],
        "one turn: the steer sits inside it, before the reply that follows it"
    );
    let steer = &events
        .iter()
        .find(|(kind, _)| kind == "user_steer")
        .unwrap()
        .1;
    assert_eq!(steer["turnId"], json!("turn-1"));
    assert_eq!(steer["steerId"], json!("steer-a"));
    assert_eq!(
        steer["content"],
        json!([{ "type": "text", "text": "say PINEAPPLE" }])
    );

    // Reopen: the steer is a user bubble of its own between the two replies,
    // and the stored message count agrees with the fold.
    let payload = h
        .persistence
        .session_payload_async(&h.session_id.0)
        .await
        .unwrap();
    let rows: Vec<(&str, bool)> = payload
        .messages
        .iter()
        .map(|message| (message.role, message.steered))
        .collect();
    assert_eq!(
        rows,
        [
            ("user", false),
            ("agent", false),
            ("user", true),
            ("agent", false)
        ]
    );
    assert_eq!(payload.messages[2].id, "steer:steer-a");
    assert_eq!(
        h.persistence
            .metadata(&h.session_id.0)
            .unwrap()
            .message_count,
        payload.messages.len() as u64
    );
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn agent_without_steering_is_unsupported() {
    let Some(h) = SteerHarness::start(false).await else {
        return;
    };
    assert!(matches!(
        h.steer("hello").await,
        Err(SteerError::Unsupported)
    ));
    h.finish().await;
}
