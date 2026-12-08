use serde_json::{Value, json};

use super::super::{Env, Event, State};
use crate::Ids;

struct NoIds;

impl Ids for NoIds {
    fn next_id(&mut self) -> String {
        unreachable!("these steps draw no ids")
    }
}

fn step(state: &mut State, event: Event) {
    let mut ids = NoIds;
    let mut env = Env { now: 1_000.0, ids: &mut ids, server_history: true };
    super::super::step(state, event, &mut env);
}

fn request(meta: Value, options: Value) -> Event {
    serde_json::from_value(json!({
        "_onPermissionRequest": [{
            "agentId": "a1",
            "sessionId": "s1",
            "requestId": "host:comu-1",
            "options": options,
            "_meta": meta,
        }, null],
    }))
    .expect("permission request event")
}

fn comu_meta() -> Value {
    json!({ "termul": { "origin_kind": "comu", "comu": { "appName": "Notes", "appId": "com.apple.Notes", "action": "drive_app", "toolName": "comu_type_text" } } })
}

#[test]
fn a_comu_ticket_waits_as_a_consent_not_an_approval() {
    let mut state = State::default();
    step(&mut state, request(comu_meta(), json!([{ "optionId": "allow_session" }, { "optionId": "deny" }, { "optionId": "bogus" }])));
    assert!(state.pending_permissions.is_empty(), "no agent approval card");
    let ticket = &state.pending_comu_consents["host:comu-1"];
    assert_eq!(ticket["appName"], "Notes");
    assert_eq!(ticket["toolName"], "comu_type_text");
    assert_eq!(ticket["options"], json!(["allow_session", "deny"]));
}

#[test]
fn unknown_fields_fall_back_like_react() {
    let mut state = State::default();
    let meta = json!({ "termul": { "origin_kind": "comu", "comu": { "appName": "X", "appId": "x", "action": "weird" } } });
    step(&mut state, request(meta, json!([])));
    let ticket = &state.pending_comu_consents["host:comu-1"];
    assert_eq!(ticket["action"], "drive_app");
    assert_eq!(ticket["toolName"], "comu_click");
    assert_eq!(ticket["options"], json!(["allow_session", "allow_project", "deny"]));
}

#[test]
fn a_ticket_without_an_app_stays_an_ordinary_request() {
    let mut state = State::default();
    let meta = json!({ "termul": { "origin_kind": "comu", "comu": { "appId": "x" } } });
    step(&mut state, request(meta, json!([])));
    assert!(state.pending_comu_consents.is_empty());
    assert_eq!(state.pending_permissions.len(), 1);
}

#[test]
fn the_ticket_closed_event_drops_it() {
    let mut state = State::default();
    step(&mut state, request(comu_meta(), json!([])));
    let closed: Event = serde_json::from_value(json!({ "_onBrowserTicketClosed": { "requestId": "host:comu-1" } })).expect("closed event");
    step(&mut state, closed);
    assert!(state.pending_comu_consents.is_empty());
}
