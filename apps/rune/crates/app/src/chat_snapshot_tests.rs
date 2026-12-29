//! A `/ws` snapshot replaces the transcript. Events under the cursor the client
//! held must still land: that cursor belongs to the log the snapshot replaces.

use client::cursor::Cursor;
use client::link::Status;
use client::ws::Output;
use model::acp::types::{ChatMessage, Role, SessionStatus};
use serde_json::{Value, json};
use troupe_protocol::ws::{SessionSnapshotEvent, WsError, WsEvent, WsEventType};

use client::ws::Command;
use troupe_protocol::ws::WsRequestType;

use crate::chat_snapshot::DEGRADED_RECOVERY;
use crate::composer::Host;
use crate::State;
use crate::tests::loaded;

const CHAT: &str = "chat-1";

fn chat() -> State {
    let mut s = loaded();
    s.install_new_chat(CHAT, "agent-1");
    s.session.chat.acp.book.history_watermarks.insert(CHAT.into(), 100.0);
    s.session.chat.acp.messages.get_mut(CHAT).expect("the chat").push(ChatMessage {
        id: "old-local".into(),
        role: Role::Agent,
        blocks: vec![json!({ "type": "text", "text": "stale-before" })],
        streaming: false,
        timestamp: 1.0,
        seq: Some(1.0),
        host_seq: Some(9.0),
        message_id: None,
        read_only_guard: None,
        rest: Default::default(),
    });
    s.session.chat.acp.messages.get_mut(CHAT).expect("the chat").push(ChatMessage {
        id: "switch-splice:kept".into(),
        role: Role::User,
        blocks: vec![json!({ "type": "text", "text": "splice-keep" })],
        streaming: false,
        timestamp: 1.0,
        seq: Some(2.0),
        host_seq: None,
        message_id: None,
        read_only_guard: None,
        rest: Default::default(),
    });
    s
}

fn event(seq: u64, kind: WsEventType, payload: Value) -> WsEvent {
    WsEvent { sid: Some(CHAT.into()), seq, kind, payload }
}

fn text_of(s: &State) -> String {
    s.session.chat
        .acp
        .messages
        .get(CHAT)
        .into_iter()
        .flatten()
        .flat_map(|message| message.blocks.iter())
        .filter_map(|block| block.get("text").and_then(Value::as_str))
        .collect::<Vec<_>>()
        .join("\n")
}

fn snapshot(events: Vec<WsEvent>, watermark: u64) -> SessionSnapshotEvent {
    SessionSnapshotEvent {
        session_id: CHAT.into(),
        watermark,
        head_seq: watermark,
        log_epoch: "epoch-2".into(),
        events,
        pending_permissions: None,
        pending_questions: None,
        pending_elicitations: None,
        pending_mcp_installs: None,
        pending_consents: None,
        comu_state: None,
    }
}

#[test]
fn a_closed_chat_snapshot_keeps_the_agent_reply() {
    let mut s = chat();
    s.session.chat.acp.sessions.get_mut(CHAT).expect("the chat").status = SessionStatus::Closed;
    let events = vec![
        event(1, WsEventType::UserPrompt, json!({
            "agentId": "agent-1", "sessionId": CHAT, "turnId": "t-1",
            "content": [{ "type": "text", "text": "Where else is the chat route parsed?" }]
        })),
        event(2, WsEventType::MessageChunk, json!({
            "agentId": "agent-1", "sessionId": CHAT, "role": "thought",
            "content": { "type": "text", "text": "One more reader." }
        })),
        event(3, WsEventType::MessageChunk, json!({
            "agentId": "agent-1", "sessionId": CHAT, "role": "agent",
            "content": { "type": "text", "text": "One more place parses it" }
        })),
        event(4, WsEventType::PromptComplete, json!({
            "agentId": "agent-1", "sessionId": CHAT, "stopReason": "end_turn", "turnId": "t-1"
        })),
    ];
    s.apply(Output::Snapshot(snapshot(events, 4)));
    let text = text_of(&s);
    assert!(text.contains("One more place parses it"), "the agent reply was dropped: {text}");
    assert!(text.contains("Where else is the chat route parsed?"), "the user turn was dropped: {text}");
    assert_eq!(s.session.chat.acp.sessions[CHAT].status, SessionStatus::Closed);
    assert!(s.session.chat.acp.sessions[CHAT].replaying().is_none(), "the replay window stays closed");
}

