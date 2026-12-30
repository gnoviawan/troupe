//! `isPersistedTwin` on the cases the vectors' plain prompts do not reach,
//! and a load whose session is dropped before its read answers.

use serde_json::{Value, json};

use super::older::is_persisted_twin;
use super::types::ChatMessage;
use super::window::MAX_LIVE_TOOL_CALLS;
use super::{Effect, Env, Event, State, step};
use crate::Ids;

fn bubble(role: &str, blocks: Value, streaming: bool) -> ChatMessage {
    serde_json::from_value(json!({
        "id": "m", "role": role, "blocks": blocks, "streaming": streaming, "timestamp": 1
    }))
    .expect("a message")
}

fn said(role: &str, text: &str) -> ChatMessage {
    bubble(role, json!([{ "type": "text", "text": text }]), false)
}

#[test]
fn a_twin_has_the_same_role() {
    assert!(is_persisted_twin(
        &said("user", "hi"),
        &said("user", "hi"),
        false
    ));
    assert!(!is_persisted_twin(
        &said("agent", "hi"),
        &said("user", "hi"),
        false
    ));
}

#[test]
fn a_twin_compares_its_text_trimmed() {
    assert!(is_persisted_twin(
        &said("agent", "hi \n"),
        &said("agent", " hi"),
        false
    ));
}

#[test]
fn a_user_twin_carries_the_same_attachments() {
    let chip = |name: &str| json!([{ "type": "text", "text": "see" }, { "type": "resource_link", "name": name, "uri": "file:///a" }]);
    let persisted = bubble("user", chip("a.rs"), false);
    assert!(is_persisted_twin(
        &persisted,
        &bubble("user", chip("a.rs"), false),
        false
    ));
    assert!(!is_persisted_twin(
        &persisted,
        &bubble("user", chip("b.rs"), false),
        false
    ));
    assert!(!is_persisted_twin(&persisted, &said("user", "see"), false));
    // Other roles never carry chips: the text decides.
    assert!(is_persisted_twin(
        &bubble("agent", chip("a.rs"), false),
        &said("agent", "see"),
        false
    ));
}

#[test]
fn twins_without_text_compare_their_blocks() {
    let image = |mime: &str| json!([{ "type": "image", "mimeType": mime, "data": "x" }]);
    let persisted = bubble("agent", image("image/png"), false);
    assert!(is_persisted_twin(
        &persisted,
        &bubble("agent", image("image/png"), false),
        false
    ));
    assert!(!is_persisted_twin(
        &persisted,
        &bubble("agent", image("image/gif"), false),
        false
    ));
}

#[test]
fn a_streaming_bubble_folds_its_prefix_only_at_the_seam() {
    let persisted = said("agent", "partial answer");
    let live = bubble(
        "agent",
        json!([{ "type": "text", "text": "partial" }]),
        true,
    );
    assert!(is_persisted_twin(&persisted, &live, true));
    assert!(!is_persisted_twin(&persisted, &live, false));
    let settled = said("agent", "partial");
    assert!(!is_persisted_twin(&persisted, &settled, true));
}

struct Counter(u64);

impl Ids for Counter {
    fn next_id(&mut self) -> String {
        self.0 += 1;
        format!("id-{}", self.0)
    }
}

fn apply(state: &mut State, event: Event) -> Vec<Effect> {
    let mut ids = Counter(0);
    let mut env = Env {
        now: 1_000.0,
        ids: &mut ids,
        server_history: false,
    };
    step(state, event, &mut env)
}

