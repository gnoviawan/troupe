#![allow(clippy::unwrap_used, clippy::expect_used)]
//! When a talk is long, by what the AI tells and by what the person wrote.

use std::sync::Arc;

use serde_json::json;

use super::*;
use crate::acp::events::{EVENT_SESSION_INFO_UPDATE, EVENT_TOOL_CALL, EVENT_USAGE_UPDATE};
use crate::acp::session_persistence::{
    PersistedEventRecord, SessionRegistration, SESSION_SCHEMA_VERSION,
};

const CHAT: &str = "chat";

fn in_use(used: u64, size: u64) -> Value {
    json!({ "used": used, "size": size })
}

/// Whether each of `payloads` can change which talks are long.
fn hears(talks: &LongTalks, type_: &'static str, payloads: &[Value]) -> Vec<bool> {
    let event = |payload: &Value| AcpEvent {
        sid: Some(CHAT.to_string()),
        type_,
        payload: payload.clone(),
    };
    let payloads = payloads.iter();
    payloads
        .map(|payload| talks.hears(CHAT, &event(payload), || true))
        .collect()
}

#[test]
fn half_of_what_the_ai_can_hold_is_long_and_it_is_said_once() {
    let talks = LongTalks::default();
    let told = [
        in_use(0, 0),
        in_use(49, 100),
        in_use(50, 100),
        in_use(90, 100),
    ];
    let long = hears(&talks, EVENT_USAGE_UPDATE, &told);
    assert_eq!(
        long,
        [false, true, true, false],
        "it says how much, then half"
    );
    // It does not get short again by itself.
    hears(&talks, EVENT_USAGE_UPDATE, &[in_use(5, 100)]);
    assert!(talks.size(CHAT).is_long());
    assert!(!talks.size("another").is_long());
}

#[test]
fn a_talk_that_the_ai_cut_down_once_is_long() {
    let compaction = |status: &str| json!({ "compaction": { "status": status } });
    let talks = LongTalks::default();
    let told = [
        json!({ "title": "Lamps" }),
        compaction("started"),
        compaction("failed"),
        compaction("completed"),
    ];
    let long = hears(&talks, EVENT_SESSION_INFO_UPDATE, &told);
    assert_eq!(long, [false, false, false, true]);

    let talks = LongTalks::default();
    let call = |title: &str| json!({ "toolCall": { "kind": "think", "title": title } });
    let told = [call("Look around"), call("Compact conversation")];
    assert_eq!(hears(&talks, EVENT_TOOL_CALL, &told), [false, true]);
}

#[test]
fn a_chat_of_nobody_on_the_crew_is_not_followed() {
    let talks = LongTalks::default();
    let event = AcpEvent {
        sid: Some(CHAT.to_string()),
        type_: EVENT_USAGE_UPDATE,
        payload: in_use(90, 100),
    };
    assert!(!talks.hears(CHAT, &event, || false));
    assert!(talks.chats.lock().is_empty());
}

/// The chat `CHAT` with these records in its log.
async fn saved(records: &[(&str, Value)]) -> (Arc<SessionPersistence>, tempfile::TempDir) {
    let root = tempfile::tempdir().unwrap();
    let saved = SessionPersistence::open(root.path().join("store"));
    let saved = saved.await.unwrap();
    let chat = SessionRegistration {
        session_id: CHAT.to_string(),
        cwd: root.path().to_path_buf(),
        ..Default::default()
    };
    saved.register_session(chat).await.unwrap();
    for (seq, (type_, payload)) in (1..).zip(records) {
        let record = PersistedEventRecord {
            schema_version: SESSION_SCHEMA_VERSION,
            session_id: CHAT.to_string(),
            seq,
            type_: (*type_).to_string(),
            recorded_at: 1_000 + seq,
            payload: payload.clone(),
        };
        saved.enqueue_event(record).unwrap();
    }
    saved.flush_session(CHAT).await.unwrap();
    (saved, root)
}

fn wrote(more: Value) -> (&'static str, Value) {
    let mut prompt = json!({ "content": [{ "type": "text", "text": "Hello" }] });
    let more = more.as_object().unwrap().clone();
    prompt.as_object_mut().unwrap().extend(more);
    ("user_prompt", prompt)
}

/// A host that starts knows nothing any more, and the log has it.
#[tokio::test]
async fn a_host_that_starts_reads_it_from_the_log() {
    let (long, _dir) = saved(&[wrote(json!({})), ("usage_update", in_use(60, 100))]).await;
    let talks = LongTalks::default();
    assert!(talks.read(&long, CHAT));
    assert!(!talks.read(&long, CHAT), "said already");
    assert!(!talks.read(&long, "nowhere"));
}

#[tokio::test]
async fn sixty_messages_are_long_where_the_ai_does_not_say_how_much_it_has_in_use() {
    let mut records: Vec<_> = (1..MESSAGES).map(|_| wrote(json!({}))).collect();
    // The host's, a teammate's and its own ideas are nothing the person wrote.
    records.push(wrote(
        json!({ "origin": { "kind": "group", "id": "launch" } }),
    ));
    records.push(wrote(json!({ "turnId": "idea-1-self" })));
    let (short, _dir) = saved(&records).await;
    assert!(!LongTalks::default().read(&short, CHAT));

    records.push(wrote(json!({ "turnId": "typed" })));
    let (long, _dir) = saved(&records).await;
    assert!(LongTalks::default().read(&long, CHAT));

    records.insert(0, ("usage_update", in_use(10, 100)));
    let (told, _dir) = saved(&records).await;
    let talks = LongTalks::default();
    talks.read(&told, CHAT);
    assert!(talks.size(CHAT).is_told);
    assert!(!talks.size(CHAT).is_long(), "the AI knows better");
}

/// Some AIs say it only after many messages. Clients hear that too.
#[tokio::test]
async fn a_talk_is_not_long_any_more_once_the_ai_says_how_much_it_has_in_use() {
    let records: Vec<_> = (0..MESSAGES).map(|_| wrote(json!({}))).collect();
    let (long, _dir) = saved(&records).await;
    let talks = LongTalks::default();
    assert!(talks.read(&long, CHAT));
    assert!(talks.size(CHAT).is_long());
    let told = [in_use(10, 100), in_use(11, 100)];
    assert_eq!(hears(&talks, EVENT_USAGE_UPDATE, &told), [true, false]);
    assert!(!talks.size(CHAT).is_long());
}
