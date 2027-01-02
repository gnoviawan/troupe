use super::*;

fn profile(mode: Value, approvals: &str) -> Object {
    json!({ "id": "oc", "agentId": "acp-registry:opencode", "mode": mode, "configOptions": {}, "approvals": approvals }).as_object().unwrap().clone()
}

fn modes() -> Value {
    modes_of(&[json!({ "id": "mode", "currentValue": "build", "options": [{ "value": "build", "name": "Build" }, { "value": "troupe-ask", "name": "Ask first", "description": "Asks." }] })]).unwrap()
}

#[test]
fn a_chosen_mode_that_does_not_ask_is_marked() {
    assert!(skips(&profile(json!("build"), "ask"), true));
    assert!(skips(&profile(json!("plan"), "ask"), true));
    assert!(!skips(&profile(Value::Null, "ask"), true));
    assert!(!skips(&profile(json!(ASK_MODE), "ask"), true));
    assert!(!skips(&profile(json!("plan"), "ask"), false));
    assert!(skips(&profile(Value::Null, "allowAll"), true));
}

#[test]
fn no_choice_shows_the_asking_mode() {
    let m = modes();
    assert_eq!(m["availableModes"][1]["description"], "Asks.");
    assert_eq!(shown(&profile(Value::Null, "ask"), Some(&m)).unwrap()["currentModeId"], ASK_MODE);
    assert_eq!(shown(&profile(Value::Null, "allowAll"), Some(&m)).unwrap()["currentModeId"], "build");
    assert_eq!(shown(&profile(json!("build"), "ask"), Some(&m)).unwrap()["currentModeId"], "build");
    assert_eq!(shown(&profile(json!(ASK_MODE), "ask"), None).unwrap()["availableModes"][0]["name"], "Ask first");
    assert_eq!(shown(&profile(Value::Null, "ask"), None), None);
}

#[test]
fn a_pick_replaces_one_kept_as_an_option() {
    let mut p = profile(Value::Null, "ask");
    assert_eq!(pick(&p, "plan").len(), 1);
    p.insert("configOptions".into(), json!({ "mode": "build", "effort": "high" }));
    assert!(unasked(&p));
    assert_eq!(pick(&p, ASK_MODE), vec![("mode", json!(ASK_MODE)), ("configOptions", json!({ "effort": "high" }))]);
}
