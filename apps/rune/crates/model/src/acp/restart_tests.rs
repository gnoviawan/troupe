use serde_json::{Value, json};

use super::agent_commands::Killer;
use super::transcript::UserPromptEvent;
use super::window::PayloadRead;
use super::types::{ChatMessage, Role, SessionStatus};
use super::{Effect, Env, Event, OpenHistoryOptions, OpenHistoryRequest, State, reload_confirm_text, step};
use crate::Ids;

struct Counter(u32);

impl Ids for Counter {
    fn next_id(&mut self) -> String {
        self.0 += 1;
        format!("id{}", self.0)
    }
}

fn session(id: &str, agent: &str, extra: Value) -> Value {
    let mut session = json!({
        "id": id,
        "agentId": agent,
        "status": "active",
        "title": null,
        "activeTurn": false,
        "openTurnId": null,
        "lastError": null,
    });
    session.as_object_mut().expect("an object").extend(extra.as_object().cloned().unwrap_or_default());
    session
}

fn state(sessions: Value) -> State {
    let mut value = serde_json::to_value(State::default()).expect("a state");
    value["sessions"] = sessions;
    value["messages"] = json!({
        "s1": [{ "id": "turn:t0", "role": "user", "blocks": [{ "type": "text", "text": "hello" }], "streaming": false, "timestamp": 1.0 }]
    });
    value["agents"] = json!({ "agent-1": { "capabilities": { "loadSession": true } } });
    serde_json::from_value(value).expect("a state")
}

fn run(state: &mut State, event: Event) -> Vec<Effect> {
    let mut ids = Counter(0);
    let mut env = Env { now: 1_000.0, ids: &mut ids, server_history: true };
    step(state, event, &mut env)
}

fn kill(effects: &[Effect]) -> Option<Effect> {
    effects.iter().find(|e| matches!(e, Effect::KillAgent { by: Killer::Restart(_), .. })).cloned()
}

fn reads_history(effects: &[Effect], id: &str) -> bool {
    effects.iter().any(|e| matches!(e, Effect::ReadSessionPayload { session_id, read: PayloadRead::History(_) | PayloadRead::HistoryTail(_) } if session_id == id))
}

fn toast(effects: &[Effect]) -> Option<&str> {
    effects.iter().find_map(|e| match e {
        Effect::Toast { message, .. } => Some(message.as_str()),
        _ => None,
    })
}

#[test]
fn the_confirm_names_what_a_reload_stops() {
    assert_eq!(
        reload_confirm_text(1, 0),
        "1 background agent is still running. A reload starts a new agent process, and the running agents stop. Their reports do not come back to this chat."
    );
    assert_eq!(
        reload_confirm_text(0, 2),
        "2 commands are still running in the background. A reload starts a new agent process, and the commands stop. Their output does not come back to this chat."
    );
    assert_eq!(
        reload_confirm_text(2, 1),
        "2 background agents and 1 command are still running. A reload starts a new agent process, and they stop. Their results do not come back to this chat."
    );
}

#[test]
fn reload_is_blocked_with_its_reason() {
    let mut s = state(json!({
        "s1": session("s1", "agent-1", json!({})),
        "busy": session("busy", "agent-1", json!({ "activeTurn": true })),
        "gone": session("gone", "agent-1", json!({ "status": "closed" })),
    }));
    assert_eq!(s.reload_blocked_reason("s1"), None);
    assert_eq!(s.reload_blocked_reason("nope"), Some("This chat is not open."));
    assert_eq!(s.reload_blocked_reason("gone"), Some("This chat is not ready to reload."));
    assert_eq!(s.reload_blocked_reason("busy"), Some("Wait until this reply finishes."));
    s.agents.insert("agent-1".into(), json!({ "capabilities": { "loadSession": false } }));
    assert_eq!(
        s.reload_blocked_reason("s1"),
        Some("This agent cannot reload a chat. Open a new chat to use the new settings.")
    );
}

#[test]
fn a_reload_stops_a_lone_process_then_reopens_the_chat_on_a_new_one() {
    let mut s = state(json!({ "s1": session("s1", "agent-1", json!({ "lastError": "Error: boom" })) }));
    let fx = run(&mut s, Event::ReloadChat("s1".into()));
    let kill = kill(&fx).expect("the lone process stops");
    assert!(s.is_reloading("s1"));
    assert_eq!(s.reload_blocked_reason("s1"), Some("This chat is reloading."));
    let fx = run(&mut s, Event::AgentCommandDone(kill, Value::Null));
    assert!(reads_history(&fx, "s1"), "the chat reopens from its history: {fx:?}");
    let session = &s.sessions["s1"];
    assert_eq!(session.status, SessionStatus::Closed);
    assert_eq!(session.last_error, Some(None), "the reload clears the old error");
    assert_eq!(s.messages["s1"].len(), 1, "the transcript stays");
    assert!(s.history_opening("s1"));
}