#[test]
fn a_dropped_session_lets_its_next_load_read_again() {
    let mut state: State = serde_json::from_value(json!({
        "sessions": {}, "messages": { "s1": [] }, "toolCalls": {}, "plans": {}, "commands": {},
        "commandsSeq": {}, "sessionUsage": {}, "sessionIndex": [], "pendingPermissions": {},
        "pendingQuestions": {}, "pendingElicitations": {}, "pendingBrowserConsents": {},
        "agentStatus": {}, "turnEndNotices": {}, "promptQueues": {}, "suppressQueueFlush": {},
        "agentOptionsCache": {}, "configToLiveAgent": {}, "activeSessionId": null,
        "preparedSessions": {}, "agentSwitches": {}, "agents": {}, "pendingSignIn": {},
        "autoOpenBrowserUrl": {}, "launchingSessionIds": {}, "discoveredSessions": {},
        "book": { "seq": 0, "historyWatermarks": {} }
    }))
    .expect("a state");
    let reads = |effects: &[Effect]| {
        effects
            .iter()
            .filter(|effect| matches!(effect, Effect::ReadSessionPayload { .. }))
            .count()
    };
    let load = || Event::LoadOlderMessages("s1".into(), 2);
    assert_eq!(reads(&apply(&mut state, load())), 1);
    assert_eq!(reads(&apply(&mut state, load())), 0, "one load at a time");
    apply(&mut state, Event::DropSessionTranscript("s1".into()));
    assert_eq!(reads(&apply(&mut state, load())), 1);
}

#[test]
fn at_the_oldest_message_new_rows_do_not_read_again_until_the_window_trims() {
    let row = |id: &str| json!({ "id": id, "role": "agent", "blocks": [{ "type": "text", "text": id }], "streaming": false, "timestamp": 1, "hostSeq": 1 });
    let mut state: State = serde_json::from_value(json!({
        "sessions": {}, "messages": { "s1": [row("a")] }, "toolCalls": {}, "plans": {}, "commands": {},
        "commandsSeq": {}, "sessionUsage": {}, "sessionIndex": [], "pendingPermissions": {},
        "pendingQuestions": {}, "pendingElicitations": {}, "pendingBrowserConsents": {},
        "agentStatus": {}, "turnEndNotices": {}, "promptQueues": {}, "suppressQueueFlush": {},
        "agentOptionsCache": {}, "configToLiveAgent": {}, "activeSessionId": null,
        "preparedSessions": {}, "agentSwitches": {}, "agents": {}, "pendingSignIn": {},
        "autoOpenBrowserUrl": {}, "launchingSessionIds": {}, "discoveredSessions": {},
        "book": { "seq": 0, "historyWatermarks": {} }
    }))
    .expect("a state");
    let read = |effects: &[Effect]| effects.iter().find(|effect| matches!(effect, Effect::ReadSessionPayload { .. })).cloned();
    let load = || Event::LoadOlderMessages("s1".into(), 2);
    let first = read(&apply(&mut state, load())).expect("the first scroll-up reads");
    // The payload holds nothing before the head: the chat is at its oldest message.
    let payload = json!({ "messages": [row("a")], "toolCalls": [], "metadata": {} });
    apply(&mut state, Event::SessionPayloadRead(first, Ok(Some(payload))));
    assert!(read(&apply(&mut state, load())).is_none(), "no second read at the same head");
    // A streamed row with the top still on screen fires the load again: still nothing.
    let streamed: ChatMessage = serde_json::from_value(row("b")).expect("a row");
    state.messages.get_mut("s1").expect("the chat").push(streamed);
    assert!(read(&apply(&mut state, load())).is_none());
    // The window trims: its new head may have older history again.
    state.book.durable_history.insert("s1".into());
    let filler: Vec<ChatMessage> = (0..super::window::MAX_LIVE_WINDOW_MESSAGES)
        .map(|n| serde_json::from_value(row(&format!("r{n}"))).expect("a row"))
        .collect();
    state.messages.get_mut("s1").expect("the chat").extend(filler);
    state.trim_live_window("s1", &mut Vec::new());
    assert!(read(&apply(&mut state, load())).is_some(), "a trimmed window reads again");
}

