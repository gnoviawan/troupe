#![allow(clippy::unwrap_used, clippy::expect_used)]
//! `get_chat_mcp_servers` and `set_chat_mcp_servers`: a set list reads back,
//! bounds and unknown chats get stable codes.

use std::path::PathBuf;

use crate::acp::session_persistence::{SessionPersistence, SessionRegistration};

use super::*;

const CHAT: &str = "chat-mcp-ws";

fn temp_dir(label: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!(
        "termul-ws-chat-mcp-{label}-{}-{}",
        std::process::id(),
        crate::acp::session_persistence::now_millis()
    ));
    std::fs::create_dir_all(&path).unwrap();
    path
}

async fn host(root: &std::path::Path) -> (Arc<AcpManager>, Arc<SessionPersistence>) {
    let persistence = SessionPersistence::open(root.join("store")).await.unwrap();
    let cwd = root.join("cwd");
    std::fs::create_dir_all(&cwd).unwrap();
    persistence
        .register_session(SessionRegistration {
            session_id: CHAT.to_string(),
            stable_agent_namespace: Some("config:one".to_string()),
            cwd,
            ..Default::default()
        })
        .await
        .unwrap();
    let acp = Arc::new(AcpManager::with_persistence(
        vec![],
        Arc::clone(&persistence),
    ));
    (acp, persistence)
}

fn code(reply: &WsReply) -> String {
    reply.err.as_ref().expect("refused").code.clone()
}

#[tokio::test]
async fn a_set_list_reads_back() {
    let root = temp_dir("roundtrip");
    let (acp, persistence) = host(&root).await;

    let empty = handle_get_chat_mcp_servers("r1".into(), &json!({ "sessionId": CHAT }), &acp);
    assert_eq!(
        empty.payload,
        Some(json!({ "sessionId": CHAT, "serverIds": null, "maxServers": 64 }))
    );

    let set = handle_set_chat_mcp_servers(
        "r2".into(),
        &json!({ "sessionId": CHAT, "serverIds": ["gh", " lin ", "gh"] }),
        &acp,
    )
    .await;
    assert!(set.ok, "{:?}", set.err.as_ref().map(|e| &e.message));
    let read = handle_get_chat_mcp_servers("r3".into(), &json!({ "sessionId": CHAT }), &acp);
    assert_eq!(
        read.payload.as_ref().unwrap()["serverIds"],
        json!(["gh", "lin"])
    );
    assert_eq!(set.payload, read.payload);

    let cleared = handle_set_chat_mcp_servers(
        "r4".into(),
        &json!({ "sessionId": CHAT, "serverIds": null }),
        &acp,
    )
    .await;
    assert_eq!(cleared.payload.unwrap()["serverIds"], Value::Null);

    persistence.shutdown().await.unwrap();
    let _ = std::fs::remove_dir_all(&root);
}

#[tokio::test]
async fn refusals_have_stable_codes() {
    let root = temp_dir("refusals");
    let (acp, persistence) = host(&root).await;

    let too_many: Vec<String> = (0..65).map(|n| format!("s{n}")).collect();
    let reply = handle_set_chat_mcp_servers(
        "r1".into(),
        &json!({ "sessionId": CHAT, "serverIds": too_many }),
        &acp,
    )
    .await;
    assert_eq!(code(&reply), "VALIDATION_ERROR");

    let long = "x".repeat(201);
    let reply = handle_set_chat_mcp_servers(
        "r2".into(),
        &json!({ "sessionId": CHAT, "serverIds": [long] }),
        &acp,
    )
    .await;
    assert_eq!(code(&reply), "VALIDATION_ERROR");

    let reply = handle_set_chat_mcp_servers(
        "r3".into(),
        &json!({ "sessionId": CHAT, "serverIds": "gh" }),
        &acp,
    )
    .await;
    assert_eq!(code(&reply), "VALIDATION_ERROR");

    let reply = handle_get_chat_mcp_servers("r4".into(), &json!({ "session": CHAT }), &acp);
    assert_eq!(code(&reply), "VALIDATION_ERROR");

    persistence.shutdown().await.unwrap();
    let _ = std::fs::remove_dir_all(&root);
}

#[tokio::test]
async fn an_omitted_list_is_refused_and_null_or_empty_are_kept_apart() {
    let root = temp_dir("presence");
    let (acp, persistence) = host(&root).await;
    // `None` sends no `serverIds` field at all.
    let set = |ids: Option<Value>| {
        let acp = Arc::clone(&acp);
        async move {
            let mut payload = json!({ "sessionId": CHAT });
            if let Some(ids) = ids {
                payload["serverIds"] = ids;
            }
            handle_set_chat_mcp_servers("r".into(), &payload, &acp).await
        }
    };
    let saved = || {
        handle_get_chat_mcp_servers("g".into(), &json!({ "sessionId": CHAT }), &acp)
            .payload
            .unwrap()["serverIds"]
            .clone()
    };

    assert!(set(Some(json!(["gh"]))).await.ok);
    let omitted = set(None).await;
    assert_eq!(code(&omitted), "VALIDATION_ERROR");
    assert_eq!(
        saved(),
        json!(["gh"]),
        "an omitted list keeps the saved one"
    );

    assert!(set(Some(json!([]))).await.ok);
    assert_eq!(saved(), json!([]), "an empty list is a choice of none");

    assert!(set(Some(Value::Null)).await.ok);
    assert_eq!(saved(), Value::Null, "null forgets the list");

    persistence.shutdown().await.unwrap();
    let _ = std::fs::remove_dir_all(&root);
}

#[tokio::test]
async fn unknown_chats_are_not_found() {
    let root = temp_dir("unknown");
    let (acp, persistence) = host(&root).await;
    assert_eq!(code(&reply), "VALIDATION_ERROR");

    let reply = handle_get_chat_mcp_servers("r5".into(), &json!({ "sessionId": "gone" }), &acp);
    assert_eq!(code(&reply), "not_found");
    let reply = handle_set_chat_mcp_servers(
        "r6".into(),
        &json!({ "sessionId": "gone", "serverIds": [] }),
        &acp,
    )
    .await;
    assert_eq!(code(&reply), "not_found");

    persistence.shutdown().await.unwrap();
    let _ = std::fs::remove_dir_all(&root);
}

#[tokio::test]
async fn a_host_without_history_is_unsupported() {
    let acp = Arc::new(AcpManager::new(vec![]));
    let reply = handle_get_chat_mcp_servers("r1".into(), &json!({ "sessionId": CHAT }), &acp);
    assert_eq!(code(&reply), "unsupported");
}
