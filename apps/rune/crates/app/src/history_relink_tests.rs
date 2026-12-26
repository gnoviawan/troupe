//! A chat opens although the link is replaced while its open waits on the host: each read the
//! old link took is asked again, the transcript shows as soon as it is in, and the chat is
//! followed once.

use client::ws::{Command, Output};
use model::acp::Effect;
use model::acp::window::HISTORY_TAIL_MESSAGES;
use rune::Runtime;
use serde_json::{Value, json};
use troupe_protocol::ws::{WsError, WsEvent, WsEventType, WsRequestType};

use crate::State;
use crate::chat_restore_tests::{read_of, reads, row, set, stopped_chat};
use crate::host::Host;
use crate::sync::Pending;

/// `chat-1` asked for its history and not answered yet, on a link that can be replaced.
fn opening() -> Runtime<State> {
    let mut rt = stopped_chat();
    set(&mut rt, |s| {
        s.session.chat.loaded.remove("chat-1");
        s.send(Command::Unsubscribe { session_id: "chat-1".into() });
        s.open_chat("chat-1");
    });
    rt.state.session.host = Some(Host::quiet());
    rt
}

fn answer(s: &mut State, call: u64, result: Result<Option<Value>, WsError>) {
    s.apply(Output::Reply { call, result });
    s.flush_chat();
}

fn relink(s: &mut State) {
    s.connect(Host::quiet());
    s.flush_chat();
}

/// The cursors `chat-1` was subscribed with since `from` commands were sent.
fn follows(s: &State, from: usize) -> Vec<(Option<String>, u64)> {
    s.session.sync.sent[from..]
        .iter()
        .filter_map(|c| match c {
            Command::Subscribe { session_id, cursor } if session_id == "chat-1" => Some((cursor.log_epoch.clone(), cursor.last_seq)),
            _ => None,
        })
        .collect()
}

fn tail_call(s: &State) -> u64 {
    read_of(s, "chat-1").expect("the open reads the tail")
}

fn whole_call(s: &State, session: &str) -> u64 {
    let read = reads(s, WsRequestType::GetSessionPayload).into_iter().rev().find(|(_, id)| id == session);
    read.expect("the open reads the whole transcript").0
}

pub(crate) fn owner_call(s: &State) -> Option<u64> {
    let mut asked = s.session.sync.pending.iter().filter_map(|(call, pending)| match pending {
        Pending::Agent(effect) if matches!(&**effect, Effect::ListHostAgents { .. }) => Some(*call),
        _ => None,
    });
    let first = asked.next();
    assert!(asked.next().is_none(), "the owner is asked for once at a time");
    first
}

/// The history of a chat whose turn still runs under an agent this client does not know.
fn live_history(continued_from: Option<&str>) -> Value {
    let mut metadata = json!({ "id": "chat-1", "agentId": "agent-1", "agentConfigId": "claude", "cwd": "/work",
        "projectId": "p-a", "lastSeq": 9, "logEpoch": "epoch-1", "turnActive": true });
    if let Some(source) = continued_from {
        metadata["continuedFrom"] = json!(source);
    }
    json!({ "metadata": metadata, "messages": [row("m1", "user", 5), row("m2", "agent", 9)] })
}

fn ended_history() -> Value {
    json!({
        "metadata": { "id": "chat-1", "agentId": "agent-1", "lastSeq": 7, "logEpoch": "epoch-1", "turnActive": false },
        "messages": [row("m1", "user", 6), row("m2", "agent", 7)],
    })
}

/// A tail cut out of a longer chat: a full page of messages, so older ones can be before `m1`.
fn cut_history() -> Value {
    let rest = (2..=HISTORY_TAIL_MESSAGES as u64).map(|n| row(&format!("m{n}"), "agent", n + 5));
    let rows: Vec<Value> = std::iter::once(row("m1", "user", 6)).chain(rest).collect();
    json!({
        "metadata": { "id": "chat-1", "agentId": "agent-1", "lastSeq": CUT_LAST_SEQ, "logEpoch": "epoch-1", "turnActive": false },
        "messages": rows,
    })
}

