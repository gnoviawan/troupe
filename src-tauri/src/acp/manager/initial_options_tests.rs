use serde_json::json;

use super::*;

fn wire(initial: &InitialOptions) -> Value {
    json!(initial.wire())
}

#[test]
fn the_model_goes_first_and_what_decides_approvals_stays_out() {
    let saved = json!([
        { "id": "mode", "category": "mode", "currentValue": "default" },
        { "id": "effort", "category": "thought_level", "currentValue": "high" },
        { "id": "fast", "currentValue": true },
        { "id": "auto_approve", "currentValue": false },
        { "id": "model", "category": "model", "currentValue": "sonnet" },
        { "id": "effort", "currentValue": "low" },
        { "id": "odd", "currentValue": 3 },
    ]);
    assert_eq!(
        wire(&InitialOptions::of_saved(saved.as_array().unwrap())),
        json!([
            { "configId": "model", "value": "sonnet" },
            { "configId": "effort", "value": "high" },
            { "configId": "fast", "type": "boolean", "value": true },
        ])
    );
}

#[test]
fn a_new_session_asks_for_its_model_before_its_mode() {
    assert_eq!(
        wire(&InitialOptions::for_new(Some("haiku"), "default")),
        json!([
            { "configId": "model", "value": "haiku" },
            { "configId": "mode", "value": "default" },
        ])
    );
    assert_eq!(InitialOptions::for_new(None, "default").len(), 1);
}

#[test]
fn only_an_agent_that_advertises_them_gets_initial_options() {
    let initial = InitialOptions::for_new(Some("haiku"), "default");
    assert!(initial
        .clone()
        .for_agent(&AgentCapabilities::default())
        .is_empty());
    let caps: AgentCapabilities =
        serde_json::from_value(json!({ "sessionCapabilities": { "options": {} } })).unwrap();
    assert_eq!(initial.clone().for_agent(&caps), initial);
}

#[test]
fn applied_values_are_counted_from_the_answer() {
    let initial = InitialOptions::for_new(Some("haiku"), "default");
    let reported: Vec<SessionConfigOption> = serde_json::from_value(json!([
        { "id": "model", "name": "Model", "type": "select", "currentValue": "haiku",
          "options": [{ "value": "haiku", "name": "Haiku" }] },
        { "id": "mode", "name": "Mode", "type": "select", "currentValue": "auto",
          "options": [{ "value": "auto", "name": "Auto" }] },
    ]))
    .unwrap();
    assert_eq!(initial.applied(Some(&reported)), 1);
    assert_eq!(initial.applied(None), 0);
}