#[test]
fn a_reload_beside_other_chats_closes_only_this_chat_and_keeps_the_transcript() {
    let mut s = state(json!({
        "s1": session("s1", "agent-1", json!({})),
        "s2": session("s2", "agent-1", json!({})),
    }));
    let fx = run(&mut s, Event::ReloadChat("s1".into()));
    assert!(kill(&fx).is_none(), "the shared process keeps running");
    let close = fx.iter().find(|e| matches!(e, Effect::CloseAgentSession { session_id, .. } if session_id == "s1")).cloned().expect("a close");
    // The old process announces the close before the command answers.
    let closed = serde_json::from_value(json!({ "_onSessionClosed": { "sessionId": "s1", "agentId": "agent-1" } })).expect("an event");
    let fx = run(&mut s, closed);
    assert!(!fx.iter().any(|e| matches!(e, Effect::DropSessionTranscript { .. })), "the reload keeps the transcript: {fx:?}");
    let fx = run(&mut s, Event::SessionCommandFailed(close, "no session/close".into()));
    assert!(reads_history(&fx, "s1"), "a failed close still reopens: {fx:?}");
    assert_eq!(s.messages["s1"].len(), 1);
    assert_eq!(s.sessions["s2"].status, SessionStatus::Active);
}

#[test]
fn a_reload_whose_kill_fails_says_why_and_ends() {
    let mut s = state(json!({ "s1": session("s1", "agent-1", json!({})) }));
    let fx = run(&mut s, Event::ReloadChat("s1".into()));
    let kill = kill(&fx).expect("a kill");
    let fx = run(&mut s, Event::AgentCommandFailed(kill, "the host refused".into(), None));
    assert_eq!(toast(&fx), Some("the host refused"));
    assert!(!s.is_reloading("s1"));
    assert!(!reads_history(&fx, "s1"));
}

#[test]
fn a_blocked_reload_only_says_why() {
    let mut s = state(json!({ "s1": session("s1", "agent-1", json!({ "activeTurn": true })) }));
    let fx = run(&mut s, Event::ReloadChat("s1".into()));
    assert_eq!(toast(&fx), Some("Wait until this reply finishes."));
    assert!(kill(&fx).is_none());
}

#[test]
fn a_stopped_chat_retry_reopens_then_resends_its_last_prompt_without_a_second_bubble() {
    let mut s = state(json!({ "s1": session("s1", "agent-1", json!({ "status": "closed", "lastError": "Error: crashed" })) }));
    s.prompt_queues.insert("s1".into(), vec![json!({ "id": "q1", "blocks": [{ "type": "text", "text": "later" }] })]);
    let fx = run(&mut s, Event::RetryCrashedSession("s1".into(), None));
    assert!(kill(&fx).is_none(), "a stopped chat has no process to release");
    assert!(reads_history(&fx, "s1"));
    assert!(s.is_retrying_crashed("s1"));
    assert!(s.suppress_queue_flush.contains_key("s1"), "the queue waits behind the resend");
    let again = run(&mut s, Event::RetryCrashedSession("s1".into(), None));
    assert!(!reads_history(&again, "s1"), "a second Retry while one runs does nothing");

    // The reopen came back live.
    s.sessions.get_mut("s1").expect("the chat").status = SessionStatus::Active;
    let restart = s.book.restarts_for_test("s1");
    s.book.restarts.done.push((restart, None));
    let mut ids = Counter(0);
    let mut env = Env { now: 2_000.0, ids: &mut ids, server_history: true };
    let mut fx = Vec::new();
    s.after_restarts(&mut env, &mut fx);
    let dispatched = fx.iter().find_map(|e| match e {
        Effect::DispatchPrompt { blocks, display_blocks, .. } => Some((blocks.clone(), display_blocks.clone())),
        _ => None,
    });
    let hello = vec![json!({ "type": "text", "text": "hello" })];
    assert_eq!(dispatched, Some((hello.clone(), Some(hello))), "the last prompt goes again: {fx:?}");
    assert_eq!(s.messages["s1"].len(), 1, "no second bubble");
    assert!(!s.suppress_queue_flush.contains_key("s1"));
    assert_eq!(s.prompt_queues["s1"].len(), 1, "the queued prompt waits for the resent turn");
    assert!(!s.is_retrying_crashed("s1"));
}

#[test]
fn a_failed_retry_says_so_and_sends_nothing() {
    let mut s = state(json!({ "s1": session("s1", "agent-1", json!({ "status": "error" })) }));
    run(&mut s, Event::RetryCrashedSession("s1".into(), None));
    let restart = s.book.restarts_for_test("s1");
    s.book.restarts.done.push((restart, Some(super::host_error::HostError::new("spawn failed".into(), None))));
    let mut ids = Counter(0);
    let mut env = Env { now: 2_000.0, ids: &mut ids, server_history: true };
    let mut fx = Vec::new();
    s.after_restarts(&mut env, &mut fx);
    assert_eq!(toast(&fx), Some("Could not retry. Try again."));
    assert!(!fx.iter().any(|e| matches!(e, Effect::DispatchPrompt { .. })));
}