#[test]
fn a_head_the_payload_cannot_anchor_is_not_the_oldest() {
    let row = |id: &str| json!({ "id": id, "role": "agent", "blocks": [{ "type": "text", "text": id }], "streaming": false, "timestamp": 1, "hostSeq": 1 });
    let local = json!({ "id": "msg-local", "role": "agent", "blocks": [{ "type": "text", "text": "live" }], "streaming": false, "timestamp": 1 });
    let mut state: State = serde_json::from_value(json!({
        "sessions": {}, "messages": { "s1": [local] }, "toolCalls": {}, "plans": {}, "commands": {},
        "commandsSeq": {}, "sessionUsage": {}, "sessionIndex": [], "pendingPermissions": {},
        "pendingQuestions": {}, "pendingElicitations": {}, "pendingBrowserConsents": {},
        "agentStatus": {}, "turnEndNotices": {}, "promptQueues": {}, "suppressQueueFlush": {},
        "agentOptionsCache": {}, "configToLiveAgent": {}, "activeSessionId": null,
        "preparedSessions": {}, "agentSwitches": {}, "agents": {}, "pendingSignIn": {},
        "autoOpenBrowserUrl": {}, "launchingSessionIds": {}, "discoveredSessions": {},
        "book": { "seq": 0, "historyWatermarks": {} }
    }))
    .expect("a state");
    let read = |effects: &[Effect]| effects.iter().find(|effect| matches!(effect, Effect::ReadSessionPayload { .. })).cloned();
    let load = || Event::LoadOlderMessages("s1".into(), 2);
    let first = read(&apply(&mut state, load())).expect("the first scroll-up reads");
    // The live head is in neither the payload's ids nor its seqs: nothing anchors it.
    let payload = json!({ "messages": [row("x"), row("y")], "toolCalls": [], "metadata": {} });
    let fx = apply(&mut state, Event::SessionPayloadRead(first, Ok(Some(payload))));
    // A payload that does not reach the head is read again from the host; it has nothing newer.
    let reload = fx.iter().find(|effect| matches!(effect, Effect::ReloadSessionPayload { .. })).cloned().expect("a re-read");
    apply(&mut state, Event::SessionPayloadRead(reload, Ok(None)));
    assert!(!state.book.at_oldest.contains_key("s1"), "an unanchored head is not the oldest");
    assert!(state.older_failed("s1"), "a page that cannot be anchored offers Try again");
    assert!(read(&apply(&mut state, load())).is_some(), "the next scroll-up reads again");
}

fn chat(messages: Value) -> State {
    serde_json::from_value(json!({
        "sessions": {}, "messages": { "s1": messages }, "toolCalls": {}, "plans": {}, "commands": {},
        "commandsSeq": {}, "sessionUsage": {}, "sessionIndex": [], "pendingPermissions": {},
        "pendingQuestions": {}, "pendingElicitations": {}, "pendingBrowserConsents": {},
        "agentStatus": {}, "turnEndNotices": {}, "promptQueues": {}, "suppressQueueFlush": {},
        "agentOptionsCache": {}, "configToLiveAgent": {}, "activeSessionId": null,
        "preparedSessions": {}, "agentSwitches": {}, "agents": {}, "pendingSignIn": {},
        "autoOpenBrowserUrl": {}, "launchingSessionIds": {}, "discoveredSessions": {},
        "book": { "seq": 0, "historyWatermarks": {} }
    }))
    .expect("a state")
}

fn row(id: &str, role: &str, text: &str, seq: f64) -> Value {
    json!({
        "id": id, "role": role, "blocks": [{ "type": "text", "text": text }],
        "streaming": false, "timestamp": 1, "seq": seq
    })
}

fn read_of(effects: &[Effect]) -> Effect {
    effects
        .iter()
        .find(|effect| matches!(effect, Effect::ReadSessionPayload { .. }))
        .cloned()
        .expect("a payload read")
}

#[test]
fn a_renderer_seq_does_not_anchor_an_unstamped_live_head() {
    let live = json!({
        "id": "turn:live", "role": "user",
        "blocks": [{ "type": "text", "text": "hi" }],
        "streaming": false, "timestamp": 1, "seq": 2
    });
    let mut state = chat(json!([live]));
    let first = read_of(&apply(&mut state, Event::LoadOlderMessages("s1".into(), 2)));
    let payload = json!({
        "messages": [row("early", "user", "early", 1.0), row("mid", "agent", "mid", 2.0), row("late", "agent", "late", 9.0)],
        "toolCalls": [],
        "metadata": {}
    });
    let fx = apply(&mut state, Event::SessionPayloadRead(first, Ok(Some(payload.clone()))));
    let reload = fx
        .iter()
        .find(|effect| matches!(effect, Effect::ReloadSessionPayload { .. }))
        .cloned()
        .expect("the unstamped head is not covered");
    apply(&mut state, Event::SessionPayloadRead(reload, Ok(Some(payload))));
    let ids: Vec<_> = state.messages["s1"].iter().map(|message| message.id.as_str()).collect();
    assert_eq!(ids, ["turn:live"], "a renderer seq must not select a host row");
    assert!(state.older_failed("s1"));
}