const CUT_LAST_SEQ: u64 = HISTORY_TAIL_MESSAGES as u64 + 5;

/// The page before the head of `cut_history`.
fn older_page() -> Value {
    json!({ "metadata": { "id": "chat-1", "agentId": "agent-1", "lastSeq": CUT_LAST_SEQ }, "exhausted": true,
        "messages": [row("m0", "user", 2), row("m1", "user", 6)] })
}

fn owners() -> Value {
    json!([{ "id": "host-agent", "configId": "claude", "ownsSession": ["chat-1"],
        "capabilities": { "loadSession": true }, "workingSessions": ["chat-1"] }])
}

fn shown(s: &State) -> bool {
    s.session.chat.loaded.contains("chat-1")
}

#[test]
fn a_chat_opens_when_the_link_is_replaced_during_its_tail_read() {
    let mut rt = opening();
    let s = &mut rt.state;
    let from = s.session.sync.sent.len();
    let old = tail_call(s);
    relink(s);
    let asked = tail_call(s);
    assert_ne!(asked, old, "the new link is asked for the tail");
    answer(s, asked, Ok(Some(ended_history())));
    assert!(shown(s), "no endless Loading chat…");
    assert_eq!(follows(s, from), [(Some("epoch-1".to_owned()), 7)]);
}

#[test]
fn a_chat_opens_when_the_link_is_replaced_during_its_whole_read() {
    let mut rt = opening();
    let s = &mut rt.state;
    let from = s.session.sync.sent.len();
    let call = tail_call(s);
    answer(s, call, Err(WsError { code: "internal".into(), message: "store busy".into(), details: None }));
    let old = whole_call(s, "chat-1");
    relink(s);
    let asked = whole_call(s, "chat-1");
    assert_ne!(asked, old, "the new link is asked for the transcript");
    answer(s, asked, Ok(Some(ended_history())));
    assert!(shown(s));
    assert_eq!(s.session.chat.restore.error("chat-1"), None);
    assert_eq!(follows(s, from), [(Some("epoch-1".to_owned()), 7)]);
}

#[test]
fn a_live_chat_shows_at_once_and_is_followed_after_the_link_is_replaced_during_the_owner_lookup() {
    let mut rt = opening();
    let s = &mut rt.state;
    let from = s.session.sync.sent.len();
    let call = tail_call(s);
    answer(s, call, Ok(Some(live_history(None))));
    assert!(shown(s), "the transcript does not wait for the owner");
    assert!(follows(s, from).is_empty(), "the owner decides where the log is followed from");
    let old = owner_call(s).expect("the open asks who owns the chat");
    relink(s);
    let asked = owner_call(s).expect("the new link is asked who owns the chat");
    assert_ne!(asked, old);
    assert!(follows(s, from).is_empty());
    answer(s, asked, Ok(Some(owners())));
    assert_eq!(follows(s, from), [(Some("epoch-1".to_owned()), 4)], "followed once, from before the running turn's prompt");
    assert!(s.session.chat.deferred_history_follows.is_empty());
}

#[test]
fn a_follow_from_before_the_open_does_not_return_with_the_new_link() {
    let mut rt = stopped_chat();
    set(&mut rt, |s| {
        s.session.chat.loaded.remove("chat-1");
        s.open_chat("chat-1");
    });
    let s = &mut rt.state;
    assert!(s.session.chat.follows.contains("chat-1"), "followed before it was ever shown");
    let from = s.session.sync.sent.len();
    let call = tail_call(s);
    answer(s, call, Ok(Some(live_history(None))));
    relink(s);
    assert!(follows(s, from).is_empty(), "the old place would skip the start of the running turn");
    let owner = owner_call(s).expect("the new link is asked who owns the chat");
    answer(s, owner, Ok(Some(owners())));
    assert_eq!(follows(s, from), [(Some("epoch-1".to_owned()), 4)], "once, from before the running turn's prompt");
}