#[test]
fn a_retry_of_a_chat_another_device_runs_opens_it_there_and_sends_nothing() {
    for pressed_late in [false, true] {
        let mut s = state(json!({ "s1": session("s1", "agent-1", json!({ "status": "closed", "lastError": "Error: crashed" })) }));
        s.agent_configs.push(serde_json::from_value(json!({ "id": "config", "name": "Agent", "command": "agent", "args": [] })).expect("a config"));
        let take = |fx: Vec<Effect>, wanted: fn(&Effect) -> bool| fx.into_iter().find(wanted).expect("the next call of the open");
        let read = |e: &Effect| matches!(e, Effect::ReadSessionPayload { .. });
        let payload = json!({
            "metadata": { "id": "s1", "agentId": "agent-1", "agentConfigId": "config", "cwd": "/work", "lastSeq": 1 },
            "messages": [{ "id": "turn:t0", "role": "user", "seq": 1, "timestamp": 1, "streaming": false, "blocks": [{ "type": "text", "text": "hello" }] }],
            "toolCalls": []
        });
        s.agent_status.insert("phone".into(), json!("connected"));
        let retry = || Event::RetryCrashedSession("s1".into(), None);
        let forced = OpenHistoryOptions { force_new_agent: true, ..Default::default() };
        let open = Event::OpenHistorySession(OpenHistoryRequest("s1".into(), Some(forced), 7));
        let fx = run(&mut s, if pressed_late { open } else { retry() });
        let fx = run(&mut s, Event::SessionPayloadRead(take(fx, read), Ok(Some(payload))));
        let started = json!({ "agentId": "fresh", "capabilities": { "sessionCapabilities": { "resume": {} } } });
        let fx = run(&mut s, Event::AgentCommandDone(take(fx, |e| matches!(e, Effect::SpawnAgent { .. })), started));
        let resume = take(fx, |e| matches!(e, Effect::ResumeSession { .. }));
        let refusal = "ACP_SESSION_OWNED_BY_OTHER: session s1 is owned by live agent phone with a turn in flight";
        if pressed_late {
            run(&mut s, retry());
        }
        let fx = run(&mut s, Event::AgentCommandFailed(resume, refusal.into(), Some("session_owned_by_other".into())));

        assert_eq!(s.sessions["s1"].agent_id, "phone");
        assert_eq!(s.sessions["s1"].status, SessionStatus::Active);
        assert!(dispatched(&fx).is_none(), "the phone's prompt does not run again: {fx:?}");
        assert_eq!(toast(&fx), Some("Could not retry. Try again."));
        assert!(!s.is_retrying_crashed("s1"));
        assert!(!s.suppress_queue_flush.contains_key("s1"), "the queue goes on");
    }
}

/// The refusal names an agent this client never heard of, so the open asks the host again.
#[test]
fn a_retry_pressed_while_a_refused_open_asks_again_sends_nothing() {
    let mut s = state(json!({ "s1": session("s1", "agent-1", json!({ "status": "closed", "lastError": "Error: crashed" })) }));
    s.agent_configs.push(serde_json::from_value(json!({ "id": "config", "name": "Agent", "command": "agent", "args": [] })).expect("a config"));
    let take = |fx: Vec<Effect>, wanted: fn(&Effect) -> bool| fx.into_iter().find(wanted).expect("the next call of the open");
    let read = |e: &Effect| matches!(e, Effect::ReadSessionPayload { .. });
    let list = |e: &Effect| matches!(e, Effect::ListHostAgents { .. });
    let payload = json!({
        "metadata": { "id": "s1", "agentId": "agent-1", "agentConfigId": "config", "cwd": "/work", "lastSeq": 1 },
        "messages": [{ "id": "turn:t0", "role": "user", "seq": 1, "timestamp": 1, "streaming": false, "blocks": [{ "type": "text", "text": "hello" }] }],
        "toolCalls": []
    });
    let fx = run(&mut s, Event::OpenHistorySession(OpenHistoryRequest("s1".into(), None, 7)));
    let fx = run(&mut s, Event::SessionPayloadRead(take(fx, read), Ok(Some(payload.clone()))));
    let fx = run(&mut s, Event::AgentCommandDone(take(fx, list), json!([])));
    let started = json!({ "agentId": "fresh", "capabilities": { "sessionCapabilities": { "resume": {} } } });
    let fx = run(&mut s, Event::AgentCommandDone(take(fx, |e| matches!(e, Effect::SpawnAgent { .. })), started));
    let resume = take(fx, |e| matches!(e, Effect::ResumeSession { .. }));
    run(&mut s, Event::RetryCrashedSession("s1".into(), None));
    let refusal = "ACP_SESSION_OWNED_BY_OTHER: session s1 is owned by live agent phone with a turn in flight";
    let fx = run(&mut s, Event::AgentCommandFailed(resume, refusal.into(), Some("session_owned_by_other".into())));
    let fx = run(&mut s, Event::SessionPayloadRead(take(fx, read), Ok(Some(payload))));
    let fx = run(&mut s, Event::AgentCommandDone(take(fx, list), json!([{ "id": "phone", "configId": "config", "ownsSession": ["s1"] }])));

    assert_eq!((s.sessions["s1"].agent_id.as_str(), s.sessions["s1"].status), ("phone", SessionStatus::Active));
    assert!(dispatched(&fx).is_none(), "the phone's prompt does not run again: {fx:?}");
    assert_eq!(toast(&fx), Some("Could not retry. Try again."));
}

#[test]
fn a_retry_that_ends_on_a_running_turn_sends_nothing() {
    let mut s = state(json!({ "s1": session("s1", "agent-1", json!({ "status": "closed", "lastError": "Error: crashed" })) }));
    s.agent_configs.push(serde_json::from_value(json!({ "id": "config", "name": "Agent", "command": "agent", "args": [] })).expect("a config"));
    let take = |fx: Vec<Effect>, wanted: fn(&Effect) -> bool| fx.into_iter().find(wanted).expect("the next call of the open");
    let fx = run(&mut s, Event::RetryCrashedSession("s1".into(), None));
    let payload = json!({
        "metadata": { "id": "s1", "agentId": "agent-1", "agentConfigId": "config", "cwd": "/work", "lastSeq": 1 },
        "messages": [{ "id": "m1", "role": "user", "seq": 1, "timestamp": 1, "streaming": false, "blocks": [{ "type": "text", "text": "hello" }] }],
        "toolCalls": []
    });
    let read = take(fx, |e| matches!(e, Effect::ReadSessionPayload { .. }));
    let fx = run(&mut s, Event::SessionPayloadRead(read, Ok(Some(payload))));
    let started = json!({ "agentId": "fresh", "capabilities": { "sessionCapabilities": { "resume": {} } } });
    let fx = run(&mut s, Event::AgentCommandDone(take(fx, |e| matches!(e, Effect::SpawnAgent { .. })), started));
    let resume = take(fx, |e| matches!(e, Effect::ResumeSession { .. }));
    let fx = run(&mut s, Event::AgentCommandFailed(resume, "ACP_REOPEN_TURN_ACTIVE: a turn is running".into(), None));

    assert!(s.sessions["s1"].active_turn);
    assert!(dispatched(&fx).is_none(), "{fx:?}");
    assert_eq!(toast(&fx), Some("Could not retry. Try again."));
}

