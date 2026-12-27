//! The end of a chat, and its older pages, against the whole chat (#3012, from #675, #733 and #3647):
//! whatever the log holds, opening a chat at its end and scrolling up shows the messages of the
//! full read.

use std::sync::Arc;

use proptest::prelude::*;
use proptest::test_runner::TestCaseError;
use serde_json::{json, Value};

use super::*;
use crate::acp::session_payload::{MaterializedChatMessage, MaterializedSessionPayload};

const SESSION: &str = "tail-props";

/// A stretch of a chat's log.
#[derive(Clone, Debug)]
enum Part {
    Prompt,
    /// A message sent into the running turn.
    Steer,
    /// Chunks of one role: `None` is an empty text, which opens no bubble, and 0 is content without
    /// a type.
    Chunks {
        thought: bool,
        texts: Vec<Option<u8>>,
    },
    Tool {
        updates: usize,
    },
    /// A subagent's text, which isn't part of the main reply.
    Subagent(usize),
    /// The end of a turn: of the newest one, or of another.
    Complete {
        reason: &'static str,
        newest: bool,
    },
    Switch,
    /// Records that say nothing about messages.
    Meta(usize),
}

fn part() -> impl Strategy<Value = Part> {
    let texts = prop::collection::vec(prop::option::weighted(0.9, 0..9u8), 1..14);
    prop_oneof![
            3 => Just(Part::Prompt),
            1 => Just(Part::Steer),
            6 => (prop::bool::weighted(0.3), texts)
                .prop_map(|(thought, texts)| Part::Chunks { thought, texts }),
            2 => (0..4usize).prop_map(|updates| Part::Tool { updates }),
            1 => (1..6usize).prop_map(Part::Subagent),
    2 => (prop::sample::select(vec!["end_turn", "interrupted", "error"]), prop::bool::weighted(0.8))
                .prop_map(|(reason, newest)| Part::Complete { reason, newest }),
            1 => Just(Part::Switch),
            1 => (1..8usize).prop_map(Part::Meta),
        ]
}

/// The part's records, by type and payload. `prompt` is the newest prompt so far.
fn records(part: &Part, at: usize, prompt: Option<usize>) -> Vec<(&'static str, Value)> {
    let text = |text: String| json!([{ "type": "text", "text": text }]);
    match part {
        Part::Prompt => {
            let content = text(format!("prompt {at}"));
            vec![(
                "user_prompt",
                json!({ "turnId": format!("t{at}"), "content": content }),
            )]
        }
        Part::Steer => {
            let content = text(format!("steer {at}"));
            vec![(
                "user_steer",
                json!({ "steerId": format!("s{at}"), "content": content }),
            )]
        }
        Part::Chunks { thought, texts } => {
            let role = if *thought { "thought" } else { "agent" };
            let chunk = |text: &Option<u8>| {
                let content = match text {
                    None => json!({ "type": "text", "text": "" }),
                    Some(0) => json!({}),
                    Some(text) => json!({ "type": "text", "text": format!("{text} ") }),
                };
                ("message_chunk", json!({ "role": role, "content": content }))
            };
            texts.iter().map(chunk).collect()
        }
        Part::Tool { updates } => {
            let id = format!("tool-{at}");
            let call =
                json!({ "toolCallId": id, "kind": "read", "status": "pending", "title": "T" });
            let update = json!({ "update": { "toolCallId": id, "status": "completed" } });
            let mut out = vec![("tool_call", json!({ "toolCall": call }))];
            out.extend((0..*updates).map(|_| ("tool_call_update", update.clone())));
            out
        }
        Part::Subagent(chunks) => {
            let content = json!({ "type": "text", "text": "sub" });
            let chunk = json!({ "role": "agent", "parentToolCallId": "tool", "content": content });
            vec![("message_chunk", chunk); *chunks]
        }
        Part::Complete { reason, newest } => {
            let turn = if *newest {
                prompt.map(|at| format!("t{at}"))
            } else {
                None
            };
            let turn = turn.unwrap_or_else(|| "another".to_owned());
            let error = json!({ "message": "boom" });
            let end = json!({ "turnId": turn, "stopReason": reason, "error": error });
            vec![("prompt_complete", end)]
        }
        Part::Switch => {
            let to = format!("next-{at}");
            let switch = json!({ "fromConfigId": "a", "toConfigId": "b", "newSessionId": to, "summaryText": "s" });
            vec![("agent_switch", switch)]
        }
        Part::Meta(count) => vec![("usage_update", json!({ "used": 1, "size": 2 })); *count],
    }
}

async fn store(root: &Path) -> Arc<SessionPersistence> {
    let cwd = root.join("work");
    fs::create_dir_all(&cwd).expect("a folder");
    let store = SessionPersistence::open(root.join("store"))
        .await
        .expect("a store");
    let session = SessionRegistration {
        session_id: SESSION.to_owned(),
        stable_agent_namespace: Some("config:one".to_owned()),
        runtime_agent_id: Some("agent-1".to_owned()),
        cwd,
        ..Default::default()
    };
    store.register_session(session).await.expect("a session");
    store
}

/// What a chat shows of a message.
fn shown(message: &MaterializedChatMessage) -> (u64, String, &'static str, Vec<Value>) {
    (
        message.seq,
        message.id.clone(),
        message.role,
        message.blocks.clone(),
    )
}