#[test]
fn a_hidden_greeting_outside_the_count_does_not_leave_its_replies() {
    let head = row("head", "user", "now", 4.0);
    let mut state = chat(json!([head]));
    let first = read_of(&apply(&mut state, Event::LoadOlderMessages("s1".into(), 2)));
    let wire = r#"{"messages":[
        {"id":"early","role":"user","blocks":[{"type":"text","text":"earlier"}],"streaming":false,"timestamp":1,"seq":1},
        {"id":"h-user","role":"user","blocks":[],"streaming":false,"timestamp":1,"seq":2},
        {"id":"h-agent","role":"agent","blocks":[{"type":"text","text":"greeting"}],"streaming":false,"timestamp":1,"seq":3},
        {"id":"head","role":"user","blocks":[{"type":"text","text":"now"}],"streaming":false,"timestamp":1,"seq":4}
    ],"toolCalls":[],"metadata":{},"exhausted":false}"#;
    let payload: Value = serde_json::from_str(wire).expect("a serialized page");
    apply(&mut state, Event::SessionPayloadRead(first, Ok(Some(payload))));
    let ids: Vec<_> = state.messages["s1"].iter().map(|message| message.id.as_str()).collect();
    assert_eq!(ids, ["early", "head"]);
}

fn tool(id: &str, kind: &str, seq: f64) -> Value {
    json!({ "toolCallId": id, "kind": kind, "status": "completed", "title": id, "seq": seq, "timestamp": 1 })
}

fn call_ids(state: &State) -> Vec<&str> {
    state.tool_calls["s1"].iter().filter_map(|call| call["toolCallId"].as_str()).collect()
}

#[test]
fn a_page_brings_the_tool_calls_between_its_messages() {
    let mut state = chat(json!([row("head", "user", "now", 9.0)]));
    let summary = json!({ "toolCallId": "edit", "kind": "edit", "locations": [{ "path": "/w/a.ts" }], "seq": 5, "restoredSummary": true });
    let mut calls = vec![summary.as_object().cloned().expect("a call")];
    // The window is at the live bound already.
    calls.extend((0..MAX_LIVE_TOOL_CALLS).filter_map(|n| tool(&format!("live-{n}"), "execute", 10.0).as_object().cloned()));
    state.tool_calls.insert("s1".into(), calls);
    let first = read_of(&apply(&mut state, Event::LoadOlderMessages("s1".into(), 2)));
    let payload = json!({
        "messages": [row("p1", "user", "one", 1.0), row("p2", "user", "two", 4.0), row("a2", "agent", "ok", 7.0), row("head", "user", "now", 9.0)],
        "toolCalls": [tool("next-page", "execute", 2.0), tool("edit", "edit", 5.0), tool("run", "execute", 6.0)],
        "metadata": {},
        "exhausted": false
    });
    apply(&mut state, Event::SessionPayloadRead(first, Ok(Some(payload))));
    assert_eq!(call_ids(&state)[..3], ["edit", "run", "live-0"]);
    assert!(!state.tool_calls["s1"][0].contains_key("restoredSummary"), "the page's card replaces the summary");
    state.trim_flushed("s1", &mut Vec::new());
    assert!(call_ids(&state).contains(&"run"), "a flush keeps what the reader paged in");
}

#[test]
fn a_trimmed_page_takes_its_tool_calls_along() {
    let rows: Vec<Value> = (0..310).map(|n| row(&format!("m{n}"), "user", "x", f64::from(n))).collect();
    let mut state = chat(json!(rows));
    state.book.durable_history.insert("s1".into());
    let mut edit = tool("old-edit", "edit", 2.5);
    edit["locations"] = json!([{ "path": "/w/a.ts" }]);
    let calls = [tool("old-run", "execute", 1.5), edit, tool("kept-run", "execute", 200.5)];
    state.tool_calls.insert("s1".into(), calls.iter().filter_map(|call| call.as_object().cloned()).collect());
    state.clear_session_backfill("s1", &mut Vec::new());
    assert_eq!(call_ids(&state), ["old-edit", "kept-run"]);
    assert_eq!(state.tool_calls["s1"][0]["restoredSummary"], json!(true));
}

