//! What an agent is given of `crew_until_done`.

use serde_json::{json, Value};

use super::super::super::tests::list_tools;
use super::*;
use crate::acp::host_mcp::crew_until_done::{UntilDoneNext, IS_ON};
use crate::acp::host_mcp::gateway_harness::Harness;

/// Turned on once a job has rounds and a card. Then this test goes, and the
/// tool gets its rows in the lists of `tests.rs` and `tool_marks_tests.rs`.
#[test]
fn the_tool_is_off_so_no_agent_has_it() {
    let (harness, configs) = Harness::new(&[("mcp-until-done-off", None)]);
    let tools = harness.runtime.block_on(list_tools(configs[0].clone()));
    let is_listed = tools.iter().any(|tool| tool["name"] == "crew_until_done");
    assert_eq!((is_listed, IS_ON), (false, false));
}

fn served() -> Value {
    let tools = TermulPlanServer::until_done_tool_router().list_all();
    assert_eq!(tools.len(), 1);
    serde_json::to_value(&tools[0]).unwrap()
}

/// So no agent asks the user about the call itself.
#[test]
fn the_tool_is_marked_closed() {
    let tool = served();
    assert_eq!(tool["name"], "crew_until_done");
    let marks = &tool["annotations"];
    for mark in ["readOnlyHint", "destructiveHint", "openWorldHint"] {
        assert_eq!(marks[mark], false, "{mark}");
    }
}

/// Every agent carries it in every chat.
#[test]
fn what_an_agent_is_told_of_the_tool_stays_short() {
    let tool = served();
    let description = tool["description"].as_str().unwrap().len();
    let schema = tool["inputSchema"].to_string().len();
    assert!(description <= 500, "{description}");
    assert!(schema <= 1_700, "{schema}");
}

#[test]
fn an_agent_may_leave_out_all_it_does_not_need() {
    let input = json!({ "goal": "Three suppliers", "parts": [{ "text": "Gayo", "done": false }],
                        "next": "ask_user" });
    let input: UntilDoneInput = serde_json::from_value(input).unwrap();
    assert_eq!(input.next, UntilDoneNext::AskUser);
    assert!(input.total.is_none() && input.user_said.is_none());
    let unknown = json!({ "goal": "Three", "parts": [], "next": "sleep" });
    assert!(serde_json::from_value::<UntilDoneInput>(unknown).is_err());
}
