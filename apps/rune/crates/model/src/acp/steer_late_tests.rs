use serde_json::{Value, json};

use super::*;
use crate::Ids;
use crate::acp::steer::{SteerOutcome, SteerSettled, UserSteerEvent};
use crate::acp::transcript::MessageChunkEvent;
use crate::acp::turn::{AgentWorkingEvent, TurnEnd};
use crate::acp::{Event, step};

struct Counter(u64);

impl Ids for Counter {
    fn next_id(&mut self) -> String {
        self.0 += 1;
        format!("id-{}", self.0)
    }
}

struct Chat {
    state: State,
    ids: Counter,
}

fn t(text: &str) -> Value {
    json!({ "type": "text", "text": text })
}

impl Chat {
    fn new(opencode: bool, blocks: Value) -> Self {
        let mut meta = json!({ "steering": { "supported": true } });
        if opencode {
            meta["troupe/opencode"] = json!({ "version": "2.7.0" });
        }
        let state = serde_json::from_value(json!({
            "sessions": { "s1": {
                "id": "s1", "agentId": "a1", "cwd": "/work", "status": "active",
                "title": null, "activeTurn": true, "openTurnId": "turn:t1", "createdAt": 1
            } },
            "messages": { "s1": [] }, "toolCalls": {}, "plans": {}, "commands": {},
            "commandsSeq": {}, "sessionUsage": {}, "sessionIndex": [{ "id": "s1" }],
            "pendingPermissions": {}, "pendingQuestions": {}, "pendingElicitations": {},
            "pendingBrowserConsents": {}, "agentStatus": { "a1": "connected" },
            "turnEndNotices": {},
            "promptQueues": { "s1": [{ "id": "q1", "blocks": blocks, "createdAt": 1 }] },
            "suppressQueueFlush": {},
            "agentOptionsCache": {}, "configToLiveAgent": {}, "activeSessionId": "s1",
            "preparedSessions": {}, "agentSwitches": {},
            "agents": { "a1": { "id": "a1", "capabilities": { "_meta": meta } } },
            "pendingSignIn": {}, "autoOpenBrowserUrl": {}, "launchingSessionIds": {},
            "discoveredSessions": {}, "book": { "seq": 0, "historyWatermarks": {} }
        }))
        .expect("a state");
        Self { state, ids: Counter(0) }
    }

    fn apply(&mut self, event: Event) -> Vec<Effect> {
        let mut env = Env { now: 1_000.0, ids: &mut self.ids, server_history: false };
        step(&mut self.state, event, &mut env)
    }

    fn steer(&mut self) {
        self.apply(Event::SendQueuedPromptNow("s1".into(), json!("q1")));
    }

    fn settle(&mut self, outcome: SteerOutcome) -> Vec<Effect> {
        self.apply(Event::SteerSettled(SteerSettled { session_id: "s1".into(), steer_id: "q1".into(), outcome }))
    }

    fn end(&mut self) -> Vec<Effect> {
        self.apply(Event::TurnEnd(TurnEnd { session_id: "s1".into(), stop_reason: Some("end_turn".into()), turn_id: Some("turn:t1".into()) }))
    }

    fn landed(&mut self, content: Value, seq: f64) {
        let event = UserSteerEvent { session_id: "s1".into(), steer_id: Some("q1".into()), content: serde_json::from_value(content).ok(), via: None };
        self.apply(Event::UserSteer(event, Some(seq)));
    }

    fn chunk(&mut self, id: &str, text: &str, seq: f64) {
        let event = MessageChunkEvent { session_id: "s1".into(), role: Role::Agent, content: t(text), message_id: Some(id.into()), parent_tool_call_id: None, sender: None };
        self.apply(Event::MessageChunk(event, Some(seq)));
    }

    fn queued(&self) -> usize {
        self.state.prompt_queues.get("s1").map_or(0, Vec::len)
    }

    fn rows(&self) -> Vec<String> {
        self.state.messages["s1"].iter().map(|m| m.blocks[0]["text"].as_str().unwrap_or("?").to_owned()).collect()
    }
}

fn dispatched(fx: &[Effect]) -> bool {
    fx.iter().any(|e| matches!(e, Effect::DispatchPrompt { .. }))
}

#[test]
fn the_sender_keeps_a_large_image() {
    let blocks = json!([t("look"), { "type": "image", "mimeType": "image/png", "data": "A".repeat(100_000) }]);
    for reply_first in [false, true] {
        let mut chat = Chat::new(false, blocks.clone());
        chat.steer();
        if reply_first {
            chat.settle(SteerOutcome::Injected);
        }
        chat.landed(blocks.clone(), 5.0);
        assert_eq!(json!(chat.state.messages["s1"][0].blocks), blocks);
    }
    // Another client's steer keeps the clamp.
    let mut chat = Chat::new(false, json!([t("x")]));
    chat.landed(blocks, 5.0);
    assert_eq!(chat.state.messages["s1"][0].blocks[1]["type"], "text");
}