#[test]
fn a_snapshot_installs_every_event_under_the_old_watermark() {
    let mut s = chat();
    // Seq 1..4 sit under the watermark 100 the payload install left. A replay
    // that trusts that watermark drops them. The snapshot is the new log.
    let events = vec![
        event(2, WsEventType::MessageChunk, json!({
            "agentId": "agent-1", "sessionId": CHAT, "role": "agent",
            "content": { "type": "text", "text": "alpha-gap" }
        })),
        event(1, WsEventType::UserPrompt, json!({
            "agentId": "agent-1", "sessionId": CHAT, "turnId": "t-gap",
            "content": [{ "type": "text", "text": "ask-gap" }]
        })),
        event(3, WsEventType::ToolCall, json!({
            "agentId": "agent-1", "sessionId": CHAT,
            "toolCall": { "toolCallId": "tool-gap", "title": "Read the file", "kind": "read", "status": "completed" }
        })),
        event(4, WsEventType::MessageChunk, json!({
            "agentId": "agent-1", "sessionId": CHAT, "role": "agent",
            "content": { "type": "text", "text": "beta-gap" }
        })),
        event(4, WsEventType::PlanUpdate, json!({
            "sessionId": CHAT,
            "plan": { "entries": [{ "content": "plan-gap", "status": "in_progress" }] }
        })),
    ];
    s.apply(Output::Snapshot(snapshot(events, 4)));

    let text = text_of(&s);
    for part in ["ask-gap", "alpha-gap", "beta-gap", "splice-keep"] {
        assert!(text.contains(part), "{part} missing from {text}");
    }
    assert!(!text.contains("stale-before"), "the replaced log stays: {text}");
    let tools = s.session.chat.acp.tool_calls.get(CHAT).map(Vec::as_slice).unwrap_or_default();
    assert!(tools.iter().any(|call| call.get("toolCallId").and_then(Value::as_str) == Some("tool-gap")), "tool call dropped: {tools:?}");
    let plan = s.session.chat.acp.plans.get(CHAT).map(Vec::as_slice).unwrap_or_default();
    assert!(plan.iter().any(|entry| entry.text("content") == Some("plan-gap")), "plan dropped: {plan:?}");
    assert!(s.session.chat.acp.sessions[CHAT].active_turn, "the snapshot ends on an open turn");
    assert_eq!(s.session.chat.acp.book.history_watermarks.get(CHAT), Some(&4.0));

    s.apply(Output::Event(event(4, WsEventType::MessageChunk, json!({
        "agentId": "agent-1", "sessionId": CHAT, "role": "agent",
        "content": { "type": "text", "text": "covered-live" }
    }))));
    s.apply(Output::Event(event(5, WsEventType::MessageChunk, json!({
        "agentId": "agent-1", "sessionId": CHAT, "role": "agent",
        "content": { "type": "text", "text": "live-after" }
    }))));
    let text = text_of(&s);
    assert!(!text.contains("covered-live"), "a seq the snapshot covers was applied again: {text}");
    assert!(text.contains("live-after"), "a seq past the snapshot was dropped: {text}");
    assert_eq!(text.matches("alpha-gap").count(), 1, "alpha-gap was duplicated: {text}");
    assert_eq!(text.matches("beta-gap").count(), 1, "beta-gap was duplicated: {text}");
}

#[test]
fn a_snapshot_that_ends_the_turn_clears_it_and_a_live_only_loss_says_so() {
    let mut s = chat();
    let events = vec![
        event(1, WsEventType::UserPrompt, json!({
            "agentId": "agent-1", "sessionId": CHAT, "turnId": "t-done",
            "content": [{ "type": "text", "text": "ask-done" }]
        })),
        event(2, WsEventType::PromptComplete, json!({
            "agentId": "agent-1", "sessionId": CHAT, "turnId": "t-done", "stopReason": "end_turn"
        })),
    ];
    s.apply(Output::Snapshot(snapshot(events, 2)));
    assert!(text_of(&s).contains("ask-done"));
    assert!(!s.session.chat.acp.sessions[CHAT].active_turn, "prompt_complete left the turn open");

    s.apply(Output::Degraded { session_id: CHAT.into() });
    assert_eq!(
        s.session.chat.acp.sessions[CHAT].last_error.clone().flatten().as_deref(),
        Some(DEGRADED_RECOVERY)
    );
    s.apply(Output::Snapshot(snapshot(Vec::new(), 2)));
    assert_eq!(s.session.chat.acp.sessions[CHAT].last_error.clone().flatten(), None, "a later snapshot clears the live-only note");

    let lost = WsError { code: "not_found".into(), message: "session snapshot not found".into(), details: None };
    s.apply(Output::SessionLost { session_id: CHAT.into(), error: lost });
    let shown = s.session.chat.acp.sessions[CHAT].last_error.clone().flatten().unwrap_or_default();
    assert!(shown.contains("session snapshot not found"), "session lost left no note: {shown}");
}

