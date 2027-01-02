use serde_json::json;

use super::*;
use crate::Ids;
use crate::acp::types::Replaying;
use crate::acp::{Env, Event, step};
use crate::compact::{CompactPhase, CompactRequest, CompactSignals, Outcome};

struct Counter(u64);

impl Ids for Counter {
    fn next_id(&mut self) -> String {
        self.0 += 1;
        format!("id-{}", self.0)
    }
}

fn message(id: &str, role: &str, seq: u64, text: &str) -> Value {
    json!({ "id": id, "role": role, "blocks": [{ "type": "text", "text": text }], "streaming": false, "timestamp": 1, "seq": seq })
}

fn payload(extra: Value) -> Value {
    let mut payload = json!({
        "metadata": { "id": "s1", "agentId": "a", "cwd": "/w", "createdAt": 1, "status": "closed", "lastSeq": 20 },
        "messages": [message("m1", "user", 1, "hi"), message("m2", "agent", 2, "done")],
    });
    for (key, value) in extra.as_object().expect("fields") {
        payload[key] = value.clone();
    }
    payload
}

fn opened(extra: Value) -> State {
    let mut state = State::default();
    assert!(state.install_history("s1", &payload(extra), true, &mut Vec::new()).is_some());
    state.agents.insert("a".into(), json!({ "capabilities": { "_meta": { crate::acp::opencode::CAPABILITY: { "version": "2.7.0" } } } }));
    state
}

fn live() -> State {
    let mut state = opened(json!({}));
    state.sessions.get_mut("s1").expect("the chat").status = SessionStatus::Active;
    state
}

fn run(state: &mut State, event: Value) -> Vec<Effect> {
    let mut ids = Counter(state.book.seq as u64 * 10);
    let mut env = Env { now: 1_000.0, ids: &mut ids, server_history: true };
    step(state, serde_json::from_value::<Event>(event).expect("an event"), &mut env)
}

fn info(state: &mut State, mut event: Value) {
    event["sessionId"] = json!("s1");
    run(state, json!({ "_onSessionInfoUpdate": event }));
}

fn goal(status: &str) -> Value {
    json!({ "id": "g1", "objective": "Ship it", "status": status, "rounds": 3, "maxRounds": 50 })
}

fn sent(fx: &[Effect]) -> Option<String> {
    fx.iter().find_map(|e| match e {
        Effect::DispatchPrompt { blocks, .. } => blocks[0]["text"].as_str().map(str::to_owned),
        _ => None,
    })
}

#[test]
fn a_goal_follows_its_updates_and_leaves_the_title() {
    let mut state = live();
    info(&mut state, json!({ "title": "Kept" }));
    info(&mut state, json!({ "goal": goal("active") }));
    let shown = state.goal("s1").expect("a goal");
    assert_eq!((shown.objective.as_str(), shown.status), ("Ship it", GoalStatus::Active));
    assert_eq!(shown.rounds_label(), "Round 3 of 50");
    assert_eq!(shown.controls(), [GoalControl::Pause, GoalControl::Clear]);
    assert_eq!(state.sessions["s1"].title.as_deref(), Some("Kept"));

    info(&mut state, json!({ "title": "Other" }));
    info(&mut state, json!({ "goal": { "status": "odd" } }));
    assert_eq!(state.goal("s1"), Some(shown), "other updates keep it");

    info(&mut state, json!({ "goal": goal("paused") }));
    assert_eq!(state.goal("s1").expect("a goal").controls(), [GoalControl::Resume, GoalControl::Clear]);
    info(&mut state, json!({ "goal": null }));
    assert_eq!(state.goal("s1"), None);
}

#[test]
fn a_reopened_chat_shows_its_saved_goal() {
    let mut state = opened(json!({ "goal": goal("complete") }));
    state.agents.clear();
    assert_eq!(state.goal("s1").expect("a goal").controls(), [GoalControl::Clear]);
    assert_eq!(opened(json!({})).goal("s1"), None);
}

