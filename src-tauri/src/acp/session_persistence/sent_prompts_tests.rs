#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use serde_json::{json, Value};

use super::*;
use crate::acp::session_persistence::{SessionRegistration, SESSION_SCHEMA_VERSION};

/// A chat with these records, in which the disk has all of it.
async fn chat(events: &[(&str, Value)]) -> (Arc<SessionPersistence>, tempfile::TempDir) {
    let root = tempfile::tempdir().unwrap();
    let cwd = root.path().join("cwd");
    std::fs::create_dir_all(&cwd).unwrap();
    let saved = SessionPersistence::open(root.path().join("store"))
        .await
        .unwrap();
    let registration = SessionRegistration {
        session_id: "chat".to_string(),
        stable_agent_namespace: Some("config:one".to_string()),
        runtime_agent_id: Some("runtime-1".to_string()),
        cwd,
        ..Default::default()
    };
    saved.register_session(registration).await.unwrap();
    for (seq, (type_, payload)) in (1..).zip(events) {
        let event = PersistedEventRecord {
            schema_version: SESSION_SCHEMA_VERSION,
            session_id: "chat".to_string(),
            seq,
            type_: (*type_).to_string(),
            recorded_at: 1_000 + seq,
            payload: payload.clone(),
        };
        saved.enqueue_event(event).unwrap();
    }
    saved.flush_session("chat").await.unwrap();
    (saved, root)
}

fn words(text: &str) -> Value {
    json!([{ "type": "text", "text": text }])
}

#[tokio::test]
async fn only_what_was_sent_to_the_agent_comes_out() {
    // An answer that talks about a prompt is none.
    let said = r#"It is {"type":"user_prompt"}"#;
    let (saved, _root) = chat(&[
        ("user_prompt", json!({ "content": words("first") })),
        (
            "message_chunk",
            json!({ "role": "agent", "content": { "type": "text", "text": said } }),
        ),
        ("user_steer", json!({ "content": words("more") })),
    ])
    .await;
    let (prompts, bytes) = saved.sent_prompts("chat", u64::MAX).unwrap();
    let texts: Vec<&Value> = prompts
        .iter()
        .map(|prompt| &prompt.payload["content"][0]["text"])
        .collect();
    assert_eq!(texts, ["first", "more"]);
    assert_eq!(prompts[1].recorded_at, 1_003);
    assert!(bytes > 0);
    assert!(saved.sent_prompts("nowhere", u64::MAX).is_err());
}

#[tokio::test]
async fn a_long_log_is_read_at_its_end_alone() {
    let long = "beans ".repeat(200);
    let events: Vec<(&str, Value)> = (0..20)
        .map(|at| {
            let text = format!("{at} {long}");
            ("user_prompt", json!({ "content": words(&text) }))
        })
        .collect();
    let (saved, _root) = chat(&events).await;
    let (all, _) = saved.sent_prompts("chat", u64::MAX).unwrap();
    assert_eq!(all.len(), 20);
    let most = 5_000;
    let (some, bytes) = saved.sent_prompts("chat", most).unwrap();
    assert!(bytes <= most);
    // One line has some 1,400 bytes, and the first is cut.
    assert!((2..=4).contains(&some.len()), "{}", some.len());
    assert_eq!(some.last(), all.last());
}