fn prompt_chat() -> (State, Host) {
    let mut s = loaded();
    s.install_new_chat(CHAT, "agent-1");
    (s, Host::Chat(CHAT.into()))
}

fn prompt_turns(s: &State) -> Vec<String> {
    s.session.sync
        .sent
        .iter()
        .filter_map(|command| match command {
            Command::Call { kind: WsRequestType::SendPrompt, payload, .. } => {
                payload.get("turnId").and_then(Value::as_str).map(str::to_owned)
            }
            _ => None,
        })
        .collect()
}

#[test]
fn a_dropped_prompt_waits_and_the_same_turn_goes_out_again() {
    let (mut s, host) = prompt_chat();
    s.draft_mut(&host).edit.insert("hello");
    s.composer_send(&host);
    let turn = prompt_turns(&s).pop().expect("a turn id");
    s.prompt_settled(
        CHAT.into(),
        turn.clone(),
        Err(WsError { code: "closed".into(), message: "socket dropped".into(), details: None }),
    );
    assert!(s.session.chat.acp.sessions[CHAT].active_turn, "an uncertain prompt must keep the turn open");
    assert!(s.session.chat.acp.prompt_command_states.contains_key(CHAT), "the prompt never entered reconcile");
    assert!(s.toasts.visible().is_empty(), "a lost reply is not a refusal");
    let (fired, _) = s.fire_retries(s.now + 2.0);
    assert!(fired, "the resend timer did not run");
    let again = prompt_turns(&s);
    assert_eq!(again.iter().filter(|id| *id == &turn).count(), 2, "the same turn was not resent: {again:?}");
}

#[test]
fn a_resend_waits_while_the_link_is_down() {
    let (mut s, host) = prompt_chat();
    s.draft_mut(&host).edit.insert("hello");
    s.composer_send(&host);
    let turn = prompt_turns(&s).pop().expect("a turn id");
    s.prompt_settled(
        CHAT.into(),
        turn.clone(),
        Err(WsError { code: "closed".into(), message: "socket dropped".into(), details: None }),
    );
    s.apply(Output::Status(Status::Reconnecting { tries: 1, delay_s: 1.0 }));
    let (fired, _) = s.fire_retries(s.now + 2.0);
    assert!(fired, "the timer still runs, so it can wait for the link");
    let sent = prompt_turns(&s);
    assert_eq!(sent.iter().filter(|id| *id == &turn).count(), 1, "a resend went out while the link was down: {sent:?}");
}

#[test]
fn the_link_coming_back_resends_a_prompt_still_waiting() {
    let (mut s, host) = prompt_chat();
    s.draft_mut(&host).edit.insert("hello");
    s.composer_send(&host);
    let turn = prompt_turns(&s).pop().expect("a turn id");
    s.prompt_settled(
        CHAT.into(),
        turn.clone(),
        Err(WsError { code: "timeout".into(), message: "timed out".into(), details: None }),
    );
    s.apply(Output::Status(Status::Reconnecting { tries: 1, delay_s: 1.0 }));
    s.apply(Output::Status(Status::Live));
    let again = prompt_turns(&s);
    assert!(again.iter().filter(|id| *id == &turn).count() >= 2, "reconnect did not resend {turn}: {again:?}");
}

#[test]
fn a_host_offline_return_resends_a_prompt_still_waiting() {
    let (mut s, host) = prompt_chat();
    s.draft_mut(&host).edit.insert("hello");
    s.composer_send(&host);
    let turn = prompt_turns(&s).pop().expect("a turn id");
    s.prompt_settled(
        CHAT.into(),
        turn.clone(),
        Err(WsError { code: "closed".into(), message: "host going away".into(), details: None }),
    );
    s.apply(Output::Status(Status::HostOffline));
    let (fired, _) = s.fire_retries(s.now + 2.0);
    assert!(fired, "the timer still runs while the host is offline");
    let held = prompt_turns(&s);
    assert_eq!(held.iter().filter(|id| *id == &turn).count(), 1, "a resend went out while the host was offline: {held:?}");
    s.apply(Output::Status(Status::Connecting));
    s.apply(Output::Status(Status::Live));
    let again = prompt_turns(&s);
    assert!(again.iter().filter(|id| *id == &turn).count() >= 2, "the host coming back did not resend {turn}: {again:?}");
}

