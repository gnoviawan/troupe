//! A stopped chat that is shown and followed is reopened here while its turn runs on the host.
//! What the host streams before the open is through must not get lost.

use client::ws::{Command, Output};
use model::acp::Event;
use model::acp::types::SessionStatus;
use serde_json::{Value, json};
use troupe_protocol::ws::{SessionSnapshotEvent, WsError, WsEvent, WsRequestType};

use crate::State;
use crate::chat_follows_tests::{CHAT, at, done, follows_since, hear, idle_chat, prompt, tail_reads, text_of, words};
use crate::chat_reopen_events::{HELD_LIMIT, HELD_S};
use crate::history_relink_tests::owner_call;
use crate::host::Host;

/// The idle chat stopped here, its agent runs on, and the open asked for the transcript.
fn reopening() -> (State, u64) {
    reopening_from(SessionStatus::Closed)
}

fn reopening_from(status: SessionStatus) -> (State, u64) {
    let mut s = idle_chat();
    let acp = &mut s.session.chat.acp;
    acp.agent_status.insert("agent-1".into(), json!("connected"));
    acp.sessions.get_mut(CHAT).expect("the chat").status = status;
    s.open_stopped_chat(CHAT);
    s.flush_chat();
    let call = last_read(&s);
    (s, call)
}

fn last_read(s: &State) -> u64 {
    *tail_reads(s).last().expect("the open reads the tail")
}

fn waiting(s: &State) -> usize {
    s.session.chat.held_events.waiting(CHAT)
}

/// The whole log up to the words at 6.
fn snapshot() -> Output {
    let log = [prompt(1, "t-1", "first ask"), words(2, "first answer"), done(3, "t-1"), prompt(4, "t-2", "second ask"), words(5, "one "), words(6, "two")];
    let events: Vec<WsEvent> = log
        .into_iter()
        .filter_map(|output| match output {
            Output::Event(event) => Some(event),
            _ => None,
        })
        .collect();
    Output::Snapshot(SessionSnapshotEvent {
        session_id: CHAT.into(),
        watermark: 6,
        head_seq: 6,
        log_epoch: "e1".into(),
        events,
        pending_permissions: None,
        pending_questions: None,
        pending_elicitations: None,
        pending_mcp_installs: None,
        comu_state: None,
    })
}

/// The app followed the chat from no known log since `from`, which the client answers with a
/// snapshot (`WsClient::subscribe`).
fn log_read_again(s: &State, from: usize) -> bool {
    follows_since(s, from) == [(None, 1)]
}

fn row(id: &str, role: &str, text: &str, seq: u64) -> Value {
    json!({ "id": id, "role": role, "blocks": [{ "type": "text", "text": text }], "streaming": false, "timestamp": 1, "seq": seq })
}

/// The transcript the host read at seq 5, in the middle of the second turn.
fn mid_turn(call: u64) -> Output {
    let tail = json!({
        "metadata": { "id": CHAT, "agentId": "agent-1", "lastSeq": 5, "logEpoch": "e1", "turnActive": true },
        "messages": [
            row("m1", "user", "first ask", 1),
            row("m2", "agent", "first answer", 2),
            row("m3", "user", "second ask", 4),
            row("m4", "agent", "one ", 5),
        ],
    });
    Output::Reply { call, result: Ok(Some(tail)) }
}

fn working(s: &State) -> bool {
    s.session.chat.acp.sessions[CHAT].active_turn
}

#[test]
fn words_that_overtake_the_transcript_of_a_reopened_chat_show_once_and_in_order() {
    let (mut s, call) = reopening();
    let since = s.session.sync.sent.len();
    hear(&mut s, words(6, "two "));
    // In one poll, before the replay window of the open ends.
    s.apply(mid_turn(call));
    s.apply(words(7, "three "));
    s.flush_chat();
    assert!(working(&s), "the open attached to the running turn");
    assert!(follows_since(&s, since).is_empty(), "the chat was followed all along");
    hear(&mut s, words(8, "four"));
    assert!(text_of(&s).ends_with("second ask\none two three four"), "{}", text_of(&s));
    hear(&mut s, done(9, "t-2"));
    assert!(!working(&s));
}

#[test]
fn a_turn_that_ends_during_the_reopen_does_not_run_forever() {
    let (mut s, call) = reopening();
    hear(&mut s, words(6, "two"));
    hear(&mut s, done(7, "t-2"));
    hear(&mut s, mid_turn(call));
    assert!(text_of(&s).ends_with("one two"), "{}", text_of(&s));
    assert!(!working(&s), "its end came before the transcript that shows it running");
}