#[test]
fn a_retired_agent_is_released_before_the_retry() {
    let mut s = state(json!({ "s1": session("s1", "agent-1", json!({})) }));
    s.agent_status.insert("agent-1".into(), json!("error"));
    let fx = run(&mut s, Event::RetryCrashedSession("s1".into(), None));
    let kill = kill(&fx).expect("the retired process stops first");
    let fx = run(&mut s, Event::AgentCommandFailed(kill, "already gone".into(), None));
    assert!(reads_history(&fx, "s1"), "a Retry goes on when the kill fails: {fx:?}");
}

#[test]
fn background_work_is_counted_for_the_confirm() {
    let s = state(json!({
        "s1": session("s1", "agent-1", json!({ "backgroundCommands": { "agentId": "agent-1", "commands": [{ "state": "running" }, { "state": "running" }, { "state": "done" }] } })),
    }));
    assert_eq!(s.reload_background_work("s1"), (0, 2));
}

/// Reopens the retrying chat live and finishes its restart, returning the step's effects.
fn finish_retry(s: &mut State) -> Vec<Effect> {
    s.sessions.get_mut("s1").expect("the chat").status = SessionStatus::Active;
    let restart = s.book.restarts_for_test("s1");
    s.book.restarts.done.push((restart, None));
    let mut ids = Counter(0);
    let mut env = Env { now: 2_000.0, ids: &mut ids, server_history: true };
    let mut fx = Vec::new();
    s.after_restarts(&mut env, &mut fx);
    fx
}

fn dispatched(fx: &[Effect]) -> Option<(String, Vec<Value>, Option<Vec<Value>>)> {
    fx.iter().find_map(|e| match e {
        Effect::DispatchPrompt { turn_id, blocks, display_blocks, .. } => Some((turn_id.clone(), blocks.clone(), display_blocks.clone())),
        _ => None,
    })
}

#[test]
fn a_retry_sends_the_wire_its_client_built_for_the_last_prompt() {
    let hello = vec![json!({ "type": "text", "text": "hello" })];
    let wire = vec![json!({ "type": "text", "text": "hello (a.rs)" }), json!({ "type": "resource_link", "uri": "file:///a.rs" })];
    let mut s = state(json!({ "s1": session("s1", "agent-1", json!({ "status": "closed", "lastError": "Error: crashed" })) }));
    let retry = super::RetryWire { display: hello.clone(), wire: wire.clone() };
    run(&mut s, Event::RetryCrashedSession("s1".into(), Some(retry)));
    let (_, blocks, display) = dispatched(&finish_retry(&mut s)).expect("the resend");
    assert_eq!((blocks, display), (wire, Some(hello.clone())));

    // A wire built for another prompt is not used: the last prompt's blocks go as they are.
    let mut s = state(json!({ "s1": session("s1", "agent-1", json!({ "status": "closed", "lastError": "Error: crashed" })) }));
    let stale = super::RetryWire { display: vec![json!({ "type": "text", "text": "older" })], wire: vec![json!({ "type": "text", "text": "older" })] };
    run(&mut s, Event::RetryCrashedSession("s1".into(), Some(stale)));
    let (_, blocks, display) = dispatched(&finish_retry(&mut s)).expect("the resend");
    assert_eq!((blocks, display), (hello.clone(), Some(hello)));
}

fn prompt(id: &str, text: &str) -> ChatMessage {
    let blocks = json!([{ "type": "text", "text": text }]);
    serde_json::from_value(json!({ "id": id, "role": "user", "blocks": blocks, "streaming": false, "timestamp": 1.0 })).expect("a prompt")
}

fn shown(s: &State) -> Vec<(&str, &str)> {
    s.messages["s1"].iter().map(|m| (m.id.as_str(), m.blocks[0]["text"].as_str().unwrap_or_default())).collect()
}

#[test]
fn a_retry_sends_the_prompt_that_failed_when_a_full_disk_kept_it_out_of_the_history() {
    let mut s = state(json!({ "s1": session("s1", "agent-1", json!({ "status": "closed", "lastError": "Error: crashed" })) }));
    s.messages.get_mut("s1").expect("the chat").push(prompt("turn:t1", "and now this"));
    let failed = vec![json!({ "type": "text", "text": "and now this" })];
    let wire = vec![json!({ "type": "text", "text": "and now this (a.rs)" })];
    let retry = super::RetryWire { display: failed.clone(), wire: wire.clone() };
    run(&mut s, Event::RetryCrashedSession("s1".into(), Some(retry)));
    // The chat reopens with its saved history, which ends on the older prompt.
    s.messages.insert("s1".into(), vec![prompt("turn:t0", "hello")]);

    let (turn_id, blocks, display) = dispatched(&finish_retry(&mut s)).expect("the resend");
    assert_eq!((blocks, display), (wire, Some(failed)));
    assert_eq!(shown(&s), [("turn:t0", "hello"), (format!("turn:{turn_id}").as_str(), "and now this")]);
}

