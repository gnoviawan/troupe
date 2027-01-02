use serde_json::{Value, json};

use crate::acp::{Env, Event, State};
use crate::Ids;

/// 2027-01-01T00:00:00Z.
const NOW: i64 = 1_798_761_600;
const SOON: i64 = NOW + 3600;
const LATER: i64 = NOW + 86_400;

struct NoIds;

impl Ids for NoIds {
    fn next_id(&mut self) -> String {
        unreachable!("these steps draw no ids")
    }
}

fn state(config: &str) -> State {
    let mut value = serde_json::to_value(State::default()).expect("a state");
    value["sessions"] = json!({ "s1": {
        "id": "s1", "agentId": "a1", "status": "active", "title": null, "activeTurn": false,
        "openTurnId": null, "lastError": null, "cwd": "/p", "projectId": "proj",
    } });
    value["sessionIndex"] = json!([{ "id": "s1", "agentConfigId": config }]);
    serde_json::from_value(value).expect("a state")
}

fn claude() -> State {
    state("acp-registry:claude-acp")
}

fn step(state: &mut State, event: Value) {
    let event: Event = serde_json::from_value(event).expect("an event");
    let mut ids = NoIds;
    let mut env = Env { now: (NOW * 1000) as f64, ids: &mut ids, server_history: true };
    crate::acp::step(state, event, &mut env);
}

fn limit(kind: &str, resets_at: Option<i64>) -> Value {
    json!({ "status": "rejected", "resetsAt": resets_at, "kind": kind, "percent": null, "overageInUse": false })
}

fn reached(state: &mut State, limit: Value) {
    step(state, json!({ "_onUsageUpdate": { "sessionId": "s1", "used": 0, "size": 0, "limitReached": limit } }));
}

fn failed(state: &mut State, provider: &str, data: Value) {
    step(
        state,
        json!({ "_onAgentError": { "agentId": "a1", "sessionId": "s1", "message": "You've hit your 5-hour limit",
            "code": -32003, "providerCode": provider, "data": data } }),
    );
}

fn raw(kind: &str, resets_at: i64) -> Value {
    json!({ "status": "rejected", "resetsAt": resets_at, "rateLimitType": kind, "overageStatus": "rejected", "isUsingOverage": false })
}

fn quota(kind: &str, resets_at: i64) -> Value {
    json!({ "errorKind": "rate_limit", "rateLimit": raw(kind, resets_at) })
}

fn held(state: &State) -> Value {
    state.session_usage.get("s1").and_then(|u| u.rate_limit.clone()).unwrap_or(Value::Null)
}

fn reset(state: &State) -> Option<i64> {
    held(state)["resetsAt"].as_f64().map(|at| at as i64)
}

#[test]
fn the_top_level_reset_and_its_window_win() {
    let mut s = claude();
    let mut data = quota("five_hour", SOON);
    data["poolId"] = json!("plan");
    data["meterId"] = json!("seven_day");
    data["resetsAt"] = json!("2027-01-02T00:00:00.000Z");
    failed(&mut s, "provider_quota_exceeded", data);
    assert_eq!(reset(&s), Some(LATER));
    assert_eq!(held(&s)["kind"], "seven_day");
    assert_eq!(held(&s)["status"], "rejected");
}

#[test]
fn an_older_adapters_rate_limit_is_read() {
    let mut s = claude();
    let mut data = quota("seven_day_opus", SOON);
    data["rateLimit"]["utilization"] = json!(0.5);
    failed(&mut s, "provider_quota_exceeded", data);
    assert_eq!(reset(&s), Some(SOON));
    assert_eq!(held(&s)["kind"], "seven_day_opus");
    assert_eq!(held(&s)["percent"].as_f64(), Some(50.0));
}

#[test]
fn a_session_limit_with_a_rejected_window_counts() {
    let mut s = claude();
    failed(&mut s, "provider_session_limit", quota("five_hour", SOON));
    assert_eq!(reset(&s), Some(SOON));
}

#[test]
fn an_error_without_a_reset_keeps_the_stored_limit() {
    let mut s = claude();
    reached(&mut s, limit("seven_day", Some(SOON)));
    failed(&mut s, "provider_quota_exceeded", json!({ "errorKind": "rate_limit" }));
    assert_eq!(held(&s), limit("seven_day", Some(SOON)));
    failed(&mut s, "provider_quota_exceeded", json!({ "errorKind": "rate_limit", "rateLimit": { "status": "allowed", "resetsAt": LATER } }));
    assert_eq!(held(&s), limit("seven_day", Some(SOON)));
}

#[test]
fn a_stale_allowed_rate_limit_in_the_error_keeps_the_rejected_limit() {
    let mut s = claude();
    reached(&mut s, limit("seven_day", Some(LATER)));
    step(
        &mut s,
        json!({ "_onAgentError": { "agentId": "a1", "sessionId": "s1", "message": "Internal error: limit",
            "code": -32603, "providerCode": "provider_quota_exceeded",
            "data": { "errorKind": "rate_limit", "rateLimit": { "status": "allowed", "resetsAt": SOON, "rateLimitType": "five_hour" } } } }),
    );
    assert_eq!(held(&s), limit("seven_day", Some(LATER)));
}

#[test]
fn a_stored_limit_that_reset_is_not_kept() {
    let mut s = claude();
    reached(&mut s, limit("seven_day", Some(NOW - 1)));
    failed(&mut s, "provider_quota_exceeded", json!({ "errorKind": "rate_limit" }));
    assert_eq!(reset(&s), None);
    assert_eq!(held(&s)["kind"], "five_hour");
}

#[test]
fn both_orders_end_at_the_same_limit() {
    let cases = [
        (limit("five_hour", Some(SOON)), quota("five_hour", SOON), SOON, "five_hour"),
        (limit("five_hour", Some(SOON)), quota("seven_day", LATER), LATER, "seven_day"),
        (limit("seven_day", Some(LATER)), quota("five_hour", SOON), LATER, "seven_day"),
        (limit("five_hour", None), quota("five_hour", SOON), SOON, "five_hour"),
        (limit("seven_day", Some(SOON)), json!({ "errorKind": "rate_limit" }), SOON, "seven_day"),
    ];
    for (live, data, at, kind) in cases {
        let mut first = claude();
        reached(&mut first, live.clone());
        failed(&mut first, "provider_quota_exceeded", data.clone());
        let mut second = claude();
        failed(&mut second, "provider_quota_exceeded", data);
        reached(&mut second, live);
        for s in [&first, &second] {
            assert_eq!((reset(s), held(s)["kind"].as_str()), (Some(at), Some(kind)));
        }
    }
}

#[test]
fn an_allowed_report_still_replaces_a_limit() {
    let mut s = claude();
    reached(&mut s, limit("five_hour", Some(SOON)));
    let allowed = json!({ "status": "allowed", "resetsAt": SOON });
    step(&mut s, json!({ "_onUsageUpdate": { "sessionId": "s1", "used": 5, "size": 10, "rateLimit": allowed } }));
    assert_eq!(held(&s), allowed);
}
