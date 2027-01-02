use serde_json::{Value, json};

use super::LOST_CODE;
use crate::Ids;
use crate::acp::prompt::{DispatchOutcome, PromptSettled, SendOptions};
use crate::acp::types::SessionStatus;
use crate::acp::{Effect, Env, Event, State, step};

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

fn text(text: &str) -> Vec<Value> {
    vec![json!({ "type": "text", "text": text })]
}

fn event(value: Value) -> Event {
    serde_json::from_value(value).expect("an event")
}

fn find(fx: &[Effect], wanted: fn(&Effect) -> bool) -> Option<Effect> {
    fx.iter().find(|e| wanted(e)).cloned()
}

fn dispatched(fx: &[Effect]) -> Option<(String, String, Vec<Value>)> {
    fx.iter().find_map(|e| match e {
        Effect::DispatchPrompt { agent_id, turn_id, blocks, .. } => Some((agent_id.clone(), turn_id.clone(), blocks.clone())),
        _ => None,
    })
}

fn reads(fx: &[Effect]) -> Option<Effect> {
    find(fx, |e| matches!(e, Effect::ReadSessionPayload { .. }))
}

fn rejected(fx: &[Effect]) -> bool {
    fx.iter().any(|e| matches!(e, Effect::ActionRejected { .. }))
}

impl Chat {
    fn new() -> Self {
        let mut value = serde_json::to_value(State::default()).expect("a state");
        value["sessions"] = json!({ "s1": { "id": "s1", "agentId": "agent-1", "status": "active", "title": null,
            "activeTurn": false, "openTurnId": null, "lastError": null } });
        value["messages"] = json!({ "s1": [] });
        value["agentConfigs"] = json!([{ "id": "cfg", "name": "Claude", "command": "claude", "args": [] }]);
        value["agents"] = json!({ "agent-1": { "id": "agent-1", "capabilities": { "sessionCapabilities": { "resume": {} } } } });
        value["agentStatus"] = json!({ "agent-1": "connected" });
        Self { state: serde_json::from_value(value).expect("a state"), ids: Counter(0) }
    }

    fn run(&mut self, event: Event) -> Vec<Effect> {
        let mut env = Env { now: 1_000.0, ids: &mut self.ids, server_history: true };
        step(&mut self.state, event, &mut env)
    }

    fn send(&mut self) -> String {
        let options = SendOptions { display_blocks: Some(text("shown")), ..Default::default() };
        let fx = self.run(Event::SendPromptBlocks("s1".into(), text("wire"), Some(options)));
        dispatched(&fx).expect("sent").1
    }

    fn fail(&mut self, turn_id: &str, code: &str) -> Vec<Effect> {
        let outcome = DispatchOutcome::Failed { message: "gone".into(), agent_dead: false, code: Some(code.into()) };
        self.run(Event::PromptSettled(PromptSettled { session_id: "s1".into(), turn_id: turn_id.into(), outcome }))
    }

    fn closed(&mut self) -> Vec<Effect> {
        self.run(event(json!({ "_onSessionClosed": { "agentId": "agent-1", "sessionId": "s1" } })))
    }

    /// Answer the reopen with a history that recorded `turn_id`.
    fn reopen(&mut self, fx: &[Effect], turn_id: &str) -> Vec<Effect> {
        let payload = json!({
            "metadata": { "id": "s1", "agentId": "agent-1", "agentConfigId": "cfg", "cwd": "/work", "lastSeq": 2 },
            "messages": [{ "id": format!("turn:{turn_id}"), "role": "user", "seq": 1, "timestamp": 1, "streaming": false, "blocks": text("wire") }],
            "toolCalls": []
        });
        let fx = self.run(Event::SessionPayloadRead(reads(fx).expect("the chat reopens"), Ok(Some(payload))));
        let list = find(&fx, |e| matches!(e, Effect::ListHostAgents { .. })).expect("the host is asked");
        let fx = self.run(Event::AgentCommandDone(list, json!([])));
        let spawn = find(&fx, |e| matches!(e, Effect::SpawnAgent { .. })).expect("an agent starts");
        let started = json!({ "agentId": "agent-2", "capabilities": { "sessionCapabilities": { "resume": {} } } });
        let fx = self.run(Event::AgentCommandDone(spawn, started));
        let resume = find(&fx, |e| matches!(e, Effect::ResumeSession { .. })).expect("the chat resumes");
        self.run(Event::AgentCommandDone(resume, json!({})))
    }
}

