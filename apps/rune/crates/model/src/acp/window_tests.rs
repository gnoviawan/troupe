//! Live window cases the vectors leave out because each would snapshot a
//! full window at every step: the exact bounds, summaries already in the
//! list, and a subagent chunk the live-turn attach replays.

use serde_json::{Value, json};

use super::types::Object;
use super::window::{HISTORY_TAIL_MESSAGES, MAX_LIVE_TOOL_CALLS, MAX_LIVE_WINDOW_MESSAGES, PayloadRead, trim_live_tool_calls};
use super::{Effect, Env, Event, State, step};
use crate::Ids;

struct Counter(u32);

impl Ids for Counter {
    fn next_id(&mut self) -> String {
        self.0 += 1;
        format!("id-{}", self.0)
    }
}

/// An active chat holding `messages` finished user messages.
fn chat(messages: usize) -> State {
    let mut value = serde_json::to_value(State::default()).expect("a state");
    value["sessions"] = json!({ "s1": {
        "id": "s1",
        "agentId": "agent-1",
        "status": "active",
        "title": null,
        "activeTurn": true,
        "openTurnId": "turn:t1",
        "lastError": null,
    }});
    let list: Vec<Value> = (0..messages)
        .map(|index| {
            json!({ "id": format!("m{index}"), "role": "user", "blocks": [], "streaming": false, "timestamp": 1 })
        })
        .collect();
    value["messages"] = json!({ "s1": list });
    serde_json::from_value(value).expect("a state")
}

fn apply(state: &mut State, event: Value) -> Vec<Effect> {
    let mut ids = Counter(0);
    let mut env = Env {
        now: 1_000.0,
        ids: &mut ids,
        server_history: false,
    };
    let event: Event = serde_json::from_value(event).expect("an event");
    step(state, event, &mut env)
}

fn probes(effects: &[Effect]) -> usize {
    effects
        .iter()
        .filter(|effect| matches!(effect, Effect::ReadSessionPayload { .. }))
        .count()
}

fn call(id: &str, status: &str) -> Object {
    json!({ "toolCallId": id, "status": status })
        .as_object()
        .cloned()
        .expect("an object")
}

#[test]
fn a_window_at_the_bound_neither_trims_nor_probes() {
    let mut state = chat(MAX_LIVE_WINDOW_MESSAGES - 1);
    let fx = apply(
        &mut state,
        json!({ "_onMessageChunk": [{ "sessionId": "s1", "role": "agent", "content": { "type": "text", "text": "a" } }] }),
    );
    assert_eq!(state.messages["s1"].len(), MAX_LIVE_WINDOW_MESSAGES);
    assert_eq!(probes(&fx), 0, "a full window is not over the bound");
    let fx = apply(&mut state, json!({ "clearSessionBackfill": "s1" }));
    assert_eq!(
        probes(&fx),
        0,
        "nor is it when the reader returns to the edge"
    );
}

#[test]
fn a_subagent_chunk_the_attach_replays_is_flushed() {
    let mut state = chat(MAX_LIVE_WINDOW_MESSAGES + 1);
    state.book.history_watermarks.insert("s1".into(), 40.0);
    state.book.live_turn_replay_floors.insert("s1".into(), 30.0);
    let chunk = json!({ "_onMessageChunk": [
        { "sessionId": "s1", "role": "agent", "parentToolCallId": "d1", "content": { "type": "text", "text": "a" } },
        35
    ] });
    assert_eq!(
        probes(&apply(&mut state, chunk)),
        1,
        "covered by history, yet replayed for the open turn"
    );
}

#[test]
fn summaries_do_not_count_toward_the_tool_call_bound() {
    let mut calls = vec![
        json!({ "toolCallId": "s", "restoredSummary": true, "kind": "edit" })
            .as_object()
            .cloned()
            .expect("an object"),
    ];
    calls.extend((0..MAX_LIVE_TOOL_CALLS).map(|index| call(&format!("c{index}"), "completed")));
    trim_live_tool_calls(&mut calls);
    assert_eq!(calls.len(), MAX_LIVE_TOOL_CALLS + 1, "nothing dropped");

    calls.push(call("new", "completed"));
    trim_live_tool_calls(&mut calls);
    let ids: Vec<&str> = calls
        .iter()
        .take(2)
        .filter_map(|call| call.get("toolCallId").and_then(Value::as_str))
        .collect();
    assert_eq!(ids, ["s", "c1"], "only the oldest finished call dropped");
}

