use serde_json::{Value, json};

use super::*;
use crate::Ids;
use crate::acp::prompt::{DispatchOutcome, PromptSettled};
use crate::acp::{Env, Event, step};

const PI: &str = "acp-registry:pi-acp";
const SAID: &str = "Authentication required: 401: Incorrect API key provided";

struct Counter(u32);

impl Ids for Counter {
    fn next_id(&mut self) -> String {
        self.0 += 1;
        format!("id{}", self.0)
    }
}

struct Chat {
    state: State,
    ids: Counter,
}

fn methods() -> Value {
    json!([{ "id": "pi_terminal_login", "name": "Launch pi in the terminal", "type": "terminal", "args": ["--terminal-login"] }])
}

fn find(fx: &[Effect], wanted: fn(&Effect) -> bool) -> Effect {
    fx.iter().find(|e| wanted(e)).cloned().unwrap_or_else(|| panic!("not in {fx:?}"))
}

impl Chat {
    fn new(config: &str, methods: Value) -> Self {
        let mut value = serde_json::to_value(State::default()).expect("a state");
        value["sessions"] = json!({ "s1": { "id": "s1", "agentId": "agent-1", "status": "active", "title": null,
            "activeTurn": false, "openTurnId": null, "lastError": null } });
        value["messages"] = json!({ "s1": [] });
        value["agentConfigs"] = json!([{ "id": config, "name": "Pi", "command": "npx", "args": [] }]);
        value["agents"] = json!({ "agent-1": { "id": "agent-1", "capabilities": { "loadSession": true }, "authMethods": methods } });
        value["agentStatus"] = json!({ "agent-1": "connected" });
        let mut state: State = serde_json::from_value(value).expect("a state");
        state.config_to_live_agent.insert(format!("{config}\0/work"), json!("agent-1"));
        Self { state, ids: Counter(0) }
    }

    fn run(&mut self, event: Event) -> Vec<Effect> {
        let mut env = Env { now: 1_000.0, ids: &mut self.ids, server_history: true };
        let fx = step(&mut self.state, event, &mut env);
        for effect in &fx {
            match effect {
                Effect::EndTurn(end) => drop(step(&mut self.state, Event::TurnEnd(end.clone()), &mut env)),
                Effect::EndReplay { .. } => drop(step(&mut self.state, Event::ReplayEnd(effect.clone()), &mut env)),
                _ => {}
            }
        }
        fx
    }

    fn send(&mut self) -> String {
        let fx = self.run(Event::SendPrompt("s1".into(), "hello".into()));
        let Effect::DispatchPrompt { turn_id, .. } = find(&fx, |e| matches!(e, Effect::DispatchPrompt { .. })) else { unreachable!() };
        turn_id
    }

    fn refuse(&mut self, turn: &str, code: &str, message: &str) -> Vec<Effect> {
        let outcome = DispatchOutcome::Failed { message: message.into(), agent_dead: false, code: Some(code.into()) };
        self.run(Event::PromptSettled(PromptSettled { session_id: "s1".into(), turn_id: turn.into(), outcome }))
    }

    fn end(&mut self, turn: &str, error: Value) -> Vec<Effect> {
        let event = json!({ "_onPromptComplete": [{ "agentId": "agent-1", "sessionId": "s1", "stopReason": "error", "turnId": turn, "error": error }, 5] });
        self.run(serde_json::from_value(event).expect("an event"))
    }

    fn offered(&self) -> bool {
        self.state.terminal_sign_in("s1", PI).is_some_and(|m| m["id"] == "pi_terminal_login")
    }

    fn shown(&self) -> Option<&str> {
        self.state.sessions["s1"].last_error.as_ref()?.as_deref()
    }