#[test]
fn a_prompt_refused_for_a_lost_session_reopens_the_chat_and_goes_again() {
    for closed_first in [false, true] {
        let mut chat = Chat::new();
        let turn = chat.send();
        chat.run(event(json!({ "_onAgentError": { "agentId": "agent-1", "sessionId": "s1", "message": "Resource not found", "code": -32002 } })));
        if closed_first {
            chat.closed();
        }
        let fx = chat.fail(&turn, LOST_CODE);
        assert!(!rejected(&fx), "{fx:?}");
        assert!(chat.state.history_opening("s1"));
        if !closed_first {
            let late = chat.closed();
            assert!(!late.iter().any(|e| matches!(e, Effect::DropSessionTranscript { .. })));
        }
        // What is typed meanwhile waits behind it.
        chat.run(Event::SendPrompt("s1".into(), "next".into()));
        let fx = chat.reopen(&fx, &turn);
        let (agent, again, blocks) = dispatched(&fx).expect("the prompt goes again");
        assert_eq!((agent.as_str(), blocks), ("agent-2", text("wire")));
        assert_ne!(again, turn);
        assert_eq!(chat.state.messages["s1"].len(), 1, "no second bubble");
        assert_eq!(chat.state.sessions["s1"].status, SessionStatus::Active);
        assert_eq!(chat.state.prompt_queues["s1"].len(), 1);
        assert!(!chat.state.suppress_queue_flush.contains_key("s1"));

        // Only once.
        let fx = chat.fail(&again, LOST_CODE);
        assert!(rejected(&fx) && reads(&fx).is_none(), "{fx:?}");
    }
}

#[test]
fn a_recovery_that_cannot_reopen_says_so_and_keeps_the_prompt() {
    let mut chat = Chat::new();
    let turn = chat.send();
    let fx = chat.fail(&turn, LOST_CODE);
    let read = reads(&fx).expect("the chat reopens");
    let mut fx = chat.run(Event::SessionPayloadRead(read, Err("offline".into())));
    if let Some(read) = reads(&fx) {
        fx = chat.run(Event::SessionPayloadRead(read, Err("offline".into())));
    }
    assert!(dispatched(&fx).is_none());
    assert!(fx.iter().any(|e| matches!(e, Effect::Toast { .. })), "{fx:?}");
    assert_eq!(chat.state.messages["s1"].len(), 1);
    assert_eq!(chat.state.sessions["s1"].status, SessionStatus::Closed);
    assert!(!chat.state.is_retrying_crashed("s1"));
}

#[test]
fn other_refusals_and_moved_chats_are_not_recovered() {
    let mut chat = Chat::new();
    let turn = chat.send();
    let fx = chat.fail(&turn, "not_implemented");
    assert!(rejected(&fx) && reads(&fx).is_none());

    let mut chat = Chat::new();
    let turn = chat.send();
    chat.state.sessions.get_mut("s1").expect("chat").agent_id = "agent-9".into();
    let fx = chat.fail(&turn, LOST_CODE);
    assert!(reads(&fx).is_none());
}

#[test]
fn the_files_of_a_prompt_that_may_go_again_outlive_the_close() {
    let link = json!({ "type": "resource_link", "uri": "file:///tmp/a.txt", "name": "a.txt" });
    let kept = |fx: &[Effect]| {
        fx.iter().find_map(|e| match e {
            Effect::DeleteSessionTempFiles { queued, .. } => Some(queued.clone()),
            _ => None,
        })
    };
    for (code, files) in [(-32002, vec!["file:///tmp/a.txt".to_owned()]), (-32603, vec![])] {
        let mut chat = Chat::new();
        let fx = chat.run(Event::SendPromptBlocks("s1".into(), vec![text("see")[0].clone(), link.clone()], None));
        let turn = dispatched(&fx).expect("sent").1;
        chat.run(event(json!({ "_onAgentError": { "agentId": "agent-1", "sessionId": "s1", "message": "gone", "code": code } })));
        assert_eq!(kept(&chat.closed()), Some(files.clone()));
        chat.fail(&turn, LOST_CODE);
        assert_eq!(chat.state.queued_file_uris("s1"), ["file:///tmp/a.txt"], "while the chat reopens");
    }
}
