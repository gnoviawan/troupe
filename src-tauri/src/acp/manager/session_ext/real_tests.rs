//! The session extensions against the real Codex adapter, with a throwaway
//! `CODEX_HOME` and a local stand-in for the model:
//!
//! ```sh
//! npm i --prefix /tmp/cx @agentclientprotocol/codex-acp@2.18.0
//! TROUPE_CODEX_ACP=/tmp/cx/node_modules/.bin/codex-acp \
//!   cargo test --lib real_codex_adapter -- --ignored --nocapture
//! ```

use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use super::loop_tests::Host;
use super::*;
use crate::acp::codex_agent::CODEX_ACP_CONFIG_ID;
use crate::acp::manager::real_loop_tests::find_python;

/// Passes frames through and logs what the host sends.
const TEE: &str = r#"
import json, os, subprocess, sys, threading
log, child = sys.argv[1], subprocess.Popen([sys.argv[2]], stdin=subprocess.PIPE)
def pump():
    for line in sys.stdin.buffer:
        m = json.loads(line)
        if m.get("method"):
            with open(log, "a") as f:
                f.write(json.dumps({"pid": os.getpid(), "method": m["method"], "params": m.get("params")}) + "\n")
        child.stdin.write(line); child.stdin.flush()
    child.stdin.close()
threading.Thread(target=pump, daemon=True).start()
os._exit(child.wait())
"#;

const FULL: &str = "You are running inside Troupe";

fn events(n: usize, text: &str) -> String {
    let (id, item) = (format!("resp_{n}"), format!("msg_{n}"));
    let message = |content: Value| json!({ "type": "message", "role": "assistant", "id": item, "content": content });
    [
        json!({ "type": "response.created", "response": { "id": id } }),
        json!({ "type": "response.output_item.added", "output_index": 0, "item": message(json!([])) }),
        json!({ "type": "response.output_text.delta", "item_id": item, "output_index": 0, "content_index": 0, "delta": text }),
        json!({ "type": "response.output_item.done", "output_index": 0, "item": message(json!([{ "type": "output_text", "text": text }])) }),
        json!({ "type": "response.completed", "response": { "id": id, "usage": { "input_tokens": 1, "output_tokens": 1, "total_tokens": 2 } } }),
    ]
    .iter()
    .map(|e| format!("event: {}\ndata: {e}\n\n", e["type"].as_str().unwrap()))
    .collect()
}

/// A Responses endpoint that answers every turn with "Reply n".
async fn model() -> u16 {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let count = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            let count = count.clone();
            tokio::spawn(async move {
                let mut data = Vec::new();
                let mut buf = [0u8; 8192];
                let (head, body) = loop {
                    let read = socket.read(&mut buf).await.unwrap_or(0);
                    if read == 0 {
                        return;
                    }
                    data.extend_from_slice(&buf[..read]);
                    let Some(end) = data.windows(4).position(|w| w == b"\r\n\r\n") else {
                        continue;
                    };
                    let head = String::from_utf8_lossy(&data[..end]).to_lowercase();
                    let len: usize = head
                        .lines()
                        .find_map(|l| l.strip_prefix("content-length:"))
                        .and_then(|v| v.trim().parse().ok())
                        .unwrap_or(0);
                    if data.len() >= end + 4 + len {
                        break (head, data[end + 4..].to_vec());
                    }
                };
                let reply = if head.starts_with("post")
                    && head.lines().next().unwrap().contains("/responses")
                {
                    let body: Value = serde_json::from_slice(&body).unwrap_or_default();
                    let n = count.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
                    let text = if body["text"]["format"]["schema"]["properties"]["title"].is_null()
                    {
                        format!("Reply {n}")
                    } else {
                        r#"{"title":"Mock title"}"#.to_string()
                    };
                    format!("HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\nconnection: close\r\n\r\n{}", events(n, &text))
                } else {
                    "HTTP/1.1 404 Not Found\r\ncontent-length: 0\r\nconnection: close\r\n\r\n"
                        .to_string()
                };
                let _ = socket.write_all(reply.as_bytes()).await;
                let _ = socket.shutdown().await;
            });
        }
    });
    port
}

