use super::*;
use crate::acp::prompt::{DispatchOutcome, PromptSettled};
use crate::acp::{Env, Event, step};

struct Counter(u32);

impl crate::Ids for Counter {
    fn next_id(&mut self) -> String {
        self.0 += 1;
        format!("id{}", self.0)
    }
}

struct Chat {
    state: State,
    ids: Counter,
}

fn caps() -> Value {
    json!({ "sessionCapabilities": { "resume": {} }, "_meta": { "troupe/opencode": { "version": "2.7.0" } } })
}

fn dispatched(fx: &[Effect]) -> Option<(String, String)> {
    fx.iter().find_map(|e| match e {
        Effect::DispatchPrompt { agent_id, turn_id, .. } => Some((agent_id.clone(), turn_id.clone())),
        _ => None,
    })
}

fn wanted(fx: &[Effect], pick: fn(&Effect) -> bool) -> Effect {
    fx.iter().find(|e| pick(e)).cloned().unwrap_or_else(|| panic!("missing in {fx:?}"))
}

fn toasts(fx: &[Effect]) -> Vec<String> {
    fx.iter()
        .filter_map(|e| match e {
            Effect::ActionRejected { message, .. } | Effect::Toast { message, .. } => Some(message.clone()),
            _ => None,
        })
        .collect()
}

fn error(kind: &str, message: &str) -> Value {
    json!({ "message": message, "code": -32603, "opencode": { "kind": kind } })
}

impl Chat {
    fn new() -> Self {
        let mut value = serde_json::to_value(State::default()).unwrap();
        value["sessions"] = json!({ "s1": { "id": "s1", "agentId": "agent-1", "status": "active", "title": null, "activeTurn": false, "openTurnId": null, "lastError": null } });
        value["messages"] = json!({ "s1": [] });
        value["agentConfigs"] = json!([{ "id": "cfg", "name": "OpenCode", "command": "opencode", "args": ["acp"] }]);
        value["agents"] = json!({ "agent-1": { "id": "agent-1", "capabilities": caps(), "authMethods": [{ "id": "opencode-login", "type": "terminal", "args": ["--login"] }] } });
        value["agentStatus"] = json!({ "agent-1": "connected" });
        Self { state: serde_json::from_value(value).unwrap(), ids: Counter(0) }
    }

    fn run(&mut self, event: Event) -> Vec<Effect> {
        let mut env = Env { now: 1_000.0, ids: &mut self.ids, server_history: true };
        step(&mut self.state, event, &mut env)
    }

    fn on(&mut self, name: &str, payload: Value) -> Vec<Effect> {
        self.run(serde_json::from_value(json!({ name: [payload, null] })).unwrap())
    }

    fn send(&mut self) -> String {
        dispatched(&self.run(Event::SendPrompt("s1".into(), "hello".into()))).expect("sent").1
    }

    fn end(&mut self, turn: &str, mut extra: Value) -> Vec<Effect> {
        extra["agentId"] = json!("agent-1");
        extra["sessionId"] = json!("s1");
        extra["turnId"] = json!(turn);
        self.on("_onPromptComplete", extra)
    }

    fn ended(&mut self, fx: Vec<Effect>) -> Vec<Effect> {
        let ends: Vec<_> = fx.into_iter().filter_map(|e| if let Effect::EndTurn(end) = e { Some(end) } else { None }).collect();
        ends.into_iter().flat_map(|end| self.run(Event::TurnEnd(end))).collect()
    }

    fn fail(&mut self, turn: &str, message: &str, code: &str) -> Vec<Effect> {
        let outcome = DispatchOutcome::Failed { message: message.into(), agent_dead: false, code: Some(code.into()) };
        self.run(Event::PromptSettled(PromptSettled { session_id: "s1".into(), turn_id: turn.into(), outcome }))
    }

    /// A whole failed turn: its end, then its reply.
    fn failed(&mut self, kind: &str, message: &str) -> Vec<Effect> {
        let turn = self.send();
        let fx = self.end(&turn, json!({ "stopReason": "error", "error": error(kind, message) }));
        self.ended(fx);
        self.fail(&turn, message, "not_implemented")
    }