#[test]
fn the_in_flight_guard_keeps_every_summary() {
    let mut calls = vec![
        json!({ "toolCallId": "s", "restoredSummary": true })
            .as_object()
            .cloned()
            .expect("an object"),
    ];
    calls.extend((0..=MAX_LIVE_TOOL_CALLS).map(|index| call(&format!("p{index}"), "pending")));
    trim_live_tool_calls(&mut calls);
    let ids: Vec<&str> = calls
        .iter()
        .take(2)
        .filter_map(|call| call.get("toolCallId").and_then(Value::as_str))
        .collect();
    assert_eq!(
        ids,
        ["s", "p1"],
        "the oldest in-flight call goes, the summary stays"
    );
    assert_eq!(calls.len(), MAX_LIVE_TOOL_CALLS + 1);
}

#[test]
fn a_chunk_the_history_covers_is_not_flushed() {
    let mut state = chat(MAX_LIVE_WINDOW_MESSAGES + 1);
    state.book.history_watermarks.insert("s1".into(), 40.0);
    let chunk = |seq: f64| {
        json!({ "_onMessageChunk": [
            { "sessionId": "s1", "role": "agent", "content": { "type": "text", "text": "a" } },
            seq
        ] })
    };
    assert_eq!(probes(&apply(&mut state, chunk(40.0))), 0, "covered");
    assert_eq!(probes(&apply(&mut state, chunk(41.0))), 1, "live");
}

/// Answer the one command of `kind` among `fx` with `answer`.
fn answer(
    state: &mut State,
    fx: Vec<Effect>,
    kind: &str,
    answer: impl Fn(Effect) -> Event,
) -> Vec<Effect> {
    let command = fx
        .into_iter()
        .find(|effect| serde_json::to_value(effect).expect("an effect")["kind"] == kind)
        .unwrap_or_else(|| panic!("no {kind}"));
    let mut ids = Counter(0);
    let mut env = Env {
        now: 1_000.0,
        ids: &mut ids,
        server_history: false,
    };
    step(state, answer(command), &mut env)
}

#[test]
fn a_deleted_chat_proves_its_history_again_before_trimming() {
    let chunk = json!({ "_onMessageChunk": [
        { "sessionId": "s1", "role": "agent", "content": { "type": "text", "text": "a" } }
    ] });
    let mut state = chat(MAX_LIVE_WINDOW_MESSAGES + 1);
    let fx = apply(&mut state, chunk.clone());
    answer(&mut state, fx, "readSessionPayload", |read| {
        Event::SessionPayloadRead(read, Ok(Some(json!({}))))
    });
    let fx = apply(&mut state, json!({ "deleteHistorySession": "s1" }));
    answer(&mut state, fx, "deleteSessionPayload", |delete| {
        Event::SessionCommandDone(delete, Value::Null)
    });
    // The same session id shows a full window again, as a reopen would.
    let reopened = chat(MAX_LIVE_WINDOW_MESSAGES + 1);
    state.sessions = reopened.sessions;
    state.messages = reopened.messages;
    let fx = apply(&mut state, chunk);
    assert_eq!(
        probes(&fx),
        1,
        "the deleted history is not durable any more"
    );
    assert_eq!(
        state.messages["s1"].len(),
        MAX_LIVE_WINDOW_MESSAGES + 2,
        "nothing trimmed"
    );
}

fn payload(messages: usize) -> Value {
    let messages: Vec<Value> = (0..messages)
        .map(|index| json!({ "id": format!("m{index}"), "role": "user", "blocks": [{ "type": "text", "text": "hi" }], "streaming": false, "timestamp": 1, "seq": index }))
        .collect();
    json!({ "metadata": { "id": "s1", "agentId": "agent-1", "lastSeq": messages.len() }, "messages": messages })
}

fn read(state: &mut State, read: Effect, outcome: Result<Option<Value>, String>) -> Vec<Effect> {
    let mut ids = Counter(0);
    let mut env = Env { now: 1_000.0, ids: &mut ids, server_history: true };
    step(state, Event::SessionPayloadRead(read, outcome), &mut env)
}

fn payload_read(effects: Vec<Effect>) -> Effect {
    effects
        .into_iter()
        .find(|effect| matches!(effect, Effect::ReadSessionPayload { .. }))
        .expect("a payload read")
}