/// The chat before the prompt, as the host's log has it.
fn earlier() -> Vec<WsEvent> {
    vec![
        event(1, WsEventType::UserPrompt, json!({
            "agentId": "agent-1", "sessionId": CHAT, "turnId": "t-0", "content": [{ "type": "text", "text": "ask-0" }]
        })),
        event(2, WsEventType::PromptComplete, json!({
            "agentId": "agent-1", "sessionId": CHAT, "turnId": "t-0", "stopReason": "end_turn"
        })),
    ]
}

#[test]
fn a_snapshot_without_a_prompt_that_waits_keeps_its_message_and_turn() {
    for lost in [false, true] {
        let (mut s, host) = prompt_chat();
        s.draft_mut(&host).edit.insert("hello");
        s.composer_send(&host);
        let turn = prompt_turns(&s).pop().expect("a turn id");
        if lost {
            let closed = WsError { code: "closed".into(), message: String::new(), details: None };
            s.prompt_settled(CHAT.into(), turn.clone(), Err(closed));
        }
        s.apply(Output::Snapshot(snapshot(earlier(), 2)));
        assert_eq!(text_of(&s), "ask-0\nhello", "lost {lost}");
        assert!(s.session.chat.acp.sessions[CHAT].active_turn, "the prompt still waits: lost {lost}");

        let refused = WsError { code: "refused".into(), message: "no".into(), details: None };
        s.prompt_settled(CHAT.into(), turn, Err(refused));
        assert!(text_of(&s).contains("hello"), "a refused prompt can be read and sent again: {}", text_of(&s));
        assert!(!s.session.chat.acp.sessions[CHAT].active_turn);
    }
}

#[test]
fn a_prompt_that_failed_after_the_host_logged_it_shows_once() {
    let (mut s, host) = prompt_chat();
    s.draft_mut(&host).edit.insert("hello");
    s.composer_send(&host);
    let turn = prompt_turns(&s).pop().expect("a turn id");
    let failed = WsError { code: "failed".into(), message: "no".into(), details: None };
    s.prompt_settled(CHAT.into(), turn.clone(), Err(failed));
    let mut events = earlier();
    events.push(event(3, WsEventType::UserPrompt, json!({
        "agentId": "agent-1", "sessionId": CHAT, "turnId": turn, "content": [{ "type": "text", "text": "hello" }]
    })));
    s.apply(Output::Snapshot(snapshot(events, 3)));
    assert_eq!(text_of(&s), "ask-0\nhello");
}

#[test]
fn an_old_turn_of_another_device_does_not_end_the_one_that_runs() {
    let ask = |seq: u64, turn: &str| {
        event(seq, WsEventType::UserPrompt, json!({
            "agentId": "agent-1", "sessionId": CHAT, "turnId": turn, "content": [{ "type": "text", "text": turn }]
        }))
    };
    let (mut s, _) = prompt_chat();
    s.apply(Output::Event(ask(1, "theirs-1")));
    let over = event(2, WsEventType::PromptComplete, json!({
        "agentId": "agent-1", "sessionId": CHAT, "turnId": "theirs-1", "stopReason": "end_turn"
    }));
    s.apply(Output::Snapshot(snapshot(vec![ask(1, "theirs-1"), over, ask(3, "theirs-2")], 3)));
    s.flush_chat();
    assert!(s.session.chat.acp.sessions[CHAT].active_turn, "theirs-2 still runs");
}

fn over(seq: u64, turn: &str, reason: &str) -> WsEvent {
    event(seq, WsEventType::PromptComplete, json!({ "agentId": "agent-1", "sessionId": CHAT, "turnId": turn, "stopReason": reason }))
}

#[test]
fn a_refused_prompt_that_stays_last_keeps_its_error() {
    let (mut s, host) = prompt_chat();
    s.draft_mut(&host).edit.insert("hello");
    s.composer_send(&host);
    let turn = prompt_turns(&s).pop().expect("a turn id");
    let refused = WsError { code: "refused".into(), message: "no".into(), details: None };
    s.prompt_settled(CHAT.into(), turn, Err(refused));
    let error = s.session.chat.acp.sessions[CHAT].last_error.clone();
    assert!(matches!(&error, Some(Some(_))), "{error:?}");
    let mut events = earlier();
    events[1] = over(2, "t-0", "max_tokens");
    s.apply(Output::Snapshot(snapshot(events, 2)));
    assert_eq!(s.session.chat.acp.sessions[CHAT].last_error, error);
}

