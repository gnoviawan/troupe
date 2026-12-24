//! A stopped chat that is shown and followed is reopened here while its turn runs on the host.
//! What the host streams before the open is through must not get lost.

use client::ws::Output;
use model::acp::types::SessionStatus;
use serde_json::{Value, json};
use troupe_protocol::ws::{SessionSnapshotEvent, WsError, WsEvent};

use crate::State;
use crate::chat_follows_tests::{CHAT, at, done, follows_since, hear, idle_chat, prompt, tail_reads, text_of, words};

/// The idle chat stopped here, its agent runs on, and the open asked for the transcript.
fn reopening() -> (State, u64) {
    let mut s = idle_chat();
    let acp = &mut s.session.chat.acp;
    acp.agent_status.insert("agent-1".into(), json!("connected"));
    acp.sessions.get_mut(CHAT).expect("the chat").status = SessionStatus::Closed;
    s.open_stopped_chat(CHAT);
    s.flush_chat();
    let call = *tail_reads(&s).last().expect("the open reads the tail");
    (s, call)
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
fn a_snapshot_during_the_reopen_does_not_wait_with_the_live_words() {
    let (mut s, call) = reopening();
    hear(&mut s, words(6, "two"));
    let log = [prompt(1, "t-1", "first ask"), words(2, "first answer"), done(3, "t-1"), prompt(4, "t-2", "second ask"), words(5, "one "), words(6, "two")];
    let events: Vec<WsEvent> = log
        .into_iter()
        .filter_map(|output| match output {
            Output::Event(event) => Some(event),
            _ => None,
        })
        .collect();
    hear(&mut s, Output::Snapshot(SessionSnapshotEvent {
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
    }));
    assert!(text_of(&s).ends_with("one two"), "{}", text_of(&s));
    hear(&mut s, mid_turn(call));
    assert!(text_of(&s).ends_with("one two"), "the transcript was read before the words at 6: {}", text_of(&s));
}
