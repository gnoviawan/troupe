#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Which reported calls count as the host's own tools.

use serde_json::json;

use super::*;
use crate::automation::mcp::parse_registry;

fn meta(value: Value) -> Meta {
    serde_json::from_value(value).unwrap()
}

fn named(name: &str) -> bool {
    McpCall::from_name(name).is_some_and(|call| call.never_asks(&[]))
}

#[test]
fn only_the_two_crew_tools_of_the_hosts_own_server_never_ask() {
    assert!(named("mcp__troupe__crew_hand_off"));
    assert!(named("mcp__troupe__crew_routine_propose"));
    for other in [
        "mcp__troupe__browser",
        "mcp__troupe__crew_hand_off_all",
        "mcp__mail__crew_hand_off",
        "mcp__my_troupe__crew_hand_off",
        "mcp__troupe__x__crew_hand_off",
        "troupe__crew_hand_off",
        "crew_hand_off",
        "",
    ] {
        assert!(!named(other), "{other}");
    }
}

#[test]
fn a_marked_call_is_read_from_its_input() {
    let input =
        json!({ "server": "troupe", "tool": "crew_hand_off", "arguments": { "to": "ben" } });
    let marked = meta(json!({ "is_mcp_tool_call": true }));
    let call = McpCall::from_marked(Some(&marked), Some(&input)).unwrap();
    assert!(call.never_asks(&[]));

    let other = json!({ "server": "mail", "tool": "crew_hand_off" });
    let call = McpCall::from_marked(Some(&marked), Some(&other)).unwrap();
    assert!(!call.never_asks(&[]));

    // Without the adapter's mark the input is only what the model wrote.
    let unmarked = meta(json!({ "is_mcp_tool_call": false }));
    assert_eq!(McpCall::from_marked(Some(&unmarked), Some(&input)), None);
    assert_eq!(McpCall::from_marked(None, Some(&input)), None);
    assert_eq!(McpCall::from_marked(Some(&marked), None), None);
    let nameless = json!({ "server": "troupe" });
    assert_eq!(McpCall::from_marked(Some(&marked), Some(&nameless)), None);
}

#[test]
fn a_users_server_with_the_hosts_name_takes_the_allowance_away() {
    let registry = |name: &str| {
        parse_registry(&json!({ "_version": 1, "data": [
            { "id": "one", "name": name, "command": "some-mcp" }
        ] }))
    };
    let call = McpCall::from_name("mcp__troupe__crew_hand_off").unwrap();
    assert!(!call.never_asks(&registry("troupe")));
    assert!(call.never_asks(&registry("mail")));
}