#[test]
fn a_goal_control_does_not_wait_for_work_outside_a_turn() {
    let mut state = live();
    run(&mut state, json!({ "_onAgentWorking": { "agentId": "a", "sessionId": "s1", "working": true } }));
    assert_eq!(sent(&run(&mut state, json!({ "sendPrompt": ["s1", "later"] }))), None);
    assert_eq!(sent(&run(&mut state, json!({ "sendPrompt": ["s1", "/goal pause"] }))).as_deref(), Some("/goal pause"));

    // Behind an open prompt turn it goes first.
    assert_eq!(sent(&run(&mut state, json!({ "sendPrompt": ["s1", "/goal clear"] }))), None);
    assert!(state.goal_control_pending("s1"));
    assert_eq!(state.prompt_queues["s1"][0]["blocks"][0]["text"], "/goal clear");
}

#[test]
fn other_agents_queue_the_same_words() {
    let mut state = live();
    state.agents.insert("a".into(), json!({ "capabilities": {} }));
    run(&mut state, json!({ "_onAgentWorking": { "agentId": "a", "sessionId": "s1", "working": true } }));
    assert_eq!(sent(&run(&mut state, json!({ "sendPrompt": ["s1", "/goal pause"] }))), None);
}

#[test]
fn per_turn_usage_has_no_baseline_and_can_be_stale() {
    let mut state = opened(json!({ "usage": { "used": 700, "size": 1000, "perTurn": true, "stale": true, "seq": 5 } }));
    let usage = &state.session_usage["s1"];
    assert_eq!((usage.baseline_used, usage.per_turn, usage.stale), (0.0, true, true));
    state.sessions.get_mut("s1").expect("the chat").status = SessionStatus::Active;
    run(&mut state, json!({ "_onUsageUpdate": { "sessionId": "s1", "used": 100, "size": 1000, "perTurn": true } }));
    let usage = &state.session_usage["s1"];
    assert_eq!((usage.used, usage.baseline_used, usage.stale), (100.0, 0.0, false));

    let mut fresh = live();
    run(&mut fresh, json!({ "_onUsageUpdate": { "sessionId": "s1", "used": 300, "size": 1000, "perTurn": true, "stale": true } }));
    let usage = &fresh.session_usage["s1"];
    assert_eq!((usage.baseline_used, usage.stale), (0.0, true));
}

#[test]
fn a_live_chunk_joins_the_restored_message_with_its_id() {
    let mut restored = message("snapshot:agent:2", "agent", 2, "Hel");
    restored["messageId"] = json!("msg_1");
    let mut state = opened(json!({ "messages": [message("turn:t1", "user", 1, "hi"), restored] }));
    let session = state.sessions.get_mut("s1").expect("the chat");
    session.status = SessionStatus::Active;
    session.active_turn = true;
    session.replaying = Some(Some(Replaying::Streaming));
    let chunk = |id: &str, text: &str, seq: u64| {
        json!({ "_onMessageChunk": [{ "sessionId": "s1", "role": "agent", "messageId": id, "content": { "type": "text", "text": text } }, seq] })
    };
    run(&mut state, chunk("msg_1", "lo", 21));
    run(&mut state, chunk("msg_2", "Next", 22));
    let texts: Vec<&Value> = state.messages["s1"].iter().map(|m| &m.blocks[0]["text"]).collect();
    assert_eq!(texts, ["hi", "Hello", "Next"]);
}

#[test]
fn a_compaction_inside_one_frame_settles_the_button() {
    let idle = CompactSignals { connected: true, ..CompactSignals::default() };
    for (status, phase) in [("failed", CompactPhase::Failed), ("completed", CompactPhase::Idle)] {
        let mut state = live();
        info(&mut state, json!({ "compaction": { "status": "failed" } }));
        let mut request = CompactRequest::default();
        assert!(request.request(0.0, idle));
        request.after(state.compaction_outcome("s1"));
        request.tick_with(0.1, idle, state.compaction_outcome("s1"));
        assert_eq!(request.phase(), CompactPhase::Pending, "an earlier outcome says nothing");

        info(&mut state, json!({ "compaction": { "status": "started" } }));
        info(&mut state, json!({ "compaction": { "status": status } }));
        assert_eq!(state.compaction_outcome("s1"), Some(Outcome { count: 2, failed: status == "failed" }));
        request.tick_with(0.2, idle, state.compaction_outcome("s1"));
        assert_eq!(request.phase(), phase);
    }
}
