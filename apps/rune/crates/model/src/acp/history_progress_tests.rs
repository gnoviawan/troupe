use serde_json::{Value, json};

use super::types::{PlanEntry, SessionStatus, UsageCost};
use super::{Env, Event, State, step};
use crate::Ids;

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

fn install(state: &mut State, payload: &Value) {
    assert!(state.install_history("s1", payload, true, &mut Vec::new()).is_some());
    state.sessions.get_mut("s1").expect("the chat").status = SessionStatus::Active;
}

fn update(state: &mut State, event: Value) {
    let mut ids = Counter(0);
    let mut env = Env { now: 1_000.0, ids: &mut ids, server_history: false };
    let event: Event = serde_json::from_value(json!({ "_onUsageUpdate": event })).expect("an event");
    step(state, event, &mut env);
}

fn usd(amount: f64) -> Option<UsageCost> {
    Some(UsageCost { amount, currency: "USD".into() })
}

fn entries(content: &str, status: &str) -> Value {
    json!([{ "content": content, "status": status, "priority": "medium" }])
}

fn plan_of(state: &State) -> Option<Value> {
    state.plans.get("s1").map(|plan| serde_json::to_value(plan).expect("a plan"))
}

#[test]
fn a_reopened_chat_shows_the_usage_its_payload_carries() {
    let mut state = State::default();
    install(&mut state, &payload(json!({ "usage": { "used": 1200, "size": 200000, "cost": { "amount": 0.5, "currency": "USD" }, "seq": 7 } })));
    let usage = state.session_usage.get("s1").expect("the payload's usage");
    assert_eq!((usage.used, usage.size, usage.baseline_used), (1200.0, 200000.0, 1200.0));
    assert_eq!(usage.cost, usd(0.5));
    assert_eq!(usage.source, "reported");
    assert_eq!(usage.rate_limit, None);

    update(&mut state, json!({ "sessionId": "s1", "used": 1500, "size": 200000 }));
    assert_eq!(state.session_usage["s1"].baseline_used, 1200.0, "the next report counts from it");
}

#[test]
fn payload_usage_without_tokens_installs_nothing() {
    for usage in [json!({ "used": 0, "size": 100, "seq": 1 }), json!({ "used": 5, "size": 0 }), json!("x"), Value::Null] {
        let mut state = State::default();
        install(&mut state, &payload(json!({ "usage": usage })));
        assert!(state.session_usage.is_empty());
    }
}

#[test]
fn payload_usage_refreshes_held_usage_and_keeps_what_it_leaves_out() {
    let mut state = State::default();
    install(&mut state, &payload(json!({})));
    update(&mut state, json!({ "sessionId": "s1", "used": 100, "size": 1000, "cost": { "amount": 0.2, "currency": "USD" }, "rateLimit": { "status": "allowed" } }));
    install(&mut state, &payload(json!({ "usage": { "used": 300, "size": 1000, "seq": 9 } })));
    let usage = &state.session_usage["s1"];
    assert_eq!((usage.used, usage.baseline_used), (300.0, 100.0));
    assert_eq!(usage.cost, usd(0.2));
    assert_eq!(usage.rate_limit, Some(json!({ "status": "allowed" })));
}

#[test]
fn an_update_that_omits_cost_keeps_the_previous_one() {
    let mut state = State::default();
    install(&mut state, &payload(json!({})));
    update(&mut state, json!({ "sessionId": "s1", "used": 100, "size": 1000, "cost": { "amount": 0.25, "currency": "USD" } }));
    update(&mut state, json!({ "sessionId": "s1", "used": 200, "size": 1000 }));
    assert_eq!(state.session_usage["s1"].cost, usd(0.25));
    update(&mut state, json!({ "sessionId": "s1", "used": 250, "size": 1000, "cost": null }));
    assert_eq!(state.session_usage["s1"].cost, usd(0.25));
    update(&mut state, json!({ "sessionId": "s1", "used": 300, "size": 1000, "cost": { "amount": 0.4, "currency": "USD" } }));
    assert_eq!(state.session_usage["s1"].cost, usd(0.4));
    // A cost the agent reports as nothing still clears it, as the recorded vectors have it.
    update(&mut state, json!({ "sessionId": "s1", "used": 400, "size": 1000, "cost": { "amount": 0, "currency": "USD" } }));
    assert_eq!(state.session_usage["s1"].cost, None);
}

#[test]
fn a_reopened_chat_takes_the_payloads_plan() {
    let mut state = State::default();
    install(&mut state, &payload(json!({ "plan": { "entries": entries("ship", "in_progress"), "seq": 5 } })));
    assert_eq!(plan_of(&state), Some(entries("ship", "pending")), "a stopped turn runs no step");

    let mut live = payload(json!({ "plan": { "entries": entries("ship", "in_progress"), "seq": 5 } }));
    live["metadata"]["turnActive"] = json!(true);
    let mut state = State::default();
    install(&mut state, &live);
    assert_eq!(plan_of(&state), Some(entries("ship", "in_progress")));
}

#[test]
fn a_better_plan_source_wins_over_the_payloads() {
    let stored = json!({ "entries": entries("stored", "pending"), "seq": 5 });
    let mut state = State::default();
    let held: Vec<PlanEntry> = serde_json::from_value(entries("held", "pending")).expect("a plan");
    state.plans.insert("s1".into(), held);
    install(&mut state, &payload(json!({ "plan": stored })));
    assert_eq!(plan_of(&state), Some(entries("held", "pending")));

    let fence = format!("done\n\n```termul-plan\n{}\n```", entries("fenced", "pending"));
    let mut state = State::default();
    install(&mut state, &payload(json!({ "plan": stored, "messages": [message("m1", "user", 1, "hi"), message("m2", "agent", 2, &fence)] })));
    assert_eq!(plan_of(&state), Some(entries("fenced", "pending")));
}

#[test]
fn an_empty_or_unreadable_payload_plan_installs_nothing() {
    for plan in [json!({ "entries": [], "seq": 3 }), json!({ "entries": "x" }), json!({ "entries": [3] }), json!(7)] {
        let mut state = State::default();
        install(&mut state, &payload(json!({ "plan": plan })));
        assert_eq!(plan_of(&state), None);
    }
}
