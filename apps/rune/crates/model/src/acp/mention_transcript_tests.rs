use std::collections::BTreeMap;

use serde_json::{Value, json};

use super::mention_transcript::{Plan, agent_name_of, assemble, payload_records, plan, project_scoped_members};
use super::types::{ChatMessage, Object};
use super::{State, build_conversation_context};

fn obj(value: Value) -> Object {
    value.as_object().cloned().expect("object")
}

fn message(id: &str, role: &str, text: &str, seq: f64) -> ChatMessage {
    serde_json::from_value(json!({
        "id": id, "role": role, "blocks": [{ "type": "text", "text": text }],
        "streaming": false, "timestamp": seq, "seq": seq,
    }))
    .expect("message")
}

fn entry(id: &str, project: &str, from: Option<&str>, created: f64) -> Object {
    let mut e = obj(json!({ "id": id, "projectId": project, "createdAt": created }));
    if let Some(from) = from {
        e.insert("continuedFrom".into(), json!(from));
    }
    e
}

#[test]
fn members_follow_the_chain_inside_one_project() {
    let index = vec![
        entry("a", "p", None, 1.0),
        entry("b", "p", Some("a"), 2.0),
        entry("c", "p", Some("b"), 3.0),
        entry("x", "q", Some("c"), 4.0),
    ];
    assert_eq!(project_scoped_members(&index, "b"), ["a", "b", "c"]);
    assert_eq!(project_scoped_members(&index, "x"), ["x"]);
    assert_eq!(project_scoped_members(&index, "unknown"), ["unknown"]);
}

#[test]
fn a_fork_keeps_the_continuer_created_last_and_a_cycle_stays_apart() {
    let index = vec![entry("a", "p", None, 1.0), entry("b", "p", Some("a"), 2.0), entry("c", "p", Some("a"), 3.0)];
    assert_eq!(project_scoped_members(&index, "a"), ["a", "c"]);
    assert_eq!(project_scoped_members(&index, "b"), ["b"]);
    let cycle = vec![entry("a", "p", Some("b"), 1.0), entry("b", "p", Some("a"), 2.0)];
    assert_eq!(project_scoped_members(&cycle, "a"), ["a"]);
}

#[test]
fn a_loaded_chat_answers_from_the_store_and_a_cold_one_asks_for_its_tail() {
    let mut state = State::default();
    state.session_index = vec![entry("a", "p", None, 1.0)];
    assert_eq!(plan(&state, "a"), Plan::Read { members: vec!["a".into()], read: vec!["a".into()], loaded: BTreeMap::new() });
    state.messages.insert("a".into(), vec![message("m1", "user", "hi", 1.0)]);
    let Plan::Loaded(t) = plan(&state, "a") else { panic!("loaded") };
    assert_eq!(t.messages.len(), 1);
}

#[test]
fn a_switched_chat_without_its_band_reads_the_missing_member() {
    let mut state = State::default();
    state.session_index = vec![entry("a", "p", None, 1.0), entry("b", "p", Some("a"), 2.0)];
    state.messages.insert("b".into(), vec![message("m1", "user", "later", 1.0)]);
    let Plan::Read { members, read, loaded } = plan(&state, "b") else { panic!("read") };
    assert_eq!((members, read), (vec!["a".to_owned(), "b".to_owned()], vec!["a".to_owned()]));
    assert_eq!(loaded.keys().collect::<Vec<_>>(), ["b"], "the loaded member's turns are snapshotted");
    state.messages.get_mut("b").expect("b").insert(0, message("switch-splice:a:m0", "user", "first", 1.0));
    assert!(matches!(plan(&state, "b"), Plan::Loaded(_)));
}