    fn shown(&self) -> Option<Failure> {
        self.state.opencode_failure("s1")
    }
}

#[test]
fn a_command_error_is_a_hint_without_a_toast() {
    let mut chat = Chat::new();
    let fx = chat.failed("command", "No paused goal to resume.");
    assert!(toasts(&fx).is_empty(), "{fx:?}");
    let shown = chat.shown().unwrap();
    assert_eq!((shown.kind, shown.message.as_str()), (Kind::Command, "No paused goal to resume."));
    assert!(!chat.state.sessions["s1"].turn_busy());
}

#[test]
fn other_failures_keep_their_words_and_toast() {
    let mut chat = Chat::new();
    let fx = chat.failed("limit", "Weekly limit reached");
    assert_eq!(toasts(&fx), ["Weekly limit reached"]);
    assert_eq!(chat.shown().unwrap().title(), "Usage limit reached.");
}

#[test]
fn the_same_failure_twice_is_two_failures() {
    let mut chat = Chat::new();
    chat.failed("failed", "boom");
    let first = chat.shown().unwrap().dismiss_key();
    chat.failed("failed", "boom");
    assert_ne!(chat.shown().unwrap().dismiss_key(), first);
}

#[test]
fn the_tagged_reply_alone_asks_for_a_sign_in() {
    let mut chat = Chat::new();
    let turn = chat.send();
    let fx = chat.fail(&turn, "ACP_AUTH_REQUIRED: Sign in again.", AUTH_CODE);
    assert_eq!(toasts(&fx), ["Sign in again."]);
    assert_eq!(chat.shown().unwrap().kind, Kind::SignIn);
}

#[test]
fn other_agents_fail_as_before() {
    let mut chat = Chat::new();
    chat.state.agents.insert("agent-1".into(), json!({ "id": "agent-1", "capabilities": {} }));
    let turn = chat.send();
    chat.end(&turn, json!({ "stopReason": "error", "error": { "message": "boom", "code": -32603 } }));
    let fx = chat.fail(&turn, "boom", "not_implemented");
    assert_eq!(toasts(&fx), ["Error: boom"]);
    assert!(chat.shown().is_none());
    assert!(!chat.state.sessions["s1"].rest.contains_key(FAILURE_KEY));
}

#[test]
fn the_queue_waits_after_a_failed_turn() {
    let mut chat = Chat::new();
    let turn = chat.send();
    chat.run(Event::SendPrompt("s1".into(), "next".into()));
    let fx = chat.end(&turn, json!({ "stopReason": "error", "error": error("sign-in", "Sign in again.") }));
    assert!(dispatched(&chat.ended(fx)).is_none());
    chat.fail(&turn, "ACP_AUTH_REQUIRED: Sign in again.", AUTH_CODE);
    assert_eq!(chat.state.prompt_queues["s1"].len(), 1);
    assert_eq!(chat.shown().unwrap().kind, Kind::SignIn);
}

#[test]
fn a_late_reply_leaves_the_newer_turn_alone() {
    let mut chat = Chat::new();
    let turn = chat.send();
    let fx = chat.end(&turn, json!({ "stopReason": "error", "error": error("failed", "boom") }));
    chat.ended(fx);
    chat.send();
    let fx = chat.fail(&turn, "boom", "not_implemented");
    assert!(toasts(&fx).is_empty());
    assert!(chat.state.sessions["s1"].turn_busy());
    assert!(chat.shown().is_none());
}