    /// Signs in and reloads onto `agent-2` from a history that holds `saved`.
    fn reload(&mut self, saved: &[&str]) {
        self.state.expect_signed_in_reload("s1");
        let fx = self.run(Event::ReloadChat("s1".into()));
        assert!(!self.offered(), "nothing is offered while the chat reloads");
        let fx = self.run(Event::AgentCommandDone(find(&fx, |e| matches!(e, Effect::KillAgent { .. })), Value::Null));
        let messages: Vec<Value> = saved
            .iter()
            .map(|t| json!({ "id": format!("turn:{t}"), "role": "user", "seq": 1, "timestamp": 1, "streaming": false, "blocks": [{ "type": "text", "text": "hello" }] }))
            .collect();
        let payload = json!({
            "metadata": { "id": "s1", "agentId": "agent-1", "agentConfigId": PI, "cwd": "/work", "lastSeq": 9,
                "lastTurnError": { "stopReason": "error", "message": SAID, "code": -32000 } },
            "messages": messages,
            "toolCalls": []
        });
        let fx = self.run(Event::SessionPayloadRead(find(&fx, |e| matches!(e, Effect::ReadSessionPayload { .. })), Ok(Some(payload))));
        let started = json!({ "agentId": "agent-2", "capabilities": { "loadSession": true }, "authMethods": methods() });
        let fx = self.run(Event::AgentCommandDone(find(&fx, |e| matches!(e, Effect::SpawnAgent { .. })), started));
        let fx = self.run(Event::AgentCommandDone(find(&fx, |e| matches!(e, Effect::LoadSession { .. })), json!({})));
        assert!(!fx.iter().any(|e| matches!(e, Effect::DispatchPrompt { .. })), "the prompt is not sent again by itself");
    }
}

#[test]
fn a_refused_prompt_offers_the_terminal_sign_in() {
    for (code, message) in [("not_implemented", SAID), ("agent_auth_required", "nope"), ("not_implemented", "ACP_AUTH_REQUIRED: nope")] {
        let mut chat = Chat::new(PI, methods());
        let turn = chat.send();
        chat.refuse(&turn, code, message);
        assert!(chat.offered(), "{message}");
        assert_eq!(chat.shown(), Some(format!("Error: {message}").as_str()));
        assert_eq!(chat.state.sessions["s1"].last_error_code, Some(None), "the session keeps what it kept before");
        chat.send();
        assert!(!chat.offered(), "the next turn takes it away");
    }
}

#[test]
fn the_code_of_an_ended_turn_offers_the_terminal_sign_in_in_either_order() {
    for reply_first in [false, true] {
        let mut chat = Chat::new(PI, methods());
        let turn = chat.send();
        if reply_first {
            chat.refuse(&turn, "not_implemented", "Configure a provider");
            assert!(!chat.offered());
        }
        chat.end(&turn, json!({ "message": "Configure a provider", "code": -32000 }));
        assert!(chat.offered(), "reply first: {reply_first}");
        assert_eq!(chat.state.sessions["s1"].last_error_code, Some(Some(-32000.0)));
        if !reply_first {
            assert_eq!(chat.shown(), Some("Configure a provider"));
            chat.refuse(&turn, "not_implemented", "Configure a provider");
            assert!(chat.offered(), "the reply keeps what the code said");
        }
    }
}

#[test]
fn other_failures_and_other_agents_offer_nothing() {
    for error in [
        json!({ "message": "Internal error", "code": -32603 }),
        json!({ "message": "unknown author", "code": -32603 }),
        json!({ "message": "401 rejected", "code": -32000, "providerCode": "provider_request_rejected" }),
        Value::Null,
    ] {
        let mut chat = Chat::new(PI, methods());
        let turn = chat.send();
        chat.end(&turn, error.clone());
        assert!(!chat.offered(), "{error}");
        assert_eq!(chat.shown(), Some("The turn ended with an error."));
    }
    let mut chat = Chat::new(PI, methods());
    let turn = chat.send();
    chat.refuse(&turn, "provider_quota_exceeded", "401");
    assert!(!chat.offered());

    let mut chat = Chat::new(PI, json!([{ "id": "env", "name": "Key", "type": "env_var" }]));
    let turn = chat.send();
    chat.end(&turn, json!({ "message": SAID, "code": -32000 }));
    chat.refuse(&turn, "not_implemented", SAID);
    assert!(!chat.offered());
    assert_eq!(chat.state.sessions["s1"].last_error_code, Some(None));

    for config in ["acp-registry:claude-acp", "acp-registry:codex-acp", "acp-registry:antigravity-acp"] {
        let mut chat = Chat::new(config, methods());
        let turn = chat.send();
        chat.end(&turn, json!({ "message": SAID, "code": -32000 }));
        assert_eq!(chat.shown(), Some("The turn ended with an error."), "{config} is left as it was");
        chat.refuse(&turn, "agent_auth_required", SAID);
        assert!(chat.state.terminal_sign_in("s1", config).is_none());
    }
}

#[test]
fn the_terminal_sign_in_is_offered_when_the_agent_cannot_choose_a_method() {
    let mut both = methods();
    both.as_array_mut().unwrap().push(json!({ "id": "oauth", "name": "OAuth" }));
    let mut chat = Chat::new(PI, both);
    let turn = chat.send();
    chat.refuse(&turn, "agent_auth_required", SAID);
    assert_eq!(chat.shown(), Some(PICKER_UNAVAILABLE));
    assert!(chat.offered());
}

