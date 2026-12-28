use serde_json::{Value, json};

use super::OwnOptions;

#[test]
fn a_chat_starts_from_the_agents_record_and_keeps_only_its_own_picks() {
    let mut own = OwnOptions::default();
    assert_eq!(own.record("a"), None, "not known before the agent's record was read");
    own.picked("a", &json!({ "modeId": "plan" }));
    let first = json!({ "modelId": "opus", "modeId": "ask", "configValues": { "effort": "high" } });
    let started = json!({ "modelId": "opus", "modeId": "plan", "configValues": { "effort": "high" } });
    assert_eq!(own.read("a", &first), started, "a pick made before the read is the chat's");

    // Another chat of the agent picked something else since.
    let later = json!({ "modelId": "sonnet", "configValues": { "effort": "low" } });
    assert_eq!(own.read("a", &later), started);
    assert_eq!(own.read("b", &later), later, "a new chat starts from it");

    own.picked("a", &json!({ "configValues": { "fast": "true" }, "modelValues": { "opus": { "effort": "max" } } }));
    let record = own.record("a").expect("known");
    assert_eq!(record["configValues"], json!({ "effort": "high", "fast": "true" }));
    assert_eq!(record["modelValues"], json!({ "opus": { "effort": "max" } }));

    own.forget("a");
    assert_eq!(own.record("a"), None);
}

/// An agent with nothing saved: what another chat saves later isn't this chat's.
#[test]
fn a_chat_that_found_no_record_takes_none_later() {
    let mut own = OwnOptions::default();
    assert_eq!(own.read("a", &Value::Null), json!({}));
    assert_eq!(own.read("a", &json!({ "modelId": "sonnet" })), json!({}));
}