/// The end of a Retry of a chat that showed `before` and reopens with `saved`.
fn retried(before: Vec<ChatMessage>, saved: Vec<ChatMessage>) -> (State, Vec<Effect>) {
    let mut s = state(json!({ "s1": session("s1", "agent-1", json!({ "status": "closed", "lastError": "Error: crashed" })) }));
    s.messages.insert("s1".into(), before);
    run(&mut s, Event::RetryCrashedSession("s1".into(), None));
    s.messages.insert("s1".into(), saved);
    let fx = finish_retry(&mut s);
    (s, fx)
}

#[test]
fn a_retry_sends_nothing_when_the_chat_went_on_after_the_failed_prompt() {
    let first = prompt("turn:t0", "hello");
    let failed = prompt("turn:t1", "and now this");
    let phone = prompt("turn:p1", "from the phone");
    // The failed prompt is saved, was never saved, or is older than the tail the chat reopens with.
    for saved in [vec![first.clone(), failed.clone(), phone.clone()], vec![first.clone(), phone.clone()], vec![phone.clone()]] {
        let (s, fx) = retried(vec![first.clone(), failed.clone()], saved.clone());
        assert!(dispatched(&fx).is_none(), "{fx:?}");
        assert_eq!(toast(&fx), Some("Could not retry. Try again."));
        assert_eq!(s.messages["s1"], saved);
        assert!(!s.suppress_queue_flush.contains_key("s1"), "the queue goes on");
    }
}

/// A prompt that this client did not send reaches it.
fn prompt_arrives(s: &mut State, turn_id: &str, block: Value) {
    let event = UserPromptEvent { session_id: "s1".into(), turn_id: Some(turn_id.into()), content: Some(vec![block]), knows: None, via: None };
    run(s, Event::UserPrompt(event, None));
}

fn from_the_phone() -> Value {
    json!({ "type": "text", "text": "from the phone" })
}

/// What the host sends when a subagent reports back.
fn subagent_report() -> Value {
    let item = json!({ "kind": "settled", "runId": "r1", "title": "T", "agentName": "A", "state": "completed" });
    json!({ "type": "text", "text": "wake", "_meta": { "troupe.dev/subagentUpdate": { "version": 1, "items": [item] } } })
}

/// The chat stops, and another device goes on with it.
fn continued_elsewhere() -> State {
    let mut s = state(json!({ "s1": session("s1", "agent-1", json!({ "status": "error", "lastError": "Error: crashed" })) }));
    prompt_arrives(&mut s, "p1", from_the_phone());
    assert_eq!(shown(&s), [("turn:t0", "hello"), ("turn:p1", "from the phone")]);
    s
}

/// The chat stops again; its Retry reopens it with `saved`.
fn retry_again(s: &mut State, saved: Vec<ChatMessage>) -> Vec<Effect> {
    s.sessions.get_mut("s1").expect("the chat").status = SessionStatus::Error;
    run(s, Event::RetryCrashedSession("s1".into(), None));
    s.messages.insert("s1".into(), saved);
    finish_retry(s)
}

#[test]
fn a_retry_does_not_run_a_prompt_that_another_device_sent_while_the_chat_was_stopped() {
    let mut s = continued_elsewhere();
    run(&mut s, Event::RetryCrashedSession("s1".into(), None));

    let fx = finish_retry(&mut s);
    assert!(dispatched(&fx).is_none(), "{fx:?}");
    assert_eq!(toast(&fx), Some("Could not retry. Try again."));
}

/// The app opens a stopped chat again when a turn begins in it, and follows that turn.
#[test]
fn a_retry_sends_the_prompt_of_another_device_whose_turn_was_followed_here() {
    let mut s = continued_elsewhere();
    let take = |fx: Vec<Effect>, wanted: fn(&Effect) -> bool| fx.into_iter().find(wanted).expect("the next call of the open");
    let saved = s.messages["s1"].clone();
    let payload = json!({
        "metadata": { "id": "s1", "agentId": "agent-1", "agentConfigId": "config", "cwd": "/work", "lastSeq": 2, "turnActive": true },
        "messages": saved, "toolCalls": []
    });
    let attach = OpenHistoryOptions { attach_only: true, ..Default::default() };
    let fx = run(&mut s, Event::OpenHistorySession(OpenHistoryRequest("s1".into(), Some(attach), 7)));
    let fx = run(&mut s, Event::SessionPayloadRead(take(fx, |e| matches!(e, Effect::ReadSessionPayload { .. })), Ok(Some(payload))));
    let owner = json!([{ "id": "phone", "configId": "config", "ownsSession": ["s1"] }]);
    let fx = run(&mut s, Event::AgentCommandDone(take(fx, |e| matches!(e, Effect::ListHostAgents { .. })), owner));
    assert!(s.sessions["s1"].active_turn);
    run(&mut s, Event::ReplayEnd(take(fx, |e| matches!(e, Effect::EndReplay { .. }))));

    let (_, blocks, _) = dispatched(&retry_again(&mut s, saved)).expect("the resend");
    assert_eq!(blocks, [from_the_phone()]);
}

