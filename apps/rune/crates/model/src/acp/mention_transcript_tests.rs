use std::collections::BTreeMap;

use serde_json::{Value, json};

use super::mention_transcript::{Plan, Transcript, agent_name_of, assemble, payload_records, plan, project_scoped_members};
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
    *state.session_index = vec![entry("a", "p", None, 1.0)];
    assert_eq!(plan(&state, "a"), Plan::Read { members: vec!["a".into()], read: vec!["a".into()], loaded: BTreeMap::new() });
    state.messages.insert("a".into(), vec![message("m1", "user", "hi", 1.0)]);
    let Plan::Loaded(t) = plan(&state, "a") else { panic!("loaded") };
    assert_eq!(t.messages.len(), 1);
}

#[test]
fn a_switched_chat_without_its_band_reads_the_missing_member() {
    let mut state = State::default();
    *state.session_index = vec![entry("a", "p", None, 1.0), entry("b", "p", Some("a"), 2.0)];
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
    *state.session_index = vec![a, entry("b", "p", Some("a"), 2.0)];
    state.messages.insert("b".into(), vec![message("m1", "user", "later", 1.0)]);
    let mut reads = BTreeMap::new();
    reads.insert("a".to_owned(), Some((vec![message("m0", "user", "first", 2.0)], Vec::new())));
    let Plan::Read { loaded, .. } = plan(&state, "b") else { panic!("read") };
    let t = assemble(&state, &["a".into(), "b".into()], loaded.clone(), &reads).expect("transcript");
    let seqs: Vec<f64> = t.messages.iter().map(|m| m.seq.unwrap_or(-1.0)).collect();
    assert_eq!(seqs, [2.0, 6.0]);
    assert!(!t.partial);
    reads.insert("a".to_owned(), None);
    let t = assemble(&state, &["a".into(), "b".into()], loaded.clone(), &reads).expect("partial");
    assert!(t.partial);
    assert_eq!(t.messages.len(), 1);
    assert_eq!(assemble(&State::default(), &["z".into()], BTreeMap::new(), &BTreeMap::new()), None);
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
    *state.session_index = vec![e];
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
    *state.session_index = vec![entry("a", "p", None, 1.0), entry("b", "p", Some("a"), 2.0)];
    state.messages.insert("b".into(), vec![message("m1", "user", "later", 1.0)]);
    let Plan::Read { members, loaded, .. } = plan(&state, "b") else { panic!("read") };
    // b reopens while a's tail is read: its live list is mid-replay and empty.
    state.messages.insert("b".into(), Vec::new());
    let mut reads = BTreeMap::new();
    reads.insert("a".to_owned(), Some((vec![message("m0", "user", "first", 1.0)], Vec::new())));
    let t = assemble(&state, &members, loaded, &reads).expect("transcript");
    assert!(!t.partial, "b's turns came from the snapshot");
    let texts: Vec<&str> = t.messages.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(texts, ["m0", "m1"]);
}

/// `turns` turns of a long-running chat: a pasted user prompt, a big tool call, a long reply,
/// with a thought, an empty prompt and an agent-only opening mixed in. Seqs from `seq0`.
fn long_chat(turns: usize, seq0: f64) -> (Vec<ChatMessage>, Vec<Object>) {
    let (mut messages, mut tools) = (Vec::new(), Vec::new());
    let mut seq = seq0;
    let mut next = || {
        seq += 1.0;
        seq
    };
    messages.push(message("open", "agent", "Resuming where we left off.", next()));
    for turn in 0..turns {
        let prompt = if turn % 7 == 3 { String::new() } else { format!("Prompt {turn}: {}", "pasted log line\n".repeat(200)) };
        messages.push(message(&format!("u{turn}"), "user", &prompt, next()));
        if turn % 5 == 0 {
            messages.push(message(&format!("t{turn}"), "thought", "thinking hard", next()));
        }
        let mut tool = obj(json!({ "toolCallId": format!("c{turn}"), "title": "Run tests", "kind": "execute", "status": "completed",
            "rawInput": { "command": format!("cargo test {turn}") }, "rawOutput": "test output\n".repeat(2_000) }));
        tool.insert("seq".into(), json!(next()));
        tools.push(tool);
        messages.push(message(&format!("a{turn}"), "agent", &format!("Reply {turn}: {}", "explained ".repeat(300)), next()));
    }
    (messages, tools)
}