struct Real {
    h: Host,
    binary: String,
    port: u16,
}

impl Real {
    fn config(&self, provider: &str) -> AgentConfig {
        let path = |name: &str| self.h.dir.path().join(name).to_string_lossy().into_owned();
        let p = json!({ "name": "Mock", "base_url": format!("http://127.0.0.1:{}/v1", self.port), "wire_api": "responses" });
        let codex = json!({ "model": "gpt-5.5", "model_provider": provider, "model_providers": { "mock": p, "other": p } });
        let env = [
            ("CODEX_HOME", path("home")),
            ("CODEX_CONFIG", codex.to_string()),
            ("NO_BROWSER", "1".into()),
        ];
        AgentConfig {
            config_id: Some(CODEX_ACP_CONFIG_ID.into()),
            name: "Codex".into(),
            command: find_python().unwrap().into(),
            args: vec![
                "-u".into(),
                path("tee.py"),
                path("log.jsonl"),
                self.binary.clone(),
            ],
            env: env.into_iter().map(|(k, v)| (k.to_string(), v)).collect(),
            allow_terminal: false,
        }
    }

    async fn agent(&self, provider: &str) -> AgentId {
        self.h
            .acp
            .spawn(self.config(provider))
            .await
            .unwrap()
            .agent_id
    }

    /// A chat with turns, which Troupe's store then forgets.
    async fn foreign_chat(&self, agent: &AgentId) -> String {
        let chat = self.h.chat(agent).await;
        self.h.say(agent, &chat, "f1", "foreign one").await;
        self.h.say(agent, &chat, "f2", "foreign two").await;
        tokio::time::sleep(Duration::from_secs(1)).await;
        self.h.acp.close_session(agent, chat.clone()).await.unwrap();
        self.h.store.delete_session(&chat.0).await.unwrap();
        chat.0
    }