#[test]
fn a_retry_sends_nothing_when_another_device_sent_the_same_text_after_the_failed_prompt() {
    let shown = vec![prompt("turn:t0", "hello"), prompt("turn:t1", "continue")];
    let saved = [shown.clone(), vec![prompt("turn:p1", "continue")]].concat();
    let (s, fx) = retried(shown, saved.clone());
    assert!(dispatched(&fx).is_none(), "{fx:?}");
    assert_eq!(toast(&fx), Some("Could not retry. Try again."));
    assert_eq!(s.messages["s1"], saved);
}

#[test]
fn a_second_retry_sends_the_prompt_again_when_only_its_first_attempt_is_saved() {
    let saved = vec![prompt("turn:t0", "hello"), prompt("turn:t1", "and now this")];
    let (mut s, fx) = retried(saved.clone(), saved.clone());
    let (first, ..) = dispatched(&fx).expect("the resend");
    assert_eq!(s.messages["s1"][1].id, format!("turn:{first}"));

    let fx = retry_again(&mut s, saved);
    let (_, blocks, _) = dispatched(&fx).expect("the second resend");
    assert_eq!(blocks, [json!({ "type": "text", "text": "and now this" })]);
    assert_eq!(s.messages["s1"].len(), 2, "no second bubble");
}

#[test]
fn a_retry_works_for_the_next_own_prompt_after_another_device_went_on() {
    let mut s = continued_elsewhere();
    s.sessions.get_mut("s1").expect("the chat").active_turn = false;
    s.sessions.get_mut("s1").expect("the chat").open_turn_id = None;
    let fx = run(&mut s, Event::SendPrompt("s1".into(), "my next prompt".into()));
    assert!(dispatched(&fx).is_some(), "{fx:?}");

    let saved = s.messages["s1"].clone();
    let (_, blocks, _) = dispatched(&retry_again(&mut s, saved)).expect("the resend");
    assert_eq!(blocks, [json!({ "type": "text", "text": "my next prompt" })]);
}

#[test]
fn a_retry_works_in_a_chat_that_was_closed_and_opened_again_after_another_device_went_on() {
    let mut s = continued_elsewhere();
    let saved = s.messages["s1"].clone();
    run(&mut s, Event::DropSessionTranscript("s1".into()));
    s.messages.insert("s1".into(), saved.clone());
    assert!(dispatched(&retry_again(&mut s, saved)).is_some());
}

#[test]
fn a_retry_does_not_stop_the_turn_that_another_device_runs_on_the_retired_agent() {
    let mut s = state(json!({ "s1": session("s1", "agent-1", json!({ "lastError": "Error: sign in" })) }));
    s.agent_status.insert("agent-1".into(), json!("error"));
    prompt_arrives(&mut s, "p1", from_the_phone());
    let fx = run(&mut s, Event::RetryCrashedSession("s1".into(), None));
    assert!(kill(&fx).is_none(), "{fx:?}");
    assert_eq!(toast(&fx), Some("Could not retry. Try again."));
    assert!(!s.is_retrying_crashed("s1"));
    assert!(s.sessions["s1"].active_turn);
}

#[test]
fn a_retry_sends_the_failed_prompt_when_a_subagent_reported_back_while_the_chat_was_stopped() {
    let mut s = state(json!({ "s1": session("s1", "agent-1", json!({ "status": "error", "lastError": "Error: crashed" })) }));
    prompt_arrives(&mut s, "w1", subagent_report());
    run(&mut s, Event::RetryCrashedSession("s1".into(), None));
    let (turn_id, blocks, _) = dispatched(&finish_retry(&mut s)).expect("the resend");
    assert_eq!(blocks, [json!({ "type": "text", "text": "hello" })]);
    assert_eq!(shown(&s), [(format!("turn:{turn_id}").as_str(), "hello"), ("turn:w1", "wake")]);
}

#[test]
fn a_prompt_of_another_device_in_a_live_chat_takes_the_error_of_an_earlier_prompt_away() {
    let mut s = state(json!({ "s1": session("s1", "agent-1", json!({ "lastError": "Error: boom", "lastErrorCode": 1.0 })) }));
    prompt_arrives(&mut s, "w1", subagent_report());
    assert_eq!(s.sessions["s1"].last_error, Some(Some("Error: boom".into())), "a subagent's report leaves it");
    prompt_arrives(&mut s, "p1", from_the_phone());
    let session = &s.sessions["s1"];
    assert_eq!((&session.last_error, session.last_error_code), (&Some(None), Some(None)));
    assert!(session.active_turn);
}

#[test]
fn a_chat_that_was_closed_during_a_retry_gets_no_transcript_back() {
    let mut s = state(json!({ "s1": session("s1", "agent-1", json!({ "status": "error", "lastError": "Error: crashed" })) }));
    run(&mut s, Event::RetryCrashedSession("s1".into(), None));
    run(&mut s, Event::DropSessionTranscript("s1".into()));
    let fx = finish_retry(&mut s);
    assert!(dispatched(&fx).is_none(), "{fx:?}");
    assert!(!s.messages.contains_key("s1"));
}

#[test]
fn a_repeated_prompt_goes_again_under_its_own_bubble_when_only_the_first_one_is_saved() {
    let first = prompt("turn:t0", "continue");
    let (s, fx) = retried(vec![first.clone(), prompt("turn:t1", "continue")], vec![first]);
    let (turn_id, ..) = dispatched(&fx).expect("the resend");
    assert_eq!(shown(&s), [("turn:t0", "continue"), (format!("turn:{turn_id}").as_str(), "continue")]);
}

