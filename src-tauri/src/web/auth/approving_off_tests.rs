use super::*;
use serde_json::json;

#[test]
fn only_policy_operations_that_ask_less_are_marked() {
    for op in [
        json!({ "op": "add_origin", "origin": "https://example.com" }),
        json!({ "op": "add_preapproval", "action": "submit", "origin": "https://example.com" }),
        json!({ "op": "add_app", "app": "Notes" }),
        json!({ "op": "set_enabled", "enabled": true }),
        json!({ "op": "set_ask_before_opening_sites", "enabled": false }),
        json!({ "op": "set_ask_before_driving_apps", "enabled": false }),
    ] {
        assert!(policy_op_asks_less(&op), "{op}");
    }
    for op in [
        json!({ "op": "remove_origin", "origin": "https://example.com" }),
        json!({ "op": "remove_preapproval", "action": "submit", "origin": "https://example.com" }),
        json!({ "op": "remove_app", "app": "Notes" }),
        json!({ "op": "set_enabled", "enabled": false }),
        json!({ "op": "set_ask_before_opening_sites", "enabled": true }),
        json!({ "op": "set_show_agent_overlay", "enabled": false }),
        json!("not an operation"),
    ] {
        assert!(!policy_op_asks_less(&op), "{op}");
    }
}
