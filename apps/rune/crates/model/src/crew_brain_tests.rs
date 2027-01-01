use std::collections::BTreeMap;

use serde_json::{Value, json};

use super::{Brain, decides_asking};
use crate::crew::CrewMemberView;

fn mia(brain: Value) -> CrewMemberView {
    serde_json::from_value(json!({ "id": "mia", "name": "Mia", "title": "Admin", "brain": brain, "canAsk": ["leo"] })).expect("a member")
}

fn values(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs.iter().map(|(id, value)| ((*id).to_owned(), (*value).to_owned())).collect()
}

#[test]
fn a_model_and_its_ai_are_one_change_that_leaves_the_rest_of_the_record() {
    let member = mia(json!({ "agentId": "claude", "model": "opus", "mode": "plan", "configOptions": { "effort": "high" }, "extra": 1 }));
    let next = Brain::of(&member).picked("codex", "gpt", values(&[("reasoning", "low")]));
    let record = next.on(&member);
    assert_eq!(record["brain"], json!({ "agentId": "codex", "model": "gpt", "mode": null, "configOptions": { "reasoning": "low" }, "extra": 1 }));
    assert_eq!(record["canAsk"], json!(["leo"]));
}

#[test]
fn another_model_of_the_same_ai_keeps_how_long_it_thinks_and_its_mode() {
    let member = mia(json!({ "agentId": "claude", "model": "opus", "mode": "plan", "configOptions": { "effort": "high" } }));
    let record = Brain::of(&member).picked("claude", "sonnet", BTreeMap::new()).on(&member);
    assert_eq!(record["brain"], json!({ "agentId": "claude", "model": "sonnet", "mode": "plan", "configOptions": { "effort": "high" } }));
}

#[test]
fn no_model_is_the_usual_one_of_the_ai() {
    let member = mia(json!({ "agentId": "claude", "model": "opus" }));
    let record = Brain::of(&member).picked("claude", "", BTreeMap::new()).on(&member);
    assert_eq!(record["brain"]["model"], Value::Null);
}

#[test]
fn a_level_is_added_to_what_is_set() {
    let member = mia(json!({ "agentId": "claude", "configOptions": { "fast": "true" } }));
    let record = Brain::of(&member).with_option("effort", "low").on(&member);
    assert_eq!(record["brain"]["configOptions"], json!({ "fast": "true", "effort": "low" }));
}

#[test]
fn a_pick_never_changes_when_the_ai_asks() {
    let star = values(&[("approval_policy", "never"), ("mode", "bypassPermissions"), ("effort", "high")]);
    let next = Brain::default().picked("codex", "gpt", star);
    assert_eq!(next.options, values(&[("effort", "high")]));
    assert!(decides_asking("sandbox_mode"));
    assert!(!decides_asking("fast_mode"));
}

#[test]
fn a_record_without_a_brain_takes_one() {
    let member: CrewMemberView = serde_json::from_value(json!({ "id": "mia", "name": "Mia" })).expect("a member");
    assert_eq!(Brain::of(&member), Brain::default());
    let record = Brain::default().picked("claude", "", BTreeMap::new()).on(&member);
    assert_eq!(record["brain"], json!({ "agentId": "claude", "mode": null, "model": null, "configOptions": {} }));
}