#[test]
fn a_failed_prompt_goes_again_when_its_long_turn_fills_the_whole_saved_tail() {
    let reply = |id: &str| ChatMessage { role: Role::Agent, ..prompt(id, "step nine") };
    let (s, fx) = retried(vec![prompt("turn:t1", "and now this"), reply("a9")], vec![reply("seq-9")]);
    let (turn_id, ..) = dispatched(&fx).expect("the resend");
    assert_eq!(shown(&s), [("seq-9", "step nine"), (format!("turn:{turn_id}").as_str(), "and now this")]);
}

#[test]
fn a_failed_retry_keeps_the_failed_prompt_on_screen() {
    let mut s = state(json!({ "s1": session("s1", "agent-1", json!({ "status": "closed", "lastError": "Error: crashed" })) }));
    s.messages.get_mut("s1").expect("the chat").push(prompt("turn:t1", "and now this"));
    run(&mut s, Event::RetryCrashedSession("s1".into(), None));
    s.messages.insert("s1".into(), vec![prompt("turn:t0", "hello")]);
    let restart = s.book.restarts_for_test("s1");
    s.book.restarts.done.push((restart, Some(super::host_error::HostError::new("spawn failed".into(), None))));
    let mut ids = Counter(0);
    let mut env = Env { now: 2_000.0, ids: &mut ids, server_history: true };
    let mut fx = Vec::new();
    s.after_restarts(&mut env, &mut fx);
    assert!(dispatched(&fx).is_none(), "{fx:?}");
    assert_eq!(shown(&s), [("turn:t0", "hello"), ("turn:t1", "and now this")]);
}

#[test]
fn a_display_override_is_recorded_so_that_reading_it_back_restores_the_typed_text() {
    let typed = "\\[Context 1] (selected from the conversation): keep";
    let display = vec![json!({ "type": "text", "text": typed })];
    let mut s = state(json!({ "s1": session("s1", "agent-1", json!({ "status": "closed", "lastError": "Error: crashed" })) }));
    s.messages.get_mut("s1").expect("the chat").last_mut().expect("the prompt").blocks = display.clone();
    let retry = super::RetryWire { display: display.clone(), wire: display.clone() };
    run(&mut s, Event::RetryCrashedSession("s1".into(), Some(retry)));
    let (_, _, recorded) = dispatched(&finish_retry(&mut s)).expect("the resend");
    let recorded = recorded.expect("a display override");
    assert_eq!(recorded[0]["text"], json!("\\\\[Context 1] (selected from the conversation): keep"), "the host record carries the wire's escape");
    assert_eq!(s.messages["s1"][0].blocks, display, "the bubble keeps the typed text");
    assert_eq!(super::wire_display::wire_blocks_to_display(recorded), display, "the record reads back as typed");
}

#[test]
fn a_retry_with_pill_tokens_and_no_wire_for_them_sends_nothing() {
    let tokens = vec![json!({ "type": "text", "text": "run \u{E000}tidy\u{E001}" })];
    let mut s = state(json!({ "s1": session("s1", "agent-1", json!({ "status": "closed", "lastError": "Error: crashed" })) }));
    s.messages.get_mut("s1").expect("the chat").last_mut().expect("the prompt").blocks = tokens.clone();
    let stale = super::RetryWire { display: vec![json!({ "type": "text", "text": "older" })], wire: vec![json!({ "type": "text", "text": "older" })] };
    run(&mut s, Event::RetryCrashedSession("s1".into(), Some(stale)));
    let fx = finish_retry(&mut s);
    assert!(dispatched(&fx).is_none(), "raw tokens never reach the agent: {fx:?}");
    assert_eq!(toast(&fx), Some("Could not retry. Try again."));
    assert!(!s.is_retrying_crashed("s1"));
}

#[test]
fn a_retry_resend_on_a_busy_chat_is_sent_not_queued_and_a_busy_host_leaves_one_bubble() {
    let mut s = state(json!({ "s1": session("s1", "agent-1", json!({ "status": "closed", "lastError": "Error: crashed" })) }));
    run(&mut s, Event::RetryCrashedSession("s1".into(), None));
    // The reopened chat reports a turn running (another client's).
    s.sessions.get_mut("s1").expect("the chat").active_turn = true;
    let fx = finish_retry(&mut s);
    let (turn_id, ..) = dispatched(&fx).expect("a resend is never queued");
    assert!(s.prompt_queues.get("s1").is_none_or(Vec::is_empty), "nothing queued: {:?}", s.prompt_queues);
    assert_eq!(s.messages["s1"].len(), 1);
    assert_eq!(s.messages["s1"][0].id, format!("turn:{turn_id}"), "the bubble is the resent turn's");

    // The host is busy: the bubble comes off and the prompt waits in the queue, once.
    let settled = super::prompt::PromptSettled { session_id: "s1".into(), turn_id, outcome: super::prompt::DispatchOutcome::Busy };
    run(&mut s, Event::PromptSettled(settled));
    assert!(s.messages["s1"].is_empty(), "no bubble is left to double: {:?}", s.messages["s1"]);
    assert_eq!(s.prompt_queues["s1"].len(), 1);
}

#[test]
fn reload_waits_while_a_retry_releases_the_chat() {
    let mut s = state(json!({ "s1": session("s1", "agent-1", json!({})) }));
    s.agent_status.insert("agent-1".into(), json!("error"));
    run(&mut s, Event::RetryCrashedSession("s1".into(), None));
    assert!(!s.is_reloading("s1"));
    assert_eq!(s.reload_blocked_reason("s1"), Some("This chat is reloading."));
    let fx = run(&mut s, Event::ReloadChat("s1".into()));
    assert!(kill(&fx).is_none(), "no second restart starts");
    assert!(s.is_retrying_crashed("s1"));
}