fn bytes(t: &Transcript) -> usize {
    serde_json::to_vec(&t.messages).map_or(0, |v| v.len()) + serde_json::to_vec(&t.tools).map_or(0, |v| v.len())
}

fn context(t: &Transcript) -> String {
    build_conversation_context("Long", &t.messages, &t.tools, Some("Codex"))
}

#[test]
fn a_huge_loaded_chat_is_snapshotted_only_as_far_as_its_context_reads() {
    let mut state = State::default();
    let (messages, tools) = long_chat(400, 0.0);
    let full = Transcript { messages: messages.clone(), tools: tools.clone(), partial: false };
    state.messages.insert("a".into(), messages);
    state.tool_calls.insert("a".into(), tools);
    let Plan::Loaded(snapshot) = plan(&state, "a") else { panic!("loaded") };
    // 14 whole turns (~32 KB of output each) plus a stub per earlier turn, not 400 whole turns.
    let (_, tail) = long_chat(14, 0.0);
    let bound = bytes(&Transcript { messages: Vec::new(), tools: tail, partial: false }) * 2;
    assert!(bytes(&snapshot) < bound, "snapshot {} bytes, full {} bytes", bytes(&snapshot), bytes(&full));
    assert!(bytes(&full) > 10 * bound);
    assert_eq!(context(&snapshot), context(&full), "the context reads the same");
    assert!(context(&full).contains("earlier turns omitted"), "the omitted count and the intent line are kept");
}

#[test]
fn a_normal_chat_is_snapshotted_whole_and_a_chain_assembles_as_before() {
    let mut state = State::default();
    let (messages, tools) = long_chat(6, 0.0);
    state.messages.insert("a".into(), messages.clone());
    state.tool_calls.insert("a".into(), tools.clone());
    let Plan::Loaded(snapshot) = plan(&state, "a") else { panic!("loaded") };
    let full = Transcript { messages: messages.clone(), tools: tools.clone(), partial: false };
    assert_eq!(context(&snapshot), context(&full));
    // A chat inside the budget keeps every record in place, each as far as the summary reads it.
    let ids = |list: &[ChatMessage]| list.iter().map(|m| (m.id.clone(), m.seq)).collect::<Vec<_>>();
    assert_eq!(ids(&snapshot.messages), ids(&messages));
    assert!(snapshot.messages.iter().filter(|m| m.id.starts_with('t')).all(|m| m.blocks.is_empty() && m.seq.is_some()));
    let calls = |list: &[Object]| list.iter().map(|t| (t["toolCallId"].clone(), t["seq"].clone())).collect::<Vec<_>>();
    assert_eq!(calls(&snapshot.tools), calls(&tools));
    assert!(snapshot.tools.iter().all(|t| t.get("rawOutput").is_none()), "a tool's output is never read");

    // A chain whose loaded member is long: the assembled context is the one the full turns give.
    let mut state = State::default();
    *state.session_index = vec![entry("a", "p", None, 1.0), entry("b", "p", Some("a"), 2.0)];
    let (messages, tools) = long_chat(60, 0.0);
    state.messages.insert("b".into(), messages.clone());
    state.tool_calls.insert("b".into(), tools.clone());
    let Plan::Read { members, loaded, .. } = plan(&state, "b") else { panic!("read") };
    let mut reads = BTreeMap::new();
    reads.insert("a".to_owned(), Some(long_chat(3, 0.0)));
    let full = BTreeMap::from([("b".to_owned(), Transcript { messages, tools, partial: false })]);
    let before = assemble(&state, &members, full, &reads).expect("full");
    let after = assemble(&state, &members, loaded, &reads).expect("snapshot");
    assert!(bytes(&after) < bytes(&before) / 2);
    assert_eq!(context(&after), context(&before));
}