#[test]
fn an_open_reads_the_tail_and_only_a_missing_tail_reads_everything() {
    let mut state = State::default();
    let tail = payload_read(apply(&mut state, json!({ "openHistorySession": ["s1"] })));
    assert!(matches!(tail, Effect::ReadSessionPayload { read: PayloadRead::HistoryTail(_), .. }), "{tail:?}");
    let full = payload_read(read(&mut state, tail, Ok(None)));
    assert!(matches!(full, Effect::ReadSessionPayload { read: PayloadRead::History(_), .. }), "{full:?}");
    let fx = read(&mut state, full, Ok(Some(payload(MAX_LIVE_WINDOW_MESSAGES + 5))));
    assert_eq!(probes(&fx), 0, "the open's own read already proved the history durable");
    assert_eq!(state.messages["s1"].len(), MAX_LIVE_WINDOW_MESSAGES, "the window trimmed at once");
}

#[test]
fn a_tail_opens_the_chat_without_the_whole_payload() {
    let mut state = State::default();
    let tail = payload_read(apply(&mut state, json!({ "openHistorySession": ["s1"] })));
    let fx = read(&mut state, tail, Ok(Some(payload(HISTORY_TAIL_MESSAGES))));
    assert_eq!(probes(&fx), 0, "a tail that answered needs no second read");
    let ids: Vec<&str> = state.messages["s1"].iter().map(|m| m.id.as_str()).collect();
    assert_eq!(ids.len(), HISTORY_TAIL_MESSAGES);
    assert_eq!((ids[0], ids[HISTORY_TAIL_MESSAGES - 1]), ("m0", "m49"));
}

#[test]
fn only_a_full_tail_leaves_older_messages_to_page_in() {
    let opened = |messages: usize| {
        let mut state = State::default();
        let tail = payload_read(apply(&mut state, json!({ "openHistorySession": ["s1"] })));
        read(&mut state, tail, Ok(Some(payload(messages))));
        state
    };
    assert!(opened(HISTORY_TAIL_MESSAGES).history_cut("s1"), "a full tail may start mid-chat");
    let mut whole = opened(HISTORY_TAIL_MESSAGES - 1);
    assert!(!whole.history_cut("s1"), "a shorter tail is the whole chat");
    assert_eq!(probes(&apply(&mut whole, json!({ "loadOlderMessages": ["s1", 50] }))), 0, "and scrolling up in it reads nothing");
    assert!(!chat(3).history_cut("s1"), "a chat that only ran live has nothing older");
}

#[test]
fn a_page_that_starts_on_a_prompt_gives_the_next_page_its_cursor() {
    let mut state = State::default();
    let tail = payload_read(apply(&mut state, json!({ "openHistorySession": ["s1"] })));
    let mut page = payload(HISTORY_TAIL_MESSAGES);
    for (index, message) in page["messages"].as_array_mut().expect("messages").iter_mut().enumerate() {
        message["seq"] = json!(100 + index);
    }
    page["messages"][0]["id"] = json!("turn:t9");
    let anchor = page["messages"][0].clone();
    read(&mut state, tail, Ok(Some(page)));
    assert_eq!(state.older_cursor("s1"), Some(100.0), "the tail's own prompt row");

    let older = payload_read(apply(&mut state, json!({ "loadOlderMessages": ["s1", 50] })));
    let prompt = json!({ "id": "turn:t8", "role": "user", "blocks": [{ "type": "text", "text": "ask" }], "streaming": false, "timestamp": 1, "seq": 90 });
    read(&mut state, older, Ok(Some(json!({ "metadata": { "id": "s1", "lastSeq": 100 }, "messages": [prompt, anchor], "exhausted": false }))));
    assert_eq!(state.messages["s1"][0].id, "turn:t8");
    assert_eq!(state.older_cursor("s1"), Some(90.0), "the page's prompt row");

    assert_eq!(chat(0).older_cursor("s1"), None);
    let mut live = chat(1);
    live.messages.get_mut("s1").expect("the chat")[0] = serde_json::from_value(json!({ "id": "turn:live", "role": "user", "blocks": [], "streaming": false, "timestamp": 1, "seq": 3 })).expect("a message");
    assert_eq!(live.older_cursor("s1"), None, "a live prompt's seq is a renderer counter");
}