/// `s1` read from the host's history, last on `agent-1`.
fn stored_chat() -> Value {
    json!({
        "metadata": { "id": "s1", "agentId": "agent-1", "agentConfigId": "config", "cwd": "/work", "lastSeq": 1 },
        "messages": [{ "id": "turn:t0", "role": "user", "seq": 1, "timestamp": 1, "streaming": false, "blocks": [{ "type": "text", "text": "hello" }] }],
        "toolCalls": []
    })
}

fn with_config(s: &mut State) {
    s.agent_configs.push(serde_json::from_value(json!({ "id": "config", "name": "Agent", "command": "agent", "args": [] })).expect("a config"));
}

fn wanted(fx: &[Effect], kind: fn(&Effect) -> bool) -> Effect {
    fx.iter().find(|e| kind(e)).cloned().unwrap_or_else(|| panic!("not in {fx:?}"))
}

/// Retry exists because the old agent is stuck. Whether it could be stopped or not, the chat must come back on a new
/// agent and never on the stuck one.
#[test]
fn a_retry_starts_a_new_agent_whether_the_old_one_was_released_or_not() {
    for (shared, released) in [(false, true), (false, false), (true, true), (true, false)] {
        let mut sessions = json!({ "s1": session("s1", "agent-1", json!({})) });
        if shared {
            sessions["s2"] = session("s2", "agent-1", json!({}));
        }
        let case = format!("shared {shared}, released {released}");
        let mut s = state(sessions);
        with_config(&mut s);
        s.agent_status.insert("agent-1".into(), json!("error"));
        let fx = run(&mut s, Event::RetryCrashedSession("s1".into(), None));
        let release = wanted(&fx, |e| matches!(e, Effect::KillAgent { .. } | Effect::CloseAgentSession { .. }));
        let answer = match (&release, released) {
            (Effect::CloseAgentSession { .. }, true) => Event::SessionCommandDone(release, Value::Null),
            (Effect::CloseAgentSession { .. }, false) => Event::SessionCommandFailed(release, "gone".into()),
            (_, true) => Event::AgentCommandDone(release, Value::Null),
            (_, false) => Event::AgentCommandFailed(release, "gone".into(), None),
        };
        let fx = run(&mut s, answer);
        // The old agent answers again meanwhile: it is still not the one to use.
        s.agent_status.insert("agent-1".into(), json!("connected"));
        let read = wanted(&fx, |e| matches!(e, Effect::ReadSessionPayload { .. }));
        let fx = run(&mut s, Event::SessionPayloadRead(read, Ok(Some(stored_chat()))));
        assert!(!fx.iter().any(|e| matches!(e, Effect::ListHostAgents { .. })), "{case}: nobody looks for the old agent: {fx:?}");
        assert!(fx.iter().any(|e| matches!(e, Effect::SpawnAgent { .. })), "{case}: a new agent starts: {fx:?}");
    }
}

/// A chat from another device or an earlier start has the same tools as a new one: the servers switched on in Connectors
/// go with it, whichever way its agent reopens it.
#[test]
fn a_chat_opened_from_history_gets_the_enabled_mcp_servers_its_agent_supports() {
    let server = |id: &str, enabled: bool, kind: &str| {
        json!({ "id": id, "type": kind, "name": id, "url": format!("https://{id}.test/mcp"), "headers": [], "enabled": enabled })
    };
    for (how, sessions) in [("load", json!({ "loadSession": true })), ("resume", json!({ "sessionCapabilities": { "resume": {} } }))] {
        let mut s = state(json!({}));
        with_config(&mut s);
        s.mcp_servers = [server("on", true, "http"), server("off", false, "http"), server("old", true, "sse")]
            .into_iter()
            .map(|v| serde_json::from_value(v).expect("a server"))
            .collect();
        let open = Event::OpenHistorySession(OpenHistoryRequest("s1".into(), None, 0));
        let fx = run(&mut s, open);
        let read = wanted(&fx, |e| matches!(e, Effect::ReadSessionPayload { .. }));
        let fx = run(&mut s, Event::SessionPayloadRead(read, Ok(Some(stored_chat()))));
        let list = wanted(&fx, |e| matches!(e, Effect::ListHostAgents { .. }));
        let fx = run(&mut s, Event::AgentCommandDone(list, json!([])));
        let spawn = wanted(&fx, |e| matches!(e, Effect::SpawnAgent { .. }));
        let mut capabilities = sessions.clone();
        capabilities["mcpCapabilities"] = json!({ "http": true, "sse": false });
        let fx = run(&mut s, Event::AgentCommandDone(spawn, json!({ "agentId": "fresh", "capabilities": capabilities })));
        let (Effect::LoadSession { mcp_servers, .. } | Effect::ResumeSession { mcp_servers, .. }) =
            wanted(&fx, |e| matches!(e, Effect::LoadSession { .. } | Effect::ResumeSession { .. }))
        else {
            unreachable!()
        };
        let sent = serde_json::to_value(&mcp_servers).expect("servers");
        let names: Vec<_> = sent.as_array().into_iter().flatten().filter_map(|m| m["name"].as_str()).collect();
        assert_eq!(names, ["on"], "{how}: not the one switched off, nor the one the agent cannot reach");
    }
}