/// Words of the running turn, as the log or an old follow sends them.
fn words(s: &mut State, seq: u64, text: &str) {
    let payload = json!({ "agentId": "host-agent", "sessionId": "chat-1", "role": "agent", "content": { "type": "text", "text": text } });
    s.apply(Output::Event(WsEvent { sid: Some("chat-1".into()), seq, kind: WsEventType::MessageChunk, payload }));
    s.flush_chat();
}

#[test]
fn words_heard_while_the_open_asks_for_the_owner_show_once() {
    for old_follow in [false, true] {
        let mut rt = if old_follow {
            let mut rt = stopped_chat();
            set(&mut rt, |s| {
                s.session.chat.loaded.remove("chat-1");
                s.open_chat("chat-1");
            });
            rt
        } else {
            opening()
        };
        let s = &mut rt.state;
        assert_eq!(s.session.chat.follows.contains("chat-1"), old_follow);
        let from = s.session.sync.sent.len();
        let call = tail_call(s);
        answer(s, call, Ok(Some(live_history(None))));
        // Already on the wire when the open let go of the old place, or sent to every device.
        words(s, 10, "late words");
        let owner = owner_call(s).expect("the open asks who owns the chat");
        answer(s, owner, Ok(Some(owners())));
        assert_eq!(follows(s, from), [(Some("epoch-1".to_owned()), 4)], "old follow: {old_follow}");
        // The log is sent again from there, with those words in it.
        words(s, 9, "hi");
        words(s, 10, "late words");
        words(s, 11, " and more");
        let messages = &s.session.chat.acp.messages["chat-1"];
        let blocks = messages.iter().flat_map(|m| m.blocks.iter());
        let said: String = blocks.filter_map(|b| b.get("text").and_then(Value::as_str)).collect();
        assert_eq!(said.matches("late words").count(), 1, "old follow: {old_follow}: {said}");
        assert!(said.ends_with("late words and more"), "{said}");
        assert_eq!(said.matches("hi").count(), 2, "what the transcript had does not come twice: {said}");
    }
}

#[test]
fn a_switched_chat_opens_when_the_link_is_replaced_during_its_source_walk() {
    let mut rt = opening();
    let s = &mut rt.state;
    let from = s.session.sync.sent.len();
    let call = tail_call(s);
    answer(s, call, Ok(Some(live_history(Some("chat-0")))));
    assert!(shown(s));
    let old = whole_call(s, "chat-0");
    relink(s);
    let asked = whole_call(s, "chat-0");
    assert_ne!(asked, old, "the new link is asked for the source");
    let source = json!({
        "metadata": { "id": "chat-0", "agentId": "agent-1", "lastSeq": 2, "turnActive": false },
        "messages": [row("s1", "user", 1), row("s2", "agent", 2)],
        "toolCalls": [],
        "switches": [],
    });
    answer(s, asked, Ok(Some(source)));
    let owner = owner_call(s).expect("the owner lookup follows the walk");
    answer(s, owner, Ok(Some(owners())));
    let ids: Vec<&str> = s.session.chat.acp.messages["chat-1"].iter().map(|m| m.id.as_str()).collect();
    assert!(ids[0].starts_with("switch-splice:"), "the source's messages stay in front of the chat's: {ids:?}");
    assert_eq!(follows(s, from), [(Some("epoch-1".to_owned()), 4)]);
}

#[test]
fn an_open_that_is_over_is_forgotten_after_the_link_is_replaced() {
    let mut rt = opening();
    let s = &mut rt.state;
    let from = s.session.sync.sent.len();
    let call = tail_call(s);
    answer(s, call, Ok(Some(live_history(None))));
    s.acp_step(model::acp::Event::DeleteHistorySession("chat-1".into()));
    relink(s);
    assert!(s.session.chat.deferred_history_follows.is_empty(), "nothing waits for a deleted chat");
    if let Some(owner) = owner_call(s) {
        answer(s, owner, Ok(Some(owners())));
    }
    assert!(follows(s, from).is_empty(), "a deleted chat is not followed");
}