    fn count(&self, method: &str) -> usize {
        self.h.sent(method).len()
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs TROUPE_CODEX_ACP pointing at a codex-acp binary"]
async fn real_codex_adapter() {
    let binary = std::env::var("TROUPE_CODEX_ACP").expect("TROUPE_CODEX_ACP");
    let h = Host::new(false).await;
    std::fs::write(h.dir.path().join("tee.py"), TEE).unwrap();
    std::fs::create_dir(h.dir.path().join("home")).unwrap();
    let r = Real {
        h,
        binary,
        port: model().await,
    };
    let h = &r.h;
    let agent = r.agent("mock").await;
    let offered = json!(h.acp.capabilities(&agent).unwrap())["_meta"][META_KEY].clone();
    println!("negotiated: {offered}");
    assert_eq!(offered["forkAtTurn"], true);

    // F11
    let foreign = r.foreign_chat(&agent).await;
    let (loads, closes) = (r.count("session/load"), r.count("session/close"));
    let imported = h.import(&agent, &foreign).await;
    println!(
        "F11 imported: title={:?} model={:?} prompts={:?}",
        imported.title,
        imported.model_id,
        h.prompts(&foreign).await
    );
    assert_eq!(h.prompts(&foreign).await, ["foreign one", "foreign two"]);
    assert!(imported.title.is_some() && imported.model_id.is_some());
    assert_eq!(
        (
            r.count(READ_METHOD),
            r.count("session/load"),
            r.count("session/close")
        ),
        (1, loads, closes)
    );

    // F30
    let chat = SessionId(foreign.clone());
    h.resume(&agent, &chat).await.unwrap();
    h.say(&agent, &chat, "f3", "third").await;
    assert!(h.last_note().contains(FULL), "{}", h.last_note());
    h.acp.close_session(&agent, chat.clone()).await.unwrap();
    h.resume(&agent, &chat).await.unwrap();
    h.say(&agent, &chat, "f4", "fourth").await;
    assert!(!h.last_note().contains(FULL), "{}", h.last_note());
    println!(
        "F30 full contract with the first prompt after import, not again after the next resume"
    );

    // I7
    let own = h.chat(&agent).await;
    for (turn, words) in [
        ("t1", "alpha question"),
        ("t2", "beta question"),
        ("t3", "/status"),
        ("t4", "gamma question"),
    ] {
        h.say(&agent, &own, turn, words).await;
    }
    let forked = h
        .fork(&agent, &own, ForkAt::AfterTurn("turn:t2".into()))
        .await
        .unwrap()
        .metadata;
    let cursor = h.sent("session/fork").last().unwrap()["params"]["cursorId"].clone();
    println!(
        "I7 fork after t2: cursor={cursor} title={:?} prompts={:?}",
        forked.title,
        h.prompts(&forked.session_id).await
    );
    assert!(cursor.as_str().unwrap().starts_with("before:"));
    assert_eq!(
        h.prompts(&forked.session_id).await,
        ["alpha question", "beta question"]
    );
    h.resume(&agent, &SessionId(forked.session_id.clone()))
        .await
        .unwrap();
    let whole = h.fork(&agent, &own, ForkAt::Whole).await.unwrap().metadata;
    println!(
        "I7 whole fork: prompts={:?}",
        h.prompts(&whole.session_id).await
    );
    assert_eq!(h.prompts(&whole.session_id).await.len(), 3);
    // The imported chat's third turn carried the contract note.
    let cut = h
        .fork(&agent, &chat, ForkAt::AfterTurn("turn:f3".into()))
        .await
        .unwrap()
        .metadata;
    println!(
        "I7 fork of the imported chat: prompts={:?}",
        h.prompts(&cut.session_id).await
    );
    assert_eq!(
        h.prompts(&cut.session_id).await,
        ["foreign one", "foreign two", "third"]
    );

    // I4
    let listed = || async {
        json!(h.acp.list_sessions(&agent, None, None).await.unwrap())["sessions"]
            .as_array()
            .unwrap()
            .len()
    };
    let before = listed().await;
    let mut once = crate::acp::oneshot::OneShotSession::start(
        &h.acp,
        crate::acp::oneshot::OneShotRequest {
            config: r.config("mock"),
            cwd: h.cwd(),
            model: None,
            project_id: None,
            tools: Default::default(),
            mcp_servers: vec![],
            forbid_tools: false,
        },
    )
    .await
    .unwrap();
    let meta = h.sent("session/new").last().unwrap()["params"]["_meta"]["codex"].clone();
    let answer = once
        .prompt("one shot", Duration::from_secs(60))
        .await
        .unwrap();
    once.dispose().await;
    let after = listed().await;
    println!(
        "I4 one-shot _meta.codex={meta} reply={:?} listed sessions {before} -> {after}",
        answer.text
    );
    assert_eq!(meta["ephemeral"], true);
    assert_eq!(before, after);

    // I5: another Codex client holds the thread.
    h.acp.close_session(&agent, own.clone()).await.unwrap();
    let outside = AcpManager::new(vec![]);
    let holder = outside.spawn(r.config("mock")).await.unwrap().agent_id;
    outside
        .resume_session(&holder, own.clone(), h.cwd(), vec![], None)
        .await
        .unwrap();
    let resumes = r.count("session/resume");
    let held = h.resume(&agent, &own).await.unwrap_err();
    println!(
        "I5 busy: {held} (after {} tries)",
        r.count("session/resume") - resumes
    );
    assert!(held.starts_with("ACP_THREAD_ACTIVE_WRITER: "));
    assert_eq!(r.count("session/resume") - resumes, 5);
    outside.kill(&holder).await.unwrap();

    // F29
    let local = h.chat(&agent).await;
    for (i, command) in ["/status", "/skills", "/mcp", "/plan"].iter().enumerate() {
        h.say(&agent, &local, &format!("l{i}"), command).await;
    }
    h.acp.kill(&agent).await.unwrap();
    let agent = r.agent("mock").await;
    let next = match h.reopen(&agent, &local).await {
        Err(NotReopened::Continued(next)) => next,
        other => panic!("not continued: {other:?}"),
    };
    let next = SessionId(next.session_id);
    h.reopen(&agent, &next).await.unwrap();
    h.say(&agent, &next, "n1", "now a real turn").await;
    println!(
        "F29 continued in a fresh session, continuedFrom matches: {}",
        h.store.metadata(&next.0).unwrap().continued_from.as_deref() == Some(&local.0)
    );

    // I5: another provider.
    h.acp.kill(&agent).await.unwrap();
    let other = r.agent("other").await;
    let refused = h.resume(&other, &own).await.unwrap_err();
    println!("I5 mismatch: {refused}");
    assert!(refused.starts_with("ACP_MODEL_PROVIDER_MISMATCH: "));
    let moved = h.fork(&other, &own, ForkAt::Whole).await.unwrap().metadata;
    let moved = SessionId(moved.session_id);
    h.resume(&other, &moved).await.unwrap();
    h.say(&other, &moved, "m1", "on the other provider").await;
    println!(
        "I5 the fork runs on the other provider: {:?}",
        h.prompts(&moved.0).await
    );
    r.h.end().await;
}

/// The same extensions through the ACP v2 bridge.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs TROUPE_CODEX_ACP pointing at a codex-acp binary"]
async fn real_codex_adapter_on_v2() {
    let binary = std::env::var("TROUPE_CODEX_ACP").expect("TROUPE_CODEX_ACP");
    let h = Host::new(false).await;
    std::fs::write(h.dir.path().join("tee.py"), TEE).unwrap();
    std::fs::create_dir(h.dir.path().join("home")).unwrap();
    let r = Real {
        h,
        binary,
        port: model().await,
    };
    let h = &r.h;
    let mut config = r.config("mock");
    config
        .env
        .insert(crate::acp::v2_bridge::setting::TEST_SWITCH.into(), "1".into());
    let agent = h.acp.spawn(config).await.unwrap().agent_id;
    assert_eq!(h.sent("initialize")[0]["params"]["protocolVersion"], 2);
    let offered = json!(h.acp.capabilities(&agent).unwrap())["_meta"][META_KEY].clone();
    println!("v2 negotiated: {offered}");
    assert_eq!(offered["forkAtTurn"], true);

    let foreign = r.foreign_chat(&agent).await;
    let imported = h.import(&agent, &foreign).await;
    println!(
        "v2 imported: title={:?} model={:?} prompts={:?}",
        imported.title,
        imported.model_id,
        h.prompts(&foreign).await
    );
    assert_eq!(r.count(READ_METHOD), 1);
    assert_eq!(h.prompts(&foreign).await, ["foreign one", "foreign two"]);
    assert!(imported.title.is_some() && imported.model_id.is_some());

    let own = h.chat(&agent).await;
    for (turn, words) in [("t1", "alpha"), ("t2", "beta"), ("t3", "gamma")] {
        h.say(&agent, &own, turn, words).await;
    }
    let whole = h.fork(&agent, &own, ForkAt::Whole).await.unwrap().metadata;
    assert_eq!(h.prompts(&whole.session_id).await, ["alpha", "beta", "gamma"]);
    h.acp.close_session(&agent, own.clone()).await.unwrap();
    let cut = h
        .fork(&agent, &own, ForkAt::AfterTurn("turn:t2".into()))
        .await
        .unwrap()
        .metadata;
    println!("v2 fork after t2: {:?}", h.prompts(&cut.session_id).await);
    assert_eq!(h.prompts(&cut.session_id).await, ["alpha", "beta"]);
    r.h.end().await;
}