#[test]
fn what_the_transcript_already_holds_is_not_shown_twice() {
    let (mut s, call) = reopening();
    hear(&mut s, prompt(4, "t-2", "second ask"));
    hear(&mut s, words(5, "one "));
    hear(&mut s, words(6, "two"));
    hear(&mut s, mid_turn(call));
    let text = text_of(&s);
    for words in ["second ask", "one ", "two"] {
        assert_eq!(text.matches(words).count(), 1, "{words} shows once: {text}");
    }
}

#[test]
fn a_chat_followed_anew_takes_the_waiting_words_from_the_log() {
    let (mut s, call) = reopening();
    hear(&mut s, words(6, "two"));
    let error = WsError { code: "not_found".into(), message: "session not found".into(), details: None };
    hear(&mut s, Output::SessionLost { session_id: CHAT.into(), error });
    let since = s.session.sync.sent.len();
    hear(&mut s, mid_turn(call));
    assert_eq!(follows_since(&s, since), at(3), "from before the running turn's prompt");
    hear(&mut s, words(6, "two"));
    assert_eq!(text_of(&s).matches("two").count(), 1);
}

#[test]
fn words_only_a_snapshot_brought_during_the_reopen_come_back() {
    let (mut s, call) = reopening();
    let since = s.session.sync.sent.len();
    // The words at 6 fell into a hole of the live stream.
    hear(&mut s, snapshot());
    assert!(text_of(&s).ends_with("one two"), "it does not wait: {}", text_of(&s));
    assert!(!log_read_again(&s, since), "not before the open is through");
    hear(&mut s, mid_turn(call));
    assert!(log_read_again(&s, since), "the transcript was read before the words at 6");
    hear(&mut s, snapshot());
    assert!(text_of(&s).ends_with("second ask\none two"), "{}", text_of(&s));
    assert!(working(&s));
}

#[test]
fn a_link_replaced_during_the_reopen_asks_for_the_transcript_again() {
    let (mut s, old) = reopening();
    hear(&mut s, words(6, "two"));
    s.connect(Host::quiet());
    s.flush_chat();
    let call = last_read(&s);
    assert_ne!(call, old, "nobody answers the read of the old link");
    assert_eq!(waiting(&s), 1);
    hear(&mut s, mid_turn(call));
    assert_eq!(waiting(&s), 0);
    assert!(text_of(&s).ends_with("one two"), "{}", text_of(&s));
}

#[test]
fn a_change_of_computer_ends_the_reopen() {
    let (mut s, _) = reopening();
    hear(&mut s, words(6, "two"));
    s.reset_for_host_switch();
    s.connect(Host::quiet_for("host-b", "https://b.example"));
    s.flush_chat();
    assert!(!s.session.chat.acp.history_opening(CHAT), "the chat can be opened again after the return");
    assert_eq!(waiting(&s), 0);
    assert!(tail_reads(&s).is_empty(), "host-b has no such chat");
}

/// The transcript after the first turn. `launch` says how the chat's agent is started.
fn ended_turn(call: u64, launch: Option<&str>) -> Output {
    let mut metadata = json!({ "id": CHAT, "agentId": "agent-1", "lastSeq": 3, "logEpoch": "e1", "turnActive": false });
    if let Some(config) = launch {
        metadata["agentConfigId"] = json!(config);
        metadata["cwd"] = json!("/work");
    }
    let messages = [row("m1", "user", "first ask", 1), row("m2", "agent", "first answer", 2)];
    Output::Reply { call, result: Ok(Some(json!({ "metadata": metadata, "messages": messages }))) }
}

fn asked(s: &State, wanted: WsRequestType) -> usize {
    s.session.sync.sent.iter().filter(|command| matches!(command, Command::Call { kind, .. } if *kind == wanted)).count()
}

/// The host knows no agent that owns the chat.
fn no_owner(s: &mut State) {
    let call = owner_call(s).expect("the open asks who owns the chat");
    hear(s, Output::Reply { call, result: Ok(Some(json!([]))) });
}

fn last_call(s: &State, wanted: WsRequestType) -> u64 {
    let sent = s.session.sync.sent.iter().rev().find_map(|command| match command {
        Command::Call { call, kind, .. } if *kind == wanted => Some(*call),
        _ => None,
    });
    sent.unwrap_or_else(|| panic!("no {wanted:?} sent"))
}