#[test]
fn assemble_restamps_each_member_into_its_own_seq_band() {
    let mut state = State::default();
    let mut a = entry("a", "p", None, 1.0);
    a.insert("lastSeq".into(), json!(5));
    state.session_index = vec![a, entry("b", "p", Some("a"), 2.0)];
    state.messages.insert("b".into(), vec![message("m1", "user", "later", 1.0)]);
    let mut reads = BTreeMap::new();
    reads.insert("a".to_owned(), Some((vec![message("m0", "user", "first", 2.0)], Vec::new())));
    let Plan::Read { loaded, .. } = plan(&state, "b") else { panic!("read") };
    let t = assemble(&state, &["a".into(), "b".into()], &loaded, &reads).expect("transcript");
    let seqs: Vec<f64> = t.messages.iter().map(|m| m.seq.unwrap_or(-1.0)).collect();
    assert_eq!(seqs, [2.0, 6.0]);
    assert!(!t.partial);
    reads.insert("a".to_owned(), None);
    let t = assemble(&state, &["a".into(), "b".into()], &loaded, &reads).expect("partial");
    assert!(t.partial);
    assert_eq!(t.messages.len(), 1);
    assert_eq!(assemble(&State::default(), &["z".into()], &BTreeMap::new(), &BTreeMap::new()), None);
}

#[test]
fn payload_records_and_agent_name() {
    let payload = json!({ "messages": [message("m", "agent", "ok", 1.0)], "toolCalls": [{ "toolCallId": "t" }] });
    let (messages, tools) = payload_records(&payload).expect("records");
    assert_eq!((messages.len(), tools.len()), (1, 1));
    assert_eq!(payload_records(&Value::Null), None);
    let mut state = State::default();
    let mut e = entry("a", "p", None, 1.0);
    e.insert("agentConfigId".into(), json!("cfg"));
    state.session_index = vec![e];
    state.agent_configs = vec![obj(json!({ "id": "cfg", "name": "Claude Code" }))];
    assert_eq!(agent_name_of(&state, "a").as_deref(), Some("Claude Code"));
}

#[test]
fn conversation_context_names_the_chat_and_keeps_the_last_reply_whole() {
    let long = "word ".repeat(400);
    let messages = vec![message("u", "user", "Fix the build", 1.0), message("g", "agent", &long, 2.0)];
    let body = build_conversation_context("Build fix", &messages, &[], Some("Codex"));
    assert!(body.starts_with("Transcript of the Troupe chat \"Build fix\" with Codex, attached by the user as context.\n\n"));
    assert!(body.contains("User: Fix the build\nAgent: "));
    // Over the 1500-character fragment cap, but the final reply is kept whole.
    assert!(!body.contains('…'), "final reply cut: {body}");
    let empty = build_conversation_context("Empty", &[], &[], None);
    assert_eq!(empty, "Transcript of the Troupe chat \"Empty\" with an agent, attached by the user as context.\n\n(This chat has no messages yet.)");
}

#[test]
fn an_empty_live_list_is_not_the_chats_history() {
    let mut state = State::default();
    state.messages.insert("a".into(), Vec::new());
    assert_eq!(plan(&state, "a"), Plan::Read { members: vec!["a".into()], read: vec!["a".into()], loaded: BTreeMap::new() });
}

#[test]
fn a_loaded_member_that_starts_replaying_keeps_its_plan_time_turns() {
    let mut state = State::default();
    state.session_index = vec![entry("a", "p", None, 1.0), entry("b", "p", Some("a"), 2.0)];
    state.messages.insert("b".into(), vec![message("m1", "user", "later", 1.0)]);
    let Plan::Read { members, loaded, .. } = plan(&state, "b") else { panic!("read") };
    // b reopens while a's tail is read: its live list is mid-replay and empty.
    state.messages.insert("b".into(), Vec::new());
    let mut reads = BTreeMap::new();
    reads.insert("a".to_owned(), Some((vec![message("m0", "user", "first", 1.0)], Vec::new())));
    let t = assemble(&state, &members, &loaded, &reads).expect("transcript");
    assert!(!t.partial, "b's turns came from the snapshot");
    let texts: Vec<&str> = t.messages.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(texts, ["m0", "m1"]);
}