#[test]
fn a_waiting_chat_is_not_asked_of_the_next_computer() {
    let mut rt = opening();
    let s = &mut rt.state;
    let from = s.session.sync.sent.len();
    let call = tail_call(s);
    answer(s, call, Ok(Some(live_history(None))));
    assert!(follows(s, from).is_empty(), "the owner lookup is still out");

    s.reset_for_host_switch();
    let switched = s.session.sync.sent.len();
    s.connect(Host::quiet_for("host-b", "https://b.example"));
    s.flush_chat();
    assert!(follows(s, switched).is_empty(), "host-b has no such chat");
    assert!(s.session.chat.deferred_history_follows.is_empty());
}

#[test]
fn a_chat_opens_after_pairing_with_the_same_computer_again_during_its_first_read() {
    let mut rt = opening();
    let s = &mut rt.state;
    s.reset_for_host_switch();
    relink(s);
    assert_eq!(read_of(s, "chat-1"), None, "the open is over, so nobody would take the answer");
    assert!(!shown(s), "no chat without its transcript");
    s.open_stopped_chat("chat-1");
    let call = tail_call(s);
    answer(s, call, Ok(Some(ended_history())));
    assert!(shown(s));
    let ids: Vec<&str> = s.session.chat.acp.messages["chat-1"].iter().map(|m| m.id.as_str()).collect();
    assert_eq!(ids, ["m1", "m2"]);
    assert_eq!(follows(s, 0), [(Some("epoch-1".to_owned()), 7)]);
}

#[test]
fn an_older_page_still_loads_after_the_link_is_replaced() {
    let mut rt = opening();
    let s = &mut rt.state;
    let call = tail_call(s);
    answer(s, call, Ok(Some(cut_history())));
    s.acp_step(model::acp::Event::LoadOlderMessages("chat-1".into(), 50));
    let page = |s: &State| reads(s, WsRequestType::GetSessionPayloadBefore).last().expect("the older page is read").0;
    let old = page(s);
    relink(s);
    let asked = page(s);
    assert_ne!(asked, old, "the new link is asked for the page");
    answer(s, asked, Ok(Some(older_page())));
    let ids: Vec<&str> = s.session.chat.acp.messages["chat-1"].iter().map(|m| m.id.as_str()).collect();
    assert_eq!((ids.len(), &ids[..3]), (HISTORY_TAIL_MESSAGES + 1, &["m0", "m1", "m2"][..]));
    assert!(!s.session.chat.acp.loading_older("chat-1"), "the reader can scroll up again");
}

#[test]
fn an_older_page_still_loads_after_pairing_with_the_same_computer_again() {
    let mut rt = opening();
    let s = &mut rt.state;
    let call = tail_call(s);
    answer(s, call, Ok(Some(cut_history())));
    s.acp_step(model::acp::Event::LoadOlderMessages("chat-1".into(), 50));
    let page = |s: &State| reads(s, WsRequestType::GetSessionPayloadBefore).last().expect("the older page is read").0;
    s.reset_for_host_switch();
    assert!(reads(s, WsRequestType::GetSessionPayloadBefore).is_empty(), "only what the new link is asked is listed");
    relink(s);
    let asked = page(s);
    answer(s, asked, Ok(Some(older_page())));
    let ids: Vec<&str> = s.session.chat.acp.messages["chat-1"].iter().map(|m| m.id.as_str()).collect();
    assert_eq!((ids.len(), &ids[..3]), (HISTORY_TAIL_MESSAGES + 1, &["m0", "m1", "m2"][..]));
    assert!(!s.session.chat.acp.loading_older("chat-1"), "the reader can scroll up again");
}