#[test]
fn a_chat_another_device_takes_during_the_resume_attaches_to_its_turn() {
    let (mut s, call) = reopening();
    let config = json!({ "id": "claude", "name": "Claude", "command": "claude" });
    s.session.chat.acp.agent_configs = vec![config.as_object().cloned().expect("a config")];
    hear(&mut s, ended_turn(call, Some("claude")));
    no_owner(&mut s);
    let started = json!({ "agentId": "agent-2", "capabilities": { "sessionCapabilities": { "resume": {} } }, "authMethods": [] });
    let call = last_call(&s, WsRequestType::SpawnAgent);
    hear(&mut s, Output::Reply { call, result: Ok(Some(started)) });
    let resume = last_call(&s, WsRequestType::ResumeSession);

    hear(&mut s, prompt(4, "t-2", "second ask"));
    hear(&mut s, words(5, "one "));
    let error = WsError {
        code: "session_owned_by_other".into(),
        message: "ACP_SESSION_OWNED_BY_OTHER: session is owned by live agent agent-3 with a turn in flight".into(),
        details: None,
    };
    let since = s.session.sync.sent.len();
    hear(&mut s, Output::Reply { call: resume, result: Err(error) });
    hear(&mut s, words(6, "two"));
    let mut tail = mid_turn(last_read(&s));
    if let Output::Reply { result: Ok(Some(tail)), .. } = &mut tail {
        tail["metadata"]["agentConfigId"] = json!("claude");
        tail["metadata"]["cwd"] = json!("/work");
    }
    hear(&mut s, tail);
    let owners = json!([{ "id": "agent-3", "configId": "claude", "ownsSession": [CHAT] }]);
    let call = owner_call(&s).expect("the host is asked again who owns the chat");
    hear(&mut s, Output::Reply { call, result: Ok(Some(owners)) });

    assert_eq!(s.session.chat.acp.sessions[CHAT].agent_id, "agent-3");
    assert_eq!(s.session.chat.acp.sessions[CHAT].last_error, Some(None), "no stopped card");
    assert!(working(&s));
    assert!(text_of(&s).ends_with("second ask\none two"), "{}", text_of(&s));
    assert!(follows_since(&s, since).is_empty(), "the chat was followed all along");
    hear(&mut s, done(7, "t-2"));
    assert!(!working(&s));
}

#[test]
fn a_turn_that_starts_while_the_owner_takes_the_chat_back_shows_as_running() {
    let resume = (json!({ "sessionCapabilities": { "resume": {} } }), WsRequestType::ResumeSession);
    let load = (json!({ "loadSession": true }), WsRequestType::LoadSession);
    for (capabilities, wanted) in [resume, load] {
        let (mut s, call) = reopening();
        hear(&mut s, ended_turn(call, Some("claude")));
        let owners = json!([{ "id": "agent-3", "configId": "claude", "ownsSession": [CHAT], "capabilities": capabilities }]);
        let call = owner_call(&s).expect("the open asks who owns the chat");
        hear(&mut s, Output::Reply { call, result: Ok(Some(owners)) });
        let reopen = last_call(&s, wanted);

        hear(&mut s, prompt(4, "t-2", "second ask"));
        hear(&mut s, Output::Reply { call: reopen, result: Ok(Some(json!({}))) });
        hear(&mut s, words(5, "one"));

        assert!(working(&s), "{wanted:?}");
        assert!(text_of(&s).ends_with("second ask\none"), "{wanted:?}: {}", text_of(&s));
        hear(&mut s, done(6, "t-2"));
        assert!(!working(&s), "{wanted:?}");
    }
}

/// Leaves for another computer, comes back and opens the chat again.
fn there_and_back(s: &mut State) -> u64 {
    s.reset_for_host_switch();
    s.connect(Host::quiet_for("host-b", "https://b.example"));
    s.flush_chat();
    assert!(!s.session.chat.acp.history_opening(CHAT), "the open ended with the change of computer");
    assert!(s.session.chat.acp.sessions[CHAT].replaying().is_none());
    s.reset_for_host_switch();
    s.connect(Host::quiet());
    s.open_stopped_chat(CHAT);
    s.flush_chat();
    last_read(s)
}