async fn check(
    store: &Arc<SessionPersistence>,
    parts: &[Part],
    limit: usize,
    page: usize,
) -> std::result::Result<(), TestCaseError> {
    let mut prompt = None;
    let mut log = Vec::new();
    for (at, part) in parts.iter().enumerate() {
        if matches!(part, Part::Prompt) {
            prompt = Some(at);
        }
        log.extend(records(part, at, prompt));
    }
    for (seq, (type_, mut payload)) in (1..).zip(log) {
        payload["sessionId"] = json!(SESSION);
        let record = PersistedEventRecord {
            schema_version: SESSION_SCHEMA_VERSION,
            session_id: SESSION.to_owned(),
            seq,
            type_: type_.to_owned(),
            recorded_at: seq,
            payload,
        };
        store.enqueue_event(record).expect("a record");
    }
    let full = store
        .session_payload_async(SESSION)
        .await
        .expect("the chat");
    let turn = |payload: &MaterializedSessionPayload| {
        let metadata = &payload.metadata;
        let failed = metadata
            .last_turn_error
            .as_ref()
            .map(|error| error.stop_reason.clone());
        (metadata.turn_active, failed)
    };
    let full_turn = turn(&full);
    let full: Vec<_> = full.messages.iter().map(shown).collect();

    let from = full.len().saturating_sub(limit);
    let tail = store
        .session_payload_tail_async(SESSION, limit)
        .await
        .expect("its end");
    prop_assert_eq!(
        turn(&tail),
        full_turn.clone(),
        "the turn, for {} messages",
        limit
    );
    let tail: Vec<_> = tail.messages.iter().map(shown).collect();
    prop_assert_eq!(&tail, &full[from..], "the last {} messages", limit);
    let old = store
        .session_payload_tail_legacy_async(SESSION, limit)
        .await
        .expect("its end");
    prop_assert_eq!(turn(&old), full_turn, "the turn, by the old read");
    let old: Vec<_> = old.messages.iter().map(shown).collect();
    prop_assert_eq!(
        &old,
        &full[from..],
        "the last {} messages, by the old read",
        limit
    );

    // Scroll up from the oldest message shown, as a client does.
    let mut have = tail;
    for _ in 0..=full.len() {
        let Some(anchor) = have.first().map(|message| message.0) else {
            break;
        };
        let older = store
            .session_payload_before_async(SESSION, anchor, page)
            .await;
        let older = older.expect("an older page");
        // The page's own copy of the anchor ends at its first record.
        let mut messages: Vec<_> = older.messages.iter().map(shown).collect();
        prop_assert_eq!(
            messages.pop().map(|message| message.0),
            Some(anchor),
            "it has the anchor"
        );
        prop_assert!(
            older.exhausted == Some(true) || !messages.is_empty(),
            "nothing older"
        );
        messages.extend(have);
        have = messages;
        prop_assert_eq!(
            &have,
            &full[full.len() - have.len().min(full.len())..],
            "from {}",
            anchor
        );
        if older.exhausted == Some(true) {
            prop_assert_eq!(have.len(), full.len(), "the first message is on screen");
            return Ok(());
        }
    }
    prop_assert!(
        full.is_empty() || limit == 0,
        "it never reached the first message"
    );
    Ok(())
}

fn check_chat(parts: &[Part], limit: usize, page: usize) -> std::result::Result<(), TestCaseError> {
    let runtime = tokio::runtime::Runtime::new().expect("a runtime");
    let root = tempfile::tempdir().expect("a folder");
    let store = runtime.block_on(store(root.path()));
    let checked = runtime.block_on(check(&store, parts, limit, page));
    runtime.block_on(store.shutdown()).expect("it closes");
    checked
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 256, ..ProptestConfig::default() })]

    #[test]
    fn the_end_of_a_chat_and_its_pages_are_the_whole_chat(
        parts in prop::collection::vec(part(), 1..40),
        limit in 1..12usize,
        page in 1..8usize,
    ) {
        check_chat(&parts, limit, page)?;
    }
}

fn reply(chunks: usize) -> Part {
    Part::Chunks {
        thought: false,
        texts: vec![Some(1); chunks],
    }
}

/// One message is asked for, so the last four lines of the log are read: the end of a reply whose
/// tool call is further back (#3647).
#[test]
fn a_long_reply_after_a_tool_call_is_whole() {
    check_chat(&[Part::Prompt, Part::Tool { updates: 0 }, reply(9)], 1, 1).expect("the same chat");
}

/// Two messages are asked for, so the last seven lines are read. They start at the marker a server
/// left when it stopped during the reply (#3647).
#[test]
fn a_reply_that_goes_on_after_a_restart_is_whole() {
    let interrupted = Part::Complete {
        reason: "interrupted",
        newest: true,
    };
    let parts = [Part::Prompt, reply(3), interrupted, reply(5), Part::Prompt];
    check_chat(&parts, 2, 1).expect("the same chat");
}

/// The end of another turn doesn't end the one that runs. The last four lines hold more messages
/// than asked for, so only the turn is a reason to read further.
#[test]
fn a_turn_that_runs_is_not_called_ended() {
    let tool = || Part::Tool { updates: 0 };
    let other = Part::Complete {
        reason: "end_turn",
        newest: false,
    };
    let parts = [
        Part::Prompt,
        reply(3),
        tool(),
        reply(1),
        tool(),
        reply(1),
        other,
    ];
    check_chat(&parts, 1, 1).expect("the same chat");
}