#[test]
fn a_turn_the_snapshot_ends_takes_its_own_stop_reason() {
    let (mut s, host) = prompt_chat();
    s.draft_mut(&host).edit.insert("hello");
    s.composer_send(&host);
    let turn = prompt_turns(&s).pop().expect("a turn id");
    let ask = |seq: u64, turn: &str| {
        event(seq, WsEventType::UserPrompt, json!({
            "agentId": "agent-1", "sessionId": CHAT, "turnId": turn, "content": [{ "type": "text", "text": turn }]
        }))
    };
    let events = vec![ask(1, &turn), over(2, &turn, "max_tokens"), ask(3, "theirs"), over(4, "theirs", "end_turn")];
    s.apply(Output::Snapshot(snapshot(events, 4)));
    assert_eq!(s.session.chat.acp.turn_end_notices[CHAT]["stopReason"], json!("max_tokens"));

    // The same for a turn of another device that this chat followed.
    let (mut s, _) = prompt_chat();
    s.apply(Output::Event(ask(1, "theirs-1")));
    let events = vec![ask(1, "theirs-1"), over(2, "theirs-1", "max_tokens"), ask(3, "theirs-2"), over(4, "theirs-2", "end_turn")];
    s.apply(Output::Snapshot(snapshot(events, 4)));
    assert!(!s.session.chat.acp.sessions[CHAT].active_turn);
    assert_eq!(s.session.chat.acp.turn_end_notices[CHAT]["stopReason"], json!("max_tokens"));
}

#[test]
fn a_message_to_send_now_waits_for_the_turn_the_snapshot_shows() {
    let ask = |seq: u64, turn: &str| {
        event(seq, WsEventType::UserPrompt, json!({
            "agentId": "agent-1", "sessionId": CHAT, "turnId": turn, "content": [{ "type": "text", "text": turn }]
        }))
    };
    let (mut s, host) = prompt_chat();
    s.draft_mut(&host).edit.insert("first");
    s.composer_send(&host);
    let turn = prompt_turns(&s).pop().expect("a turn id");
    s.prompt_settled(CHAT.into(), turn.clone(), Ok(None));
    s.apply(Output::Event(ask(1, &turn)));
    s.draft_mut(&host).edit.insert("second");
    s.composer_send(&host);
    let queued = s.session.chat.acp.prompt_queues[CHAT][0]["id"].clone();
    s.acp_step(model::acp::Event::SendQueuedPromptNow(CHAT.into(), queued));
    assert_eq!(prompt_turns(&s).len(), 1, "it waits for the turn");

    s.apply(Output::Snapshot(snapshot(vec![ask(1, &turn), over(2, &turn, "end_turn"), ask(3, "theirs")], 3)));
    s.flush_chat();
    assert_eq!(prompt_turns(&s).len(), 1, "theirs still runs");
    assert!(s.session.chat.acp.sessions[CHAT].active_turn);

    s.apply(Output::Event(over(4, "theirs", "end_turn")));
    s.flush_chat();
    assert_eq!(prompt_turns(&s).len(), 2, "now it goes out");
}

#[test]
fn a_turn_the_log_no_longer_has_does_not_keep_the_chat_busy() {
    let (mut s, host) = prompt_chat();
    s.apply(Output::Event(event(1, WsEventType::UserPrompt, json!({
        "agentId": "agent-1", "sessionId": CHAT, "turnId": "theirs", "content": [{ "type": "text", "text": "theirs" }]
    }))));
    s.apply(Output::Snapshot(snapshot(earlier(), 2)));
    assert!(!s.session.chat.acp.sessions[CHAT].active_turn, "the new log has no open turn");
    s.draft_mut(&host).edit.insert("hello");
    s.composer_send(&host);
    let turn = prompt_turns(&s).pop().expect("a turn id");
    let refused = WsError { code: "refused".into(), message: "no".into(), details: None };
    s.prompt_settled(CHAT.into(), turn, Err(refused));
    assert!(!s.session.chat.acp.sessions[CHAT].active_turn);
}

fn said(seq: u64, kind: &str, text: &str) -> WsEvent {
    let content = json!({ "type": "text", "text": text });
    match kind {
        "user" => event(seq, WsEventType::UserPrompt, json!({ "agentId": "agent-1", "sessionId": CHAT, "content": [content] })),
        _ => event(seq, WsEventType::MessageChunk, json!({ "agentId": "agent-1", "sessionId": CHAT, "role": "agent", "content": content })),
    }
}