#[test]
fn a_change_of_computer_ends_an_open_that_waits_for_its_agent() {
    let (mut s, call) = reopening();
    let config = json!({ "id": "claude", "name": "Claude", "command": "claude" });
    s.session.chat.acp.agent_configs = vec![config.as_object().cloned().expect("a config")];
    hear(&mut s, ended_turn(call, Some("claude")));
    no_owner(&mut s);
    assert_eq!(asked(&s, WsRequestType::SpawnAgent), 1);
    assert!(s.session.chat.acp.history_opening(CHAT));
    let call = there_and_back(&mut s);
    hear(&mut s, ended_turn(call, Some("claude")));
    no_owner(&mut s);
    assert_eq!(asked(&s, WsRequestType::SpawnAgent), 1, "a new start, not the one nobody answers");
}

#[test]
fn a_change_of_computer_ends_an_open_that_waits_for_load() {
    let (mut s, call) = reopening();
    s.session.chat.acp.agents.insert("agent-1".into(), json!({ "id": "agent-1", "capabilities": { "loadSession": true } }));
    hear(&mut s, ended_turn(call, None));
    assert_eq!(asked(&s, WsRequestType::LoadSession), 1);
    assert!(s.session.chat.acp.history_opening(CHAT));
    let call = there_and_back(&mut s);
    hear(&mut s, ended_turn(call, None));
    assert_eq!(asked(&s, WsRequestType::LoadSession), 1);
}

#[test]
fn a_change_of_computer_ends_the_read_of_an_older_page() {
    let mut s = idle_chat();
    s.acp_step(Event::LoadOlderMessages(CHAT.into(), 50));
    assert!(s.session.chat.acp.loading_older(CHAT));
    s.reset_for_host_switch();
    assert!(!s.session.chat.acp.loading_older(CHAT), "the reader can scroll up again after the return");
}

#[test]
fn a_read_the_host_never_answers_does_not_hold_the_words_back() {
    let (mut s, call) = reopening_from(SessionStatus::Error);
    let now = s.now;
    hear(&mut s, words(6, "two"));
    assert_eq!(s.held_events_tick(now + HELD_S - 1.0), (false, Some(now + HELD_S)));
    assert!(!text_of(&s).contains("two"));
    assert_eq!(s.held_events_tick(now + HELD_S), (true, None));
    assert!(text_of(&s).contains("two"), "a crashed chat shows its live words again: {}", text_of(&s));
    hear(&mut s, words(7, " three"));
    assert!(text_of(&s).contains("two three"));

    // The answer comes after all, and its transcript ends at 5.
    let since = s.session.sync.sent.len();
    hear(&mut s, mid_turn(call));
    assert!(log_read_again(&s, since));
}

#[test]
fn more_words_than_the_limit_are_read_again_and_not_held() {
    let (mut s, call) = reopening();
    let last = 5 + HELD_LIMIT as u64;
    for seq in 6..last {
        hear(&mut s, words(seq, "x"));
    }
    assert_eq!(waiting(&s), HELD_LIMIT - 1);
    hear(&mut s, words(last, "x"));
    assert_eq!(waiting(&s), 0);
    hear(&mut s, words(last + 1, "x"));
    assert_eq!(waiting(&s), 0, "no new wait in the same open");
    let since = s.session.sync.sent.len();
    hear(&mut s, mid_turn(call));
    assert!(log_read_again(&s, since), "the words are not lost");
    let since = s.session.sync.sent.len();
    s.flush_chat();
    assert!(follows_since(&s, since).is_empty(), "once");
}

#[test]
fn words_of_a_sub_agent_the_transcript_already_holds_are_not_added_twice() {
    let (mut s, call) = reopening();
    let sub = |seq: u64, text: &str| {
        let mut output = words(seq, text);
        if let Output::Event(event) = &mut output {
            event.payload["parentToolCallId"] = json!("task-1");
        }
        output
    };
    hear(&mut s, sub(7, "looked "));
    hear(&mut s, sub(8, "around"));
    let mut reply = mid_turn(call);
    if let Output::Reply { result: Ok(Some(tail)), .. } = &mut reply {
        tail["metadata"]["lastSeq"] = json!(7);
        tail["toolCalls"] = json!([{
            "toolCallId": "task-1", "title": "Explore", "status": "in_progress", "seq": 6,
            "subagentMessages": [{ "seq": 7, "timestamp": 1, "text": "looked " }],
        }]);
    }
    hear(&mut s, reply);
    let call = s.session.chat.acp.tool_calls[CHAT].iter().find(|call| call["toolCallId"] == "task-1").expect("the sub-agent's call");
    let said: String = call["subagentMessages"].as_array().into_iter().flatten().filter_map(|m| m["text"].as_str()).collect();
    assert_eq!(said, "looked around");
}
