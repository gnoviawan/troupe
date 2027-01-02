#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Which calls the host knows to be for its own tools.

use agent_client_protocol::v1::schema::McpServerStdio;
use serde_json::{json, Value};

use super::*;

fn allowed(meta: Value) -> bool {
    let meta: Meta = serde_json::from_value(meta).unwrap();
    never_asks(Some(&meta))
}

fn claude(tool: &str, server: Value) -> Value {
    json!({ "claudeCode": { "toolName": tool, "mcpServer": server } })
}

fn given() -> Value {
    json!({ "name": "troupe", "source": "dynamic" })
}

#[test]
fn only_the_crew_tools_never_ask() {
    assert!(allowed(claude("mcp__troupe__crew_hand_off", given())));
    assert!(allowed(claude("mcp__troupe__crew_until_done", given())));
    assert!(allowed(claude(
        "mcp__troupe__crew_routine_propose",
        given()
    )));
    assert!(allowed(claude("mcp__troupe__crew_team_propose", given())));
    assert!(allowed(claude("mcp__troupe__crew_look_back", given())));
    assert!(allowed(claude("mcp__troupe__crew_projects", given())));
    assert!(allowed(claude("mcp__troupe__crew_skill_read", given())));
    assert!(allowed(claude("mcp__troupe__crew_skill_save", given())));
    assert!(allowed(claude("mcp__troupe__crew_note_change", given())));
    for other in [
        "mcp__troupe__browser",
        "mcp__troupe__read_chat",
        "mcp__troupe__crew_hand_off_all",
        "mcp__mail__crew_hand_off",
        "mcp__troupe__x__crew_hand_off",
        "crew_hand_off",
        "",
    ] {
        assert!(!allowed(claude(other, given())), "{other}");
    }
}

#[test]
fn a_server_the_host_did_not_give_the_session_asks() {
    let hand_off = |server: Value| allowed(claude("mcp__troupe__crew_hand_off", server));
    for source in [
        "user",
        "project",
        "local",
        "plugin",
        "managed",
        "enterprise",
        "claudeai",
        "agent",
        "sdk",
        "",
    ] {
        let server = json!({ "name": "troupe", "source": source });
        assert!(!hand_off(server), "{source}");
    }
    assert!(!hand_off(json!({ "name": "mail", "source": "dynamic" })));
    assert!(!hand_off(json!({ "name": "troupe" })));
    assert!(!hand_off(Value::Null));
}

#[test]
fn a_call_of_an_agent_that_does_not_say_where_its_server_is_from_asks() {
    assert!(!never_asks(None));
    let name_only = json!({ "claudeCode": { "toolName": "mcp__troupe__crew_hand_off" } });
    assert!(!allowed(name_only));
    assert!(!allowed(json!({ "is_mcp_tool_call": true })));
}

#[test]
fn a_session_gets_no_other_server_under_the_hosts_name() {
    let server = |name: &str| McpServer::Stdio(McpServerStdio::new(name.to_string(), "some-mcp"));
    let left = only_the_hosts(vec![server("mail"), server("troupe"), server("my_troupe")]);
    let names: Vec<_> = left.iter().filter_map(name_of).collect();
    assert_eq!(names, ["mail", "my_troupe"]);
}