#[test]
fn a_chat_read_back_from_history_offers_it_by_its_code() {
    let mut chat = Chat::new(PI, methods());
    let session = chat.state.sessions.get_mut("s1").unwrap();
    session.last_error = Some(Some("Configure a provider".into()));
    session.last_error_code = Some(Some(-32000.0));
    assert!(chat.offered());
}

#[test]
fn after_the_sign_in_the_reloaded_chat_offers_retry() {
    for saved in [true, false] {
        let mut chat = Chat::new(PI, methods());
        let turn = chat.send();
        chat.end(&turn, json!({ "message": SAID, "code": -32000 }));
        chat.refuse(&turn, "not_implemented", SAID);
        let kept = [turn.as_str()];
        chat.reload(if saved { &kept } else { &[] });
        assert_eq!(chat.state.sessions["s1"].agent_id, "agent-2");
        assert_eq!(chat.shown(), Some(SIGNED_IN_AGAIN));
        assert!(!chat.offered());
        assert_eq!(chat.state.messages["s1"].len(), 1, "the failed prompt stays for Retry");
        let fx = chat.run(Event::SendPrompt("s1".into(), "hello".into()));
        assert!(fx.iter().any(|e| matches!(e, Effect::DispatchPrompt { agent_id, .. } if agent_id == "agent-2")));
    }
}

#[test]
fn a_reload_that_fails_leaves_nothing_behind() {
    let mut chat = Chat::new(PI, methods());
    let turn = chat.send();
    chat.refuse(&turn, "agent_auth_required", SAID);
    chat.state.expect_signed_in_reload("s1");
    let fx = chat.run(Event::ReloadChat("s1".into()));
    chat.run(Event::AgentCommandFailed(find(&fx, |e| matches!(e, Effect::KillAgent { .. })), "no".into(), None));
    assert!(chat.state.book.auth_retry.terminal.reloads.is_empty());
    assert!(chat.offered());
}

#[test]
fn a_reload_that_fails_late_keeps_the_unsaved_prompt() {
    let mut chat = Chat::new(PI, methods());
    let turn = chat.send();
    chat.end(&turn, json!({ "message": SAID, "code": -32000 }));
    chat.refuse(&turn, "not_implemented", SAID);
    chat.state.expect_signed_in_reload("s1");
    let fx = chat.run(Event::ReloadChat("s1".into()));
    let fx = chat.run(Event::AgentCommandDone(find(&fx, |e| matches!(e, Effect::KillAgent { .. })), Value::Null));
    let payload = json!({
        "metadata": { "id": "s1", "agentId": "agent-1", "agentConfigId": PI, "cwd": "/work", "lastSeq": 9 },
        "messages": [],
        "toolCalls": []
    });
    let fx = chat.run(Event::SessionPayloadRead(find(&fx, |e| matches!(e, Effect::ReadSessionPayload { .. })), Ok(Some(payload))));
    let started = json!({ "agentId": "agent-2", "capabilities": { "loadSession": true }, "authMethods": methods() });
    let fx = chat.run(Event::AgentCommandDone(find(&fx, |e| matches!(e, Effect::SpawnAgent { .. })), started));
    chat.run(Event::AgentCommandFailed(find(&fx, |e| matches!(e, Effect::LoadSession { .. })), "no".into(), None));
    assert!(!chat.state.is_reloading("s1"));
    assert_eq!(chat.state.messages["s1"].len(), 1);
}

#[test]
fn the_terminal_sign_in_waits_for_the_agents_own() {
    for works in [true, false] {
        let mut both = methods();
        both.as_array_mut().unwrap().push(json!({ "id": "oauth", "name": "OAuth" }));
        let mut chat = Chat::new(PI, both);
        chat.state.book.remembered_auth_methods.insert(PI.into(), "oauth".into());
        let turn = chat.send();
        chat.end(&turn, json!({ "message": SAID, "code": -32000 }));
        let fx = chat.refuse(&turn, "agent_auth_required", SAID);
        let auth = find(&fx, |e| matches!(e, Effect::Authenticate { .. }));
        assert!(!chat.offered(), "the agent signs in by itself first");
        chat.run(if works { Event::AgentCommandDone(auth, json!({})) } else { Event::AgentCommandFailed(auth, "cancelled".into(), None) });
        assert_eq!(chat.offered(), !works, "{:?}", chat.shown());
    }
}
