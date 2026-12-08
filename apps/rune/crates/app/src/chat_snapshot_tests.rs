//! A `/ws` snapshot replaces the transcript. Events under the cursor the client
//! held must still land: that cursor belongs to the log the snapshot replaces.

use client::link::Status;
use client::ws::Output;
use model::acp::types::{ChatMessage, Role, SessionStatus};
use serde_json::{Value, json};
use troupe_protocol::ws::{SessionSnapshotEvent, WsError, WsEvent, WsEventType};

use client::ws::Command;
use troupe_protocol::ws::WsRequestType;

use crate::State;
use crate::chat_snapshot::DEGRADED_RECOVERY;
use crate::composer::Host;
use crate::tests::loaded;

const CHAT: &str = "chat-1";

fn chat() -> State {
    let mut s = loaded();
    s.install_new_chat(CHAT, "agent-1");
    s.chat
        .acp
        .book
        .history_watermarks
        .insert(CHAT.into(), 100.0);
    s.chat
        .acp
        .messages
        .get_mut(CHAT)
        .expect("the chat")
        .push(ChatMessage {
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
    s.chat
        .acp
        .messages
        .get_mut(CHAT)
        .expect("the chat")
        .push(ChatMessage {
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
    WsEvent {
        sid: Some(CHAT.into()),
        seq,
        kind,
        payload,
    }
}

fn text_of(s: &State) -> String {
    s.chat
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
        comu_state: None,
    }
}

#[test]
fn a_closed_chat_snapshot_keeps_the_agent_reply() {
    let mut s = chat();
    s.chat.acp.sessions.get_mut(CHAT).expect("the chat").status = SessionStatus::Closed;
    let events = vec![
        event(
            1,
            WsEventType::UserPrompt,
            json!({
                "agentId": "agent-1", "sessionId": CHAT, "turnId": "t-1",
                "content": [{ "type": "text", "text": "Where else is the chat route parsed?" }]
            }),
        ),
        event(
            2,
            WsEventType::MessageChunk,
            json!({
                "agentId": "agent-1", "sessionId": CHAT, "role": "thought",
                "content": { "type": "text", "text": "One more reader." }
            }),
        ),
        event(
            3,
            WsEventType::MessageChunk,
            json!({
                "agentId": "agent-1", "sessionId": CHAT, "role": "agent",
                "content": { "type": "text", "text": "One more place parses it" }
            }),
        ),
        event(
            4,
            WsEventType::PromptComplete,
            json!({
                "agentId": "agent-1", "sessionId": CHAT, "stopReason": "end_turn", "turnId": "t-1"
            }),
        ),
    ];
    s.apply(Output::Snapshot(snapshot(events, 4)));
    let text = text_of(&s);
    assert!(
        text.contains("One more place parses it"),
        "the agent reply was dropped: {text}"
    );
    assert!(
        text.contains("Where else is the chat route parsed?"),
        "the user turn was dropped: {text}"
    );
    assert_eq!(s.chat.acp.sessions[CHAT].status, SessionStatus::Closed);
    assert!(
        s.chat.acp.sessions[CHAT].replaying().is_none(),
        "the replay window stays closed"
    );
}

#[test]
fn a_snapshot_installs_every_event_under_the_old_watermark() {
    let mut s = chat();
    // Seq 1..4 sit under the watermark 100 the payload install left. A replay
    // that trusts that watermark drops them. The snapshot is the new log.
    let events = vec![
        event(
            2,
            WsEventType::MessageChunk,
            json!({
                "agentId": "agent-1", "sessionId": CHAT, "role": "agent",
                "content": { "type": "text", "text": "alpha-gap" }
            }),
        ),
        event(
            1,
            WsEventType::UserPrompt,
            json!({
                "agentId": "agent-1", "sessionId": CHAT, "turnId": "t-gap",
                "content": [{ "type": "text", "text": "ask-gap" }]
            }),
        ),
        event(
            3,
            WsEventType::ToolCall,
            json!({
                "agentId": "agent-1", "sessionId": CHAT,
                "toolCall": { "toolCallId": "tool-gap", "title": "Read the file", "kind": "read", "status": "completed" }
            }),
        ),
        event(
            4,
            WsEventType::MessageChunk,
            json!({
                "agentId": "agent-1", "sessionId": CHAT, "role": "agent",
                "content": { "type": "text", "text": "beta-gap" }
            }),
        ),
        event(
            4,
            WsEventType::PlanUpdate,
            json!({
                "sessionId": CHAT,
                "plan": { "entries": [{ "content": "plan-gap", "status": "in_progress" }] }
            }),
        ),
    ];
    s.apply(Output::Snapshot(snapshot(events, 4)));

    let text = text_of(&s);
    for part in ["ask-gap", "alpha-gap", "beta-gap", "splice-keep"] {
        assert!(text.contains(part), "{part} missing from {text}");
    }
    assert!(
        !text.contains("stale-before"),
        "the replaced log stays: {text}"
    );
    let tools = s
        .chat
        .acp
        .tool_calls
        .get(CHAT)
        .map(Vec::as_slice)
        .unwrap_or_default();
    assert!(
        tools
            .iter()
            .any(|call| call.get("toolCallId").and_then(Value::as_str) == Some("tool-gap")),
        "tool call dropped: {tools:?}"
    );
    let plan = s
        .chat
        .acp
        .plans
        .get(CHAT)
        .map(Vec::as_slice)
        .unwrap_or_default();
    assert!(
        plan.iter()
            .any(|entry| entry.text("content") == Some("plan-gap")),
        "plan dropped: {plan:?}"
    );
    assert!(
        s.chat.acp.sessions[CHAT].active_turn,
        "the snapshot ends on an open turn"
    );
    assert_eq!(s.chat.acp.book.history_watermarks.get(CHAT), Some(&4.0));

    s.apply(Output::Event(event(
        4,
        WsEventType::MessageChunk,
        json!({
            "agentId": "agent-1", "sessionId": CHAT, "role": "agent",
            "content": { "type": "text", "text": "covered-live" }
        }),
    )));
    s.apply(Output::Event(event(
        5,
        WsEventType::MessageChunk,
        json!({
            "agentId": "agent-1", "sessionId": CHAT, "role": "agent",
            "content": { "type": "text", "text": "live-after" }
        }),
    )));
    let text = text_of(&s);
    assert!(
        !text.contains("covered-live"),
        "a seq the snapshot covers was applied again: {text}"
    );
    assert!(
        text.contains("live-after"),
        "a seq past the snapshot was dropped: {text}"
    );
    assert_eq!(
        text.matches("alpha-gap").count(),
        1,
        "alpha-gap was duplicated: {text}"
    );
    assert_eq!(
        text.matches("beta-gap").count(),
        1,
        "beta-gap was duplicated: {text}"
    );
}

#[test]
fn a_snapshot_that_ends_the_turn_clears_it_and_a_live_only_loss_says_so() {
    let mut s = chat();
    let events = vec![
        event(
            1,
            WsEventType::UserPrompt,
            json!({
                "agentId": "agent-1", "sessionId": CHAT, "turnId": "t-done",
                "content": [{ "type": "text", "text": "ask-done" }]
            }),
        ),
        event(
            2,
            WsEventType::PromptComplete,
            json!({
                "agentId": "agent-1", "sessionId": CHAT, "turnId": "t-done", "stopReason": "end_turn"
            }),
        ),
    ];
    s.apply(Output::Snapshot(snapshot(events, 2)));
    assert!(text_of(&s).contains("ask-done"));
    assert!(
        !s.chat.acp.sessions[CHAT].active_turn,
        "prompt_complete left the turn open"
    );

    s.apply(Output::Degraded {
        session_id: CHAT.into(),
    });
    assert_eq!(
        s.chat.acp.sessions[CHAT]
            .last_error
            .clone()
            .flatten()
            .as_deref(),
        Some(DEGRADED_RECOVERY)
    );
    s.apply(Output::Snapshot(snapshot(Vec::new(), 2)));
    assert_eq!(
        s.chat.acp.sessions[CHAT].last_error.clone().flatten(),
        None,
        "a later snapshot clears the live-only note"
    );

    let lost = WsError {
        code: "not_found".into(),
        message: "session snapshot not found".into(),
        details: None,
    };
    s.apply(Output::SessionLost {
        session_id: CHAT.into(),
        error: lost,
    });
    let shown = s.chat.acp.sessions[CHAT]
        .last_error
        .clone()
        .flatten()
        .unwrap_or_default();
    assert!(
        shown.contains("session snapshot not found"),
        "session lost left no note: {shown}"
    );
}

fn prompt_chat() -> (State, Host) {
    let mut s = loaded();
    s.install_new_chat(CHAT, "agent-1");
    (s, Host::Chat(CHAT.into()))
}

fn prompt_turns(s: &State) -> Vec<String> {
    s.sync
        .sent
        .iter()
        .filter_map(|command| match command {
            Command::Call {
                kind: WsRequestType::SendPrompt,
                payload,
                ..
            } => payload
                .get("turnId")
                .and_then(Value::as_str)
                .map(str::to_owned),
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
        Err(WsError {
            code: "closed".into(),
            message: "socket dropped".into(),
            details: None,
        }),
    );
    assert!(
        s.chat.acp.sessions[CHAT].active_turn,
        "an uncertain prompt must keep the turn open"
    );
    assert!(
        s.chat.acp.prompt_command_states.contains_key(CHAT),
        "the prompt never entered reconcile"
    );
    assert!(
        s.toasts.visible().is_empty(),
        "a lost reply is not a refusal"
    );
    let (fired, _) = s.fire_retries(s.now + 2.0);
    assert!(fired, "the resend timer did not run");
    let again = prompt_turns(&s);
    assert_eq!(
        again.iter().filter(|id| *id == &turn).count(),
        2,
        "the same turn was not resent: {again:?}"
    );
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
        Err(WsError {
            code: "closed".into(),
            message: "socket dropped".into(),
            details: None,
        }),
    );
    s.apply(Output::Status(Status::Reconnecting {
        tries: 1,
        delay_s: 1.0,
    }));
    let (fired, _) = s.fire_retries(s.now + 2.0);
    assert!(fired, "the timer still runs, so it can wait for the link");
    let sent = prompt_turns(&s);
    assert_eq!(
        sent.iter().filter(|id| *id == &turn).count(),
        1,
        "a resend went out while the link was down: {sent:?}"
    );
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
        Err(WsError {
            code: "timeout".into(),
            message: "timed out".into(),
            details: None,
        }),
    );
    s.apply(Output::Status(Status::Reconnecting {
        tries: 1,
        delay_s: 1.0,
    }));
    s.apply(Output::Status(Status::Live));
    let again = prompt_turns(&s);
    assert!(
        again.iter().filter(|id| *id == &turn).count() >= 2,
        "reconnect did not resend {turn}: {again:?}"
    );
}