#[test]
fn after_a_sign_in_the_chat_moves_and_the_prompt_goes_again() {
    let mut chat = Chat::new();
    let turn = chat.send();
    let fx = chat.end(&turn, json!({ "stopReason": "error", "error": error("sign-in", "Sign in again.") }));
    chat.ended(fx);
    chat.fail(&turn, "ACP_AUTH_REQUIRED: Sign in again.", AUTH_CODE);
    let fx = chat.run(Event::RetryCrashedSession("s1".into(), None));
    let kill = wanted(&fx, |e| matches!(e, Effect::KillAgent { .. }));
    let fx = chat.run(Event::AgentCommandDone(kill, Value::Null));
    let payload = json!({
        "metadata": { "id": "s1", "agentId": "agent-1", "agentConfigId": "cfg", "cwd": "/work", "lastSeq": 2, "lastTurnError": error("sign-in", "Sign in again.") },
        "messages": [{ "id": format!("turn:{turn}"), "role": "user", "seq": 1, "timestamp": 1, "streaming": false, "blocks": [{ "type": "text", "text": "hello" }] }],
        "toolCalls": []
    });
    let fx = chat.run(Event::SessionPayloadRead(wanted(&fx, |e| matches!(e, Effect::ReadSessionPayload { .. })), Ok(Some(payload))));
    let spawn = wanted(&fx, |e| matches!(e, Effect::SpawnAgent { .. }));
    let fx = chat.run(Event::AgentCommandDone(spawn, json!({ "agentId": "agent-2", "capabilities": caps() })));
    let fx = chat.run(Event::AgentCommandDone(wanted(&fx, |e| matches!(e, Effect::ResumeSession { .. })), json!({})));
    assert_eq!(dispatched(&fx).expect("sent again").0, "agent-2");
    assert!(chat.shown().is_none());
    assert_eq!(chat.state.messages["s1"].len(), 1);
}

#[test]
fn a_saved_failure_comes_back() {
    let mut chat = Chat::new();
    let saved = json!({ "stopReason": "error", "message": "Pay up", "code": -32003, "providerCode": "provider_quota_exceeded",
        "opencode": { "kind": "limit", "name": "provider.quota", "status": 403, "resetsAt": 7_200_000 } });
    let payload = json!({ "metadata": { "id": "s1", "agentId": "agent-1", "lastTurnError": saved }, "messages": [], "toolCalls": [] });
    chat.state.install_history("s1", &payload, true, &mut Vec::new()).unwrap();
    let shown = chat.shown().unwrap();
    assert_eq!(shown.details(), Some(json!({ "errorName": "provider.quota", "status": 403 })));
    assert_eq!(shown.body(0.0, |_| "14:05".into()), "Pay up. Resets at 14:05 (in 2h).");
    assert_eq!(shown.body(7_200_000.0, |_| String::new()), "Pay up. The limit has reset. You can try again.");
    assert_eq!(shown.body(-200_000_000.0, |_| String::new()), "Pay up. Resets in 2d.");
}

#[test]
fn a_turn_keeps_its_tokens_on_its_last_reply() {
    let mut chat = Chat::new();
    let usage = json!({ "input": 400, "output": 60, "reasoning": 40, "cacheRead": 600, "total": 1100 });
    let turn = chat.send();
    chat.on("_onMessageChunk", json!({ "agentId": "agent-1", "sessionId": "s1", "role": "agent", "content": { "type": "text", "text": "hi" } }));
    let fx = chat.end(&turn, json!({ "stopReason": "end_turn", "usage": usage }));
    chat.ended(fx);
    let used = TurnUsage::of_turn(&chat.state.messages["s1"]).unwrap();
    assert_eq!(used.label(), "1.1k tokens");
    assert_eq!(used.detail(), "Tokens in this turn: Input 400 \u{b7} Output 60 \u{b7} Reasoning 40 \u{b7} Cache read 600");
    // A turn without a reply leaves the earlier one alone.
    let next = chat.send();
    chat.end(&next, json!({ "stopReason": "cancelled", "usage": { "input": 5, "output": 0, "total": 5 } }));
    assert_eq!(TurnUsage::of_turn(&chat.state.messages["s1"]), Some(used));
}

#[test]
fn new_credentials_reach_every_folder() {
    let mut chat = Chat::new();
    for key in ["cfg\0/a", "cfg\0/b", "other\0/a"] {
        chat.state.config_to_live_agent.insert(key.into(), json!("agent-1"));
    }
    assert_eq!(chat.state.opencode_login("cfg")["args"], json!(["--login"]));
    assert_eq!(chat.state.opencode_login("none")["id"], "opencode-login");
    chat.state.opencode_detach_all("cfg");
    let keys: Vec<&str> = chat.state.config_to_live_agent.keys().map(String::as_str).collect();
    assert_eq!(keys, ["other\0/a", "cfg\0/a\0agent-1", "cfg\0/b\0agent-1"]);
}