#[test]
fn a_paged_user_message_drops_its_read_only_guard() {
    let head = row("head", "agent", "done", 3.0);
    let mut state = chat(json!([head]));
    let first = read_of(&apply(&mut state, Event::LoadOlderMessages("s1".into(), 2)));
    let guarded = "<<<TERMUL_READ_ONLY_GUARD>>>do not edit<<<END_TERMUL_READ_ONLY_GUARD>>>\nhello";
    let payload = json!({
        "messages": [row("prompt", "user", guarded, 1.0), row("head", "agent", "done", 3.0)],
        "toolCalls": [],
        "metadata": {},
        "exhausted": false
    });
    apply(&mut state, Event::SessionPayloadRead(first, Ok(Some(payload))));
    let prompt = &state.messages["s1"][0];
    assert_eq!(prompt.id, "prompt");
    assert!(prompt.read_only_guard.is_some());
    let text = prompt.blocks[0].get("text").and_then(Value::as_str).unwrap_or("");
    assert_eq!(text, "hello");
}

#[test]
fn a_page_for_a_head_the_window_trimmed_is_asked_for_again() {
    let page = |rows: Value| json!({ "messages": rows, "toolCalls": [], "metadata": { "lastSeq": 9 }, "exhausted": false });
    let said = |id: &str, seq: f64| row(id, "agent", id, seq);
    let mut state = chat(json!([said("c", 3.0), said("d", 4.0), said("e", 5.0)]));
    let first = read_of(&apply(&mut state, Event::LoadOlderMessages("s1".into(), 2)));
    // A live flush trims `c` before the page that ends at it arrives.
    state.messages.get_mut("s1").expect("the chat").remove(0);
    let fx = apply(&mut state, Event::SessionPayloadRead(first, Ok(Some(page(json!([said("a", 1.0), said("b", 2.0), said("c", 3.0)]))))));
    let ids = |state: &State| state.messages["s1"].iter().map(|message| message.id.clone()).collect::<Vec<_>>();
    assert_eq!(ids(&state), ["d", "e"], "that page would leave a hole where c was");
    assert!(state.loading_older("s1") && !state.older_failed("s1"), "still one load to the reader");
    let again = read_of(&fx);
    apply(&mut state, Event::SessionPayloadRead(again, Ok(Some(page(json!([said("b", 2.0), said("c", 3.0), said("d", 4.0)]))))));
    assert_eq!(ids(&state), ["b", "c", "d", "e"]);
    assert!(!state.loading_older("s1"));
}

#[test]
fn a_page_asked_for_before_the_chat_closed_and_reopened_is_asked_for_again() {
    let page = |rows: Value| json!({ "messages": rows, "toolCalls": [], "metadata": { "lastSeq": 9 }, "exhausted": false });
    let said = |id: &str, seq: f64| row(id, "agent", id, seq);
    let mut state = chat(json!([said("c", 3.0), said("d", 4.0), said("e", 5.0)]));
    let first = read_of(&apply(&mut state, Event::LoadOlderMessages("s1".into(), 2)));
    // The chat closes and reopens on a later head before the page that ends at `c` arrives.
    state.drop_session_bookkeeping("s1", true);
    state.messages.get_mut("s1").expect("the chat").remove(0);
    let fx = apply(&mut state, Event::SessionPayloadRead(first, Ok(Some(page(json!([said("a", 1.0), said("b", 2.0), said("c", 3.0)]))))));
    let ids = |state: &State| state.messages["s1"].iter().map(|message| message.id.clone()).collect::<Vec<_>>();
    assert_eq!(ids(&state), ["d", "e"], "that page would leave a hole where c was");
    let again = read_of(&fx);
    apply(&mut state, Event::SessionPayloadRead(again, Ok(Some(page(json!([said("b", 2.0), said("c", 3.0), said("d", 4.0)]))))));
    assert_eq!(ids(&state), ["b", "c", "d", "e"]);
}