/// A full tail whose window opens on the reply to a prompt before it, and later holds a
/// hidden turn (an empty prompt). Its tool calls span the whole session.
fn cut_tail() -> Value {
    let mut page = payload(HISTORY_TAIL_MESSAGES);
    page["messages"][0] = json!({ "id": "reply", "role": "agent", "blocks": [{ "type": "text", "text": "the answer" }], "streaming": false, "timestamp": 1, "seq": 0 });
    page["messages"][10] = json!({ "id": "hidden-prompt", "role": "user", "blocks": [], "streaming": false, "timestamp": 1, "seq": 10 });
    page["messages"][11] = json!({ "id": "hidden-reply", "role": "agent", "blocks": [{ "type": "text", "text": "unseen" }], "streaming": false, "timestamp": 1, "seq": 11 });
    page["toolCalls"] = json!([
        { "toolCallId": "earlier", "kind": "edit", "status": "completed", "title": "Edit", "seq": 5 },
        { "toolCallId": "hidden", "kind": "read", "status": "completed", "title": "Read", "seq": 11 }
    ]);
    page
}

fn shows_reply(state: &State) -> bool {
    state.messages["s1"].iter().any(|m| m.id == "reply")
}

#[test]
fn a_full_tail_keeps_a_turn_its_window_cut_into() {
    let mut state = State::default();
    let tail = payload_read(apply(&mut state, json!({ "openHistorySession": ["s1"] })));
    read(&mut state, tail, Ok(Some(cut_tail())));
    assert!(shows_reply(&state), "a window that starts mid-turn is not read as a hidden turn");
    let shown: Vec<&str> = state.messages["s1"].iter().map(|m| m.id.as_str()).filter(|id| id.contains("hidden")).collect();
    assert_eq!(shown, Vec::<&str>::new(), "a hidden turn inside the window stays hidden");
    assert_eq!(call_ids(&state), ["earlier"], "only the hidden turn's cards go");
}

/// A full tail whose window opens on a hidden turn, with a card from before the window.
fn hidden_open_tail() -> Value {
    let mut page = payload(HISTORY_TAIL_MESSAGES);
    for (index, message) in page["messages"].as_array_mut().expect("messages").iter_mut().enumerate() {
        message["seq"] = json!(100 + index);
    }
    page["messages"][0] = json!({ "id": "hidden-prompt", "role": "user", "blocks": [], "streaming": false, "timestamp": 1, "seq": 100 });
    page["toolCalls"] = json!([
        { "toolCallId": "earlier", "kind": "edit", "status": "completed", "title": "Edit", "seq": 5 },
        { "toolCallId": "hidden", "kind": "read", "status": "completed", "title": "Read", "seq": 100 }
    ]);
    page
}

fn call_ids(state: &State) -> Vec<&str> {
    state.tool_calls["s1"].iter().filter_map(|c| c.get("toolCallId").and_then(Value::as_str)).collect()
}

#[test]
fn a_tail_that_opens_on_a_hidden_turn_keeps_the_cards_before_it() {
    let mut state = State::default();
    let tail = payload_read(apply(&mut state, json!({ "openHistorySession": ["s1"] })));
    read(&mut state, tail, Ok(Some(hidden_open_tail())));
    assert_eq!(call_ids(&state), ["earlier"]);
}

#[test]
fn a_failed_load_puts_back_the_tail_as_it_was_installed() {
    let mut state = State::default();
    state.agents.insert("agent-1".into(), json!({ "capabilities": { "loadSession": true } }));
    state.agent_status.insert("agent-1".into(), json!("connected"));
    let tail = payload_read(apply(&mut state, json!({ "openHistorySession": ["s1"] })));
    let load = read(&mut state, tail, Ok(Some(hidden_open_tail())))
        .into_iter()
        .find(|effect| matches!(effect, Effect::LoadSession { .. }))
        .expect("the open loads the session on its agent");
    let mut ids = Counter(0);
    let mut env = Env { now: 1_000.0, ids: &mut ids, server_history: true };
    step(&mut state, Event::AgentCommandFailed(load, "boom".into(), None), &mut env);
    assert_eq!(call_ids(&state), ["earlier"], "the restore projects the tail the way the open did");
}

#[test]
fn a_switched_chat_reads_its_whole_history_instead_of_a_cut_tail() {
    let mut state = State::default();
    let tail = payload_read(apply(&mut state, json!({ "openHistorySession": ["s1"] })));
    let mut page = payload(HISTORY_TAIL_MESSAGES);
    page["metadata"]["continuedFrom"] = json!("s0");
    let full = payload_read(read(&mut state, tail, Ok(Some(page))));
    assert!(matches!(full, Effect::ReadSessionPayload { read: PayloadRead::History(_), .. }), "{full:?}");
    assert!(!state.messages.contains_key("s1"), "the tail is not installed");
}
