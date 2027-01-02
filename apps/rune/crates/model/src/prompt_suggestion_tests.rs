use std::collections::BTreeMap;

use serde_json::{Value, json};

use super::*;

fn session(extra: Value) -> Session {
    let mut base = json!({
        "id": "sess-1",
        "agentId": "agent-1",
        "status": "active",
        "title": null,
        "activeTurn": false,
        "openTurnId": null,
        "latestPromptTurnId": "turn-1"
    });
    for (k, v) in extra.as_object().expect("object") {
        base[k] = v.clone();
    }
    serde_json::from_value(base).expect("a session")
}

fn update(texts: &[&str], agent: &str) -> Update {
    parse(&json!({
        "agentId": agent,
        "sessionId": "sess-1",
        "suggestions": texts.iter().map(|t| json!({ "text": t })).collect::<Vec<_>>()
    }))
    .expect("a prompt_suggestions payload")
}

fn hold() -> Held {
    Held { agent_id: "agent-1".into(), text: "Run the tests".into(), turn_id: Some("turn-1".into()) }
}

#[test]
fn parse_reads_the_payload_and_refuses_a_wrong_shape() {
    assert_eq!(update(&["a", "b"], "agent-1").texts, ["a", "b"]);
    assert!(parse(&json!({ "agentId": "a", "sessionId": "s" })).is_none());
    assert!(parse(&json!({ "sessionId": "s", "suggestions": [] })).is_none());
}

#[test]
fn holds_the_first_non_blank_suggestion_stamped_with_the_latest_turn() {
    let mut held = BTreeMap::new();
    assert!(apply(&mut held, &update(&["  ", " Run the tests ", "Commit"], "agent-1"), Some(&session(json!({})))));
    assert_eq!(held.get("sess-1"), Some(&hold()));
}

#[test]
fn an_empty_list_withdraws() {
    let mut held = BTreeMap::from([("sess-1".to_owned(), hold())]);
    assert!(apply(&mut held, &update(&[], "agent-1"), Some(&session(json!({})))));
    assert!(held.is_empty());
    assert!(!apply(&mut held, &update(&[], "agent-1"), Some(&session(json!({})))));
}

#[test]
fn ignores_another_agent_or_an_unknown_chat() {
    let mut held = BTreeMap::new();
    assert!(!apply(&mut held, &update(&["x"], "agent-2"), Some(&session(json!({})))));
    assert!(!apply(&mut held, &update(&["x"], "agent-1"), None));
    assert!(held.is_empty());
}

#[test]
fn offers_it_only_on_an_idle_chat_that_sent_nothing_since() {
    let hold = hold();
    assert_eq!(offered(Some(&hold), Some(&session(json!({})))), Some("Run the tests"));
    assert_eq!(offered(Some(&hold), Some(&session(json!({ "openTurnId": "turn-2" })))), None);
    assert_eq!(offered(Some(&hold), Some(&session(json!({ "activeTurn": true })))), None);
    assert_eq!(offered(Some(&hold), Some(&session(json!({ "agentWorking": true })))), None);
    assert_eq!(offered(Some(&hold), Some(&session(json!({ "latestPromptTurnId": "turn-2" })))), None);
    assert_eq!(offered(Some(&hold), Some(&session(json!({ "agentId": "agent-2" })))), None);
    assert_eq!(offered(None, Some(&session(json!({})))), None);
}

#[test]
fn the_setting_is_on_by_default_and_survives_validation_and_other_saves() {
    use super::{SETTING, enabled};
    use crate::settings::{Effect, Event, Read, State, step};
    use serde_json::json;
    let written = |fx: Vec<Effect>| {
        fx.into_iter().find_map(|e| match e {
            Effect::Write { record, .. } => Some(record),
            _ => None,
        })
    };
    let mut settings = State::default();
    step(&mut settings, Event::Loaded { read: Read::Missing, system_dark: true });
    assert!(enabled(&settings), "on by default");
    let record = written(step(&mut settings, Event::UpdateSetting(SETTING.into(), json!(false)))).expect("saved");
    assert_eq!(record[SETTING], json!(false));

    // A stored record that validation rewrites keeps the key.
    let mut stored = serde_json::Value::Object(record);
    stored["appearanceMode"] = json!("system");
    let mut again = State::default();
    let fx = step(&mut again, Event::Loaded { read: Read::Found(stored), system_dark: true });
    assert!(!enabled(&again));
    assert_eq!(written(fx).expect("rewritten")[SETTING], json!(false));
    let record = written(step(&mut again, Event::UpdateSetting("editorAutoSave".into(), json!(true)))).expect("saved");
    assert_eq!(record[SETTING], json!(false));

    step(&mut again, Event::Reset);
    assert!(enabled(&again), "a reset turns it on again");
}