fn read(seq: u64, id: &str) -> WsEvent {
    event(seq, WsEventType::ToolCall, json!({
        "agentId": "agent-1", "sessionId": CHAT,
        "toolCall": { "toolCallId": id, "title": "Read", "kind": "read", "status": "completed" }
    }))
}

/// A turn whose prompt has no text is the host's own greeting: its reply and its cards are not
/// part of the chat, wherever the transcript comes from.
#[test]
fn a_snapshot_shows_no_turn_whose_prompt_is_blank() {
    let mut s = chat();
    let spliced = json!({ "toolCallId": "switch-splice:card", "seq": 1.0 });
    s.session.chat.acp.tool_calls.insert(CHAT.into(), vec![spliced.as_object().expect("a card").clone()]);
    let events = vec![
        said(1, "user", ""),
        said(2, "agent", "Hello! What shall we do?"),
        read(3, "warm-up"),
        said(4, "user", "read the file"),
        read(5, "asked"),
        said(6, "agent", "Done."),
        said(7, "user", " "),
        read(8, "again"),
        said(9, "agent", "Still here."),
    ];
    s.apply(Output::Snapshot(snapshot(events, 9)));
    assert_eq!(text_of(&s), "splice-keep\nread the file\nDone.");
    let cards: Vec<&str> = s.session.chat.acp.tool_calls[CHAT].iter().filter_map(|c| c.get("toolCallId")?.as_str()).collect();
    assert_eq!(cards, ["switch-splice:card", "asked"]);

    s.apply(Output::Snapshot(snapshot(vec![read(1, "first"), said(2, "user", ""), read(3, "warm-up")], 3)));
    assert_eq!(text_of(&s), "splice-keep");
    assert_eq!(s.session.chat.acp.tool_calls[CHAT].len(), 1, "a chat with nothing but such turns has no cards");
}

/// The chat's first turn is an agent switch's hand-off, which has no bubble of its own.
#[test]
fn the_reply_to_a_hand_off_is_not_hidden_with_the_greeting_before_it() {
    let mut s = chat();
    let summary = "# Conversation handoff\n\nUser asked for a list.";
    let events = vec![said(1, "user", ""), said(2, "agent", "Hello!"), said(3, "user", summary), read(4, "asked"), said(5, "agent", "Here is the list.")];
    s.apply(Output::Snapshot(snapshot(events, 5)));
    assert_eq!(text_of(&s), "splice-keep\nHere is the list.");
    assert_eq!(s.session.chat.acp.tool_calls[CHAT].len(), 1);
    assert!(s.session.chat.acp.messages[CHAT].iter().all(|message| !message.blocks.is_empty()), "the mark is gone");
    s.apply(Output::Event(said(6, "user", summary)));
    assert!(s.session.chat.acp.messages[CHAT].iter().all(|message| !message.blocks.is_empty()), "a live one leaves none");
}

/// The host counts from 1 again in a new log, so a seq says nothing about the old one's.
#[test]
fn a_new_logs_slash_commands_replace_the_ones_of_the_old_log() {
    let mut s = chat();
    s.session.chat.acp.book.history_watermarks.remove(CHAT);
    let first = Cursor { log_epoch: Some("epoch-1".into()), last_seq: 119, head_seq: 119 };
    s.session.chat.follows.sent(&Command::Subscribe { session_id: CHAT.into(), cursor: first });
    let commands = |seq: u64, name: &str| {
        event(seq, WsEventType::CommandsUpdate, json!({ "agentId": "agent-1", "sessionId": CHAT, "availableCommands": [{ "name": name }] }))
    };
    let names = |s: &State| -> Vec<Value> { s.session.chat.acp.commands[CHAT].iter().map(|c| c["name"].clone()).collect() };
    s.apply(Output::Event(commands(120, "old")));
    assert_eq!(names(&s), ["old"]);
    s.apply(Output::Event(commands(90, "older")));
    assert_eq!(names(&s), ["old"], "a late record of the same log");
    let mut new_log = snapshot(vec![commands(3, "new")], 3);
    new_log.log_epoch = "epoch-2".into();
    s.apply(Output::Snapshot(new_log));
    assert_eq!(names(&s), ["new"]);
    s.apply(Output::Event(commands(4, "newer")));
    assert_eq!(names(&s), ["newer"]);
}