#[test]
fn a_steer_opencode_refused_waits_in_the_queue() {
    let mut chat = Chat::new(true, json!([t("/compact")]));
    chat.steer();
    assert!(!dispatched(&chat.settle(SteerOutcome::PromptRequired)));
    assert_eq!(chat.queued(), 1);
    assert!(chat.state.book.send_now.is_empty());
    assert!(dispatched(&chat.end()));
}

#[test]
fn a_refused_steer_goes_when_the_agents_own_work_ends() {
    let mut chat = Chat::new(true, json!([t("more")]));
    let session = chat.state.sessions.get_mut("s1").unwrap();
    session.active_turn = false;
    session.open_turn_id = None;
    session.agent_working = Some(true);
    chat.steer();
    chat.settle(SteerOutcome::PromptRequired);
    assert_eq!(chat.queued(), 1);
    let done = AgentWorkingEvent { agent_id: "a1".into(), session_id: "s1".into(), working: false };
    assert!(dispatched(&chat.apply(Event::AgentWorking(done))));
}

#[test]
fn an_unanswered_steer_is_not_sent_again_by_itself() {
    let mut chat = Chat::new(true, json!([t("more")]));
    chat.steer();
    assert!(chat.settle(SteerOutcome::Unanswered).iter().all(|e| !matches!(e, Effect::ActionRejected { .. })));
    assert_eq!(chat.queued(), 0);
    let fx = chat.end();
    assert!(!dispatched(&fx));
    assert!(fx.iter().any(|e| matches!(e, Effect::Toast { .. })));
    assert_eq!(chat.queued(), 1);
    chat.landed(json!([t("more")]), 9.0);
    assert_eq!(chat.queued(), 0);
}

#[test]
fn the_bubble_follows_the_whole_message() {
    let mut chat = Chat::new(true, json!([t("more")]));
    chat.chunk("m1", "one ", 2.0);
    chat.steer();
    chat.settle(SteerOutcome::Injected);
    chat.chunk("m1", "two", 3.0);
    assert_eq!(chat.rows(), ["one two", "more"]);
    chat.landed(json!([t("more")]), 4.0);
    chat.chunk("m2", "done", 5.0);
    assert_eq!(chat.rows(), ["one two", "more", "done"]);
    let bubble = &chat.state.messages["s1"][1];
    assert_eq!(bubble.host_seq, Some(4.0));
    assert!(is_steered(bubble) && !bubble.rest.contains_key(FOLLOWS));
}

#[test]
fn a_steer_does_not_open_the_turn() {
    let messages: Vec<ChatMessage> = serde_json::from_value(json!([
        { "id": "turn:t1", "role": "user", "blocks": [t("go")], "streaming": false, "timestamp": 1, "seq": 3 },
        { "id": "snapshot:agent:4", "role": "agent", "blocks": [t("ok")], "streaming": false, "timestamp": 2, "seq": 4 },
        { "id": "steer:q1", "role": "user", "blocks": [t("more")], "streaming": false, "timestamp": 3, "seq": 8, "steered": true }
    ]))
    .unwrap();
    assert_eq!(crate::acp::history_install::open_turn_prompt_seq(&messages), Some(3.0));
    assert_eq!(crate::acp::history_install::derive_open_turn(&messages, Some(true)).as_deref(), Some("turn:t1"));
}

#[test]
fn context_marks_survive_the_way_to_the_host() {
    let blocks = json!([
        { "type": "text", "text": "ctx", "_meta": { "troupe/context": true } },
        { "type": "text", "text": "more", "annotations": { "audience": ["assistant"] } },
        t("go")
    ]);
    let list: Vec<Value> = serde_json::from_value(blocks.clone()).unwrap();
    assert_eq!(crate::acp::handoff::sanitize_wire_blocks(&list), list);
    let mut chat = Chat::new(true, blocks.clone());
    let fx = chat.apply(Event::SendQueuedPromptNow("s1".into(), json!("q1")));
    assert!(fx.iter().any(|e| matches!(e, Effect::SteerPrompt { blocks, .. } if *blocks == list)));
    let mut chat = Chat::new(true, blocks);
    assert!(chat.end().iter().any(|e| matches!(e, Effect::DispatchPrompt { blocks, .. } if *blocks == list)));
}

#[test]
fn a_native_skill_reads_back_as_a_pill() {
    let wire = crate::composer::wire::format_with_skills(&[("report".into(), "opencode-skill:report".into())], "(report) now");
    let (_, skills) = crate::acp::wire_display::wire_blocks_to_display_with_skills(vec![json!({ "type": "text", "text": wire })]);
    assert_eq!(skills, [("report".to_owned(), "opencode-skill:report".to_owned())]);
}

