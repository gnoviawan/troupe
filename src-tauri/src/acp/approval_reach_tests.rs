#![allow(clippy::unwrap_used, clippy::expect_used)]
use super::*;
use serde_json::json;

fn controls(modes: Value, options: Value) -> SessionControls {
    SessionControls {
        config_options: Some(options),
        modes: Some(modes),
        models: None,
        controls_seq: 1,
    }
}

#[test]
fn modes_are_ordered_by_how_much_they_ask() {
    for asks in ["default", "plan", "ask", "read-only", "on-request", "some-agent-mode"] {
        assert_eq!(mode_reach(asks), ASKS, "{asks}");
    }
    for partly in ["acceptEdits", "auto", "agent", "workspace-write", "auto_edit"] {
        assert_eq!(mode_reach(partly), PARTLY, "{partly}");
    }
    for never in [
        "bypassPermissions",
        "agent-full-access",
        "danger-full-access",
        "yolo",
        "never",
        "https://agent.example/session-modes#autopilot",
    ] {
        assert_eq!(mode_reach(never), NEVER_ASKS, "{never}");
    }
}

#[test]
fn a_setup_takes_the_widest_of_its_mode_and_approval_options() {
    let options = |id: &str, value: &str| BTreeMap::from([(id.to_string(), value.to_string())]);
    assert_eq!(setup_reach(None, &BTreeMap::new()), ASKS);
    assert_eq!(setup_reach(Some("plan"), &options("approval_policy", "never")), NEVER_ASKS);
    assert_eq!(setup_reach(Some("acceptEdits"), &options("mode", "default")), PARTLY);
    // A model or effort named "auto" says nothing about approvals.
    assert_eq!(setup_reach(None, &options("model", "auto")), ASKS);
    assert_eq!(setup_reach(None, &options("effort", "auto")), ASKS);
}

#[test]
fn the_current_mode_is_the_stricter_of_its_two_reports() {
    assert_eq!(current_mode_reach(None), ASKS);
    let both = controls(
        json!({ "currentModeId": "default" }),
        json!([{ "id": "mode", "currentValue": "bypassPermissions" }]),
    );
    assert_eq!(current_mode_reach(Some(&both)), ASKS);
    let same = controls(
        json!({ "currentModeId": "acceptEdits" }),
        json!([{ "id": "mode", "currentValue": "acceptEdits" }]),
    );
    assert_eq!(current_mode_reach(Some(&same)), PARTLY);
}

#[test]
fn an_option_asks_less_only_when_it_rises_above_its_own_value() {
    let now = controls(
        json!({ "currentModeId": "acceptEdits" }),
        json!([
            { "id": "access", "category": "mode", "currentValue": "acceptEdits" },
            { "id": "approval_policy", "currentValue": "on-request" },
            { "id": "model", "category": "model", "currentValue": "small" },
        ]),
    );
    let less = |id: &str, value: Value| option_asks_less(Some(&now), id, &value);
    assert!(less("access", json!("bypassPermissions")));
    assert!(less("mode", json!("bypassPermissions")));
    assert!(less("approval_policy", json!("never")));
    assert!(less("auto_approval", json!(true)));
    assert!(!less("access", json!("acceptEdits")));
    assert!(!less("access", json!("default")));
    assert!(!less("approval_policy", json!("untrusted")));
    assert!(!less("model", json!("auto")));
    assert!(option_asks_less(None, "mode", &json!("acceptEdits")));
}
