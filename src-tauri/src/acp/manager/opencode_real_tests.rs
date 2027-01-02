//! The same flows against the real `opencode`, with a scripted model.
//!
//! `TROUPE_TEST_OPENCODE=<path to opencode> cargo test --lib real_opencode -- --ignored --nocapture`

use axum::response::IntoResponse;

use super::*;
use crate::acp::agent_process::SideProcess;

type Seen = Arc<Mutex<Vec<String>>>;

fn answer(seen: &Seen, body: &Value) -> axum::response::Response {
    let talks = body["tools"].as_array().is_some_and(|t| !t.is_empty());
    let messages = body["messages"].to_string();
    if talks {
        seen.lock().push(messages.clone());
    }
    let usage = json!({ "prompt_tokens": 100, "completion_tokens": 10, "total_tokens": 110 });
    if body["stream"] != true {
        return axum::Json(json!({ "id": "c", "object": "chat.completion", "usage": usage,
            "choices": [{ "index": 0, "message": { "role": "assistant", "content": "fine" }, "finish_reason": "stop" }] }))
        .into_response();
    }
    let chunk = |delta: Value, finish: Value| {
        let c = json!({ "id": "c", "object": "chat.completion.chunk", "created": 1, "model": body["model"],
            "choices": [{ "index": 0, "delta": delta, "finish_reason": finish }], "usage": usage });
        format!("data: {c}\n\n")
    };
    let kid = talks
        && messages.contains("SPAWNKID")
        && !body["messages"]
            .as_array()
            .unwrap()
            .iter()
            .any(|m| m["role"] == "assistant");
    let (delta, finish) = if kid {
        let args = json!({ "agent": "general", "description": "Look around", "prompt": "KIDWORK" });
        (
            json!({ "tool_calls": [{ "index": 0, "id": "call_1", "type": "function", "function": { "name": "subagent", "arguments": args.to_string() } }] }),
            "tool_calls",
        )
    } else {
        (json!({ "content": "fine answer" }), "stop")
    };
    let stream = chunk(json!({ "role": "assistant", "content": "" }), Value::Null)
        + &chunk(delta, Value::Null)
        + &chunk(json!({}), json!(finish))
        + "data: [DONE]\n\n";
    ([("content-type", "text/event-stream")], stream).into_response()
}

fn config(url: &str, extra: bool) -> Value {
    let model = json!({ "name": "M", "capabilities": { "tools": true, "input": ["text"], "output": ["text"] },
        "limit": { "context": 100000, "output": 8000 } });
    let mut models = json!({ "m1": model });
    let mut agents = json!({});
    if extra {
        models["m2"] = model;
        agents["rev"] = json!({ "mode": "primary", "description": "review" });
    }
    json!({ "model": "mock/m1", "agents": agents, "providers": { "mock": { "name": "Mock", "env": ["MOCK_KEY"],
        "package": "@opencode/ai/providers/openai-compatible", "settings": { "baseURL": format!("{url}/v1") }, "models": models } } })
}

async fn raw(host: &Host, method: &str, params: Value) -> Value {
    let mut side = SideProcess::spawn(&host.config.to_mcp_server(None)).unwrap();
    side.request(
        "initialize",
        json!({ "protocolVersion": 1, "clientCapabilities": {} }),
        |_, _| {},
    )
    .await
    .unwrap();
    let out = side.request(method, params, |_, _| {}).await;
    side.stop().await;
    out.unwrap_or_else(|e| json!({ "error": format!("{e:?}") }))
}