#[test]
fn bare_empty_prompts_count_as_no_turn_and_skipped_records_keep_only_their_place() {
    let (mut messages, tools) = long_chat(40, 0.0);
    let mut seq = 10_000.0;
    // A run of bare prompts (no text, no reply) between the old turns and the last three.
    for i in 0..20 {
        seq += 1.0;
        messages.push(message(&format!("e{i}"), "user", "", seq));
    }
    for turn in 0..3 {
        seq += 1.0;
        messages.push(message(&format!("lu{turn}"), "user", &format!("Late prompt {turn}"), seq));
        seq += 1.0;
        messages.push(message(&format!("lt{turn}"), "thought", &"pondering ".repeat(5_000), seq));
        seq += 1.0;
        messages.push(message(&format!("la{turn}"), "agent", &format!("Late reply {turn}"), seq));
    }
    seq += 1.0;
    let mut streaming = message("ls", "agent", &"partial ".repeat(5_000), seq);
    streaming.streaming = true;
    messages.push(streaming);
    let full = Transcript { messages: messages.clone(), tools: tools.clone(), partial: false };
    let mut state = State::default();
    state.messages.insert("a".into(), messages);
    state.tool_calls.insert("a".into(), tools);
    let Plan::Loaded(snapshot) = plan(&state, "a") else { panic!("loaded") };
    assert_eq!(context(&snapshot), context(&full), "the turns the context shows are kept whole");
    let skipped: usize = snapshot.messages.iter().filter(|m| m.id.starts_with("lt") || m.id == "ls").map(|m| m.blocks.len()).sum();
    assert_eq!(skipped, 0, "thoughts and the streaming reply keep only their place");
}

#[test]
fn a_recent_turn_with_a_huge_output_and_reply_is_snapshotted_within_a_bound() {
    let (mut messages, mut tools) = long_chat(3, 0.0);
    let mut seq = 1_000.0;
    let mut next = || {
        seq += 1.0;
        seq
    };
    messages.push(message("hu", "user", &format!("Look at this\n{}", "pasted line ".repeat(300_000)), next()));
    let mut big = obj(json!({ "toolCallId": "big", "title": "Run build", "kind": "execute", "status": "completed",
        "rawInput": { "command": format!("make {}", "-j ".repeat(2_000)) }, "rawOutput": "build log line\n".repeat(300_000),
        "content": [{ "type": "content", "content": { "type": "text", "text": "x".repeat(1_000_000) } }] }));
    big.insert("seq".into(), json!(next()));
    tools.push(big);
    // A plan-looking title, a surrogate pair at the cut and a trailing space at the cut.
    let mut fetch = obj(json!({ "toolCallId": "f", "kind": "fetch", "rawInput": { "url": "https://example.test/plan" } }));
    fetch.insert("seq".into(), json!(next()));
    tools.push(fetch);
    let mut near = "a".repeat(1_499);
    near.push_str("😀 tail");
    messages.push(message("hn", "user", &near, next()));
    messages.push(message("hs", "agent", &format!("{} {}", "b".repeat(12_002), "c".repeat(10)), next()));
    messages.push(message("hr", "agent", &"long reply ".repeat(300_000), next()));
    let full = Transcript { messages: messages.clone(), tools: tools.clone(), partial: false };
    let mut state = State::default();
    state.messages.insert("a".into(), messages);
    state.tool_calls.insert("a".into(), tools);
    let Plan::Loaded(snapshot) = plan(&state, "a") else { panic!("loaded") };
    assert!(bytes(&full) > 10_000_000);
    assert!(bytes(&snapshot) < 120_000, "snapshot {} bytes, full {} bytes", bytes(&snapshot), bytes(&full));
    assert_eq!(context(&snapshot), context(&full), "the context reads the same");
    assert!(context(&full).contains("Fetched https://example.test/plan"));
}