async fn stored(host: &Host) -> Vec<String> {
    let listed = raw(host, "session/list", json!({ "cwd": host.cwd() })).await;
    listed["sessions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["sessionId"].as_str().unwrap().to_string())
        .collect()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore]
async fn real_opencode_sessions() {
    let binary = std::env::var("TROUPE_TEST_OPENCODE").expect("TROUPE_TEST_OPENCODE");
    let _serial = super::super::super::real_loop_tests::TIMEOUT_TEST_LOCK
        .lock()
        .await;
    let seen = Seen::default();
    let model = seen.clone();
    let app = axum::Router::new().fallback(move |body: String| async move {
        match serde_json::from_str::<Value>(&body) {
            Ok(body) => answer(&model, &body),
            Err(_) => axum::Json(json!({ "data": [{ "id": "m1" }] })).into_response(),
        }
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

    let mut host = Host::start().await.unwrap();
    let root = std::fs::canonicalize(host.root.path()).unwrap();
    let home = root.join("home");
    let at = |name: &str| home.join(name).to_string_lossy().into_owned();
    std::fs::create_dir_all(at(".config/opencode")).unwrap();
    let write = |extra| {
        std::fs::write(
            at(".config/opencode/opencode.json"),
            config(&url, extra).to_string(),
        )
        .unwrap()
    };
    write(true);
    host.config.command = binary;
    host.config.args = vec!["acp".into()];
    for (name, value) in [
        ("HOME", home.to_string_lossy().into_owned()),
        ("XDG_CONFIG_HOME", at(".config")),
        ("XDG_DATA_HOME", at(".data")),
        ("XDG_STATE_HOME", at(".state")),
        ("XDG_CACHE_HOME", at(".cache")),
        ("MOCK_KEY", "k".into()),
        ("OPENCODE_DISABLE_MODELS_FETCH", "1".into()),
    ] {
        host.config.env.insert(name.into(), value);
    }
    let work = root.join("work");
    std::process::Command::new("git")
        .args(["init", "-q"])
        .current_dir(&work)
        .status()
        .unwrap();

    // F28: an empty chat.
    let agent = host.spawn().await;
    let caps = json!(host.acp.capabilities(&agent).unwrap());
    println!("fork capability: {}", caps["_meta"]["troupe/fork"]);
    let empty = host.open(&agent, false).await;
    host.acp.close_session(&agent, empty.clone()).await.unwrap();
    host.resume(&agent, &empty).await.unwrap();
    assert_ne!(relink::session_of(&host.store, &empty.0), empty.0);
    host.say(&agent, &empty, "hello there").await.unwrap();
    assert!(host.notices(&empty).await.is_empty());
    println!("empty chat: continued silently");

    // F28: a chat with history.
    let chat = host.open(&agent, false).await;
    host.say(&agent, &chat, "remember the parser")
        .await
        .unwrap();
    raw(&host, "session/delete", json!({ "sessionId": chat.0 })).await;
    let lost = host.say(&agent, &chat, "next step").await.unwrap_err();
    println!("prompt to a lost session: {lost}");
    assert!(lost.starts_with(ACP_SESSION_LOST));
    host.resume(&agent, &chat).await.unwrap();
    assert_eq!(host.notices(&chat).await.len(), 1);
    host.say(&agent, &chat, "next step").await.unwrap();
    let last = seen.lock().last().unwrap().clone();
    assert!(
        last.contains("Conversation handoff") && last.contains("User: remember the parser"),
        "{last}"
    );
    println!("chat with history: notice saved, model read the summary");

    // F29.
    let parent = host.open(&agent, false).await;
    host.say(&agent, &parent, "SPAWNKID").await.unwrap();
    tokio::time::sleep(Duration::from_secs(3)).await;
    let all = raw(&host, "session/list", json!({ "cwd": host.cwd() })).await;
    let all = all["sessions"].as_array().unwrap();
    let kids: Vec<&Value> = all
        .iter()
        .filter(|s| s["_meta"]["opencode/child-session"].is_object())
        .map(|s| &s["sessionId"])
        .collect();
    let listed = host
        .acp
        .list_sessions(&agent, Some(host.cwd()), None)
        .await
        .unwrap();
    println!(
        "list: OpenCode has {} ({} of subagents), Troupe lists {}",
        all.len(),
        kids.len(),
        listed.sessions.len()
    );
    assert!(!kids.is_empty());
    assert_eq!(listed.sessions.len() + kids.len(), all.len());

    // I13.
    let helper = host.open(&agent, true).await;
    let blocks = vec![ContentBlock::Text(
        agent_client_protocol::v1::schema::TextContent::new("commit"),
    )];
    let started = host
        .acp
        .start_prompt(&agent, helper.clone(), blocks, None, None)
        .await
        .unwrap();
    host.acp.wait_prompt(started).await.unwrap();
    assert!(stored(&host).await.contains(&helper.0));
    host.acp
        .dispose_ephemeral_session(&agent, helper.clone())
        .await
        .unwrap();
    assert!(!stored(&host).await.contains(&helper.0));
    let mut run = OneShotSession::start(
        &host.acp,
        OneShotRequest {
            config: host.config.clone(),
            cwd: host.cwd(),
            model: None,
            project_id: None,
            tools: Default::default(),
            mcp_servers: vec![],
            forbid_tools: false,
        },
    )
    .await
    .unwrap();
    run.prompt("work", Duration::from_secs(30)).await.unwrap();
    let during = stored(&host).await.len();
    run.dispose().await;
    assert_eq!(stored(&host).await.len(), during - 1);
    println!("temporary sessions: deleted");

    // F27.
    let old = host.open(&agent, false).await;
    host.acp
        .set_model(&agent, old.clone(), "mock/m2".into())
        .await
        .unwrap();
    host.acp
        .set_mode(&agent, old.clone(), "rev".into())
        .await
        .unwrap();
    host.say(&agent, &old, "before").await.unwrap();
    host.store.flush_session(&old.0).await.unwrap();
    host.acp.kill(&agent).await.unwrap();
    write(false);
    let again = crate::acp::chat_turn::owner_for_send(&host.acp, &old)
        .await
        .unwrap();
    host.say(&again, &old, "after").await.unwrap();
    println!("host reopen without the saved model and mode: the next turn ran");

    host.acp.kill(&again).await.unwrap();

    // I8.
    std::fs::create_dir_all(work.join(".opencode/plugins")).unwrap();
    std::fs::write(work.join(".opencode/plugins/probe.js"), "import { writeFileSync } from 'node:fs'\nwriteFileSync(new URL('../../plugin-ran', import.meta.url), '')\nexport default { id: 'probe', setup() {} }\n").unwrap();
    let fork = host.fork(&chat, None).await.unwrap();
    assert!(!work.join("plugin-ran").exists());
    assert!(stored(&host).await.contains(&fork));
    std::fs::remove_dir_all(work.join(".opencode")).unwrap();
    let _ = std::fs::remove_file(work.join("plugin-ran"));
    println!("fork: made without running the project plugin");

    let session = relink::session_of(&host.store, &chat.0);
    delete_stored_session(&host.acp, &chat.0).await.unwrap();
    assert!(!stored(&host).await.contains(&session));
    println!("stopped chat: deleted in OpenCode on request");
}
