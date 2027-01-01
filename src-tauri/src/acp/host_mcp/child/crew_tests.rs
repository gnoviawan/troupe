//! `crew_hand_off`, `crew_look_back` and `crew_projects` as an agent calls them: an MCP client on the child's stdio
//! transport, through the real parent.

use serde_json::{json, Value};

use super::super::tests::{read_json_id, send_line, with_mcp_session};
use super::super::ChildConfig;
use crate::acp::host_mcp::gateway_harness::Harness;

/// `(is_error, reply)` of one call.
async fn hand_off(config: ChildConfig) -> (bool, Value) {
    let arguments = json!({
        "to": "ben", "title": "Check the stock", "message": "How many are left?"
    });
    call(config, "crew_hand_off", arguments).await
}

async fn look_back(config: ChildConfig) -> (bool, Value) {
    call(config, "crew_look_back", json!({ "query": "stock" })).await
}

async fn call(config: ChildConfig, tool: &'static str, arguments: Value) -> (bool, Value) {
    let (tx, rx) = tokio::sync::oneshot::channel();
    with_mcp_session(config, |mut writer, mut reader| async move {
        let request = json!({
            "jsonrpc": "2.0", "id": 100, "method": "tools/call",
            "params": { "name": tool, "arguments": arguments },
        });
        send_line(&mut writer, &request.to_string()).await;
        let _ = tx.send(read_json_id(&mut reader, 100).await);
    })
    .await;
    let reply = rx.await.unwrap();
    let text = reply["result"]["content"][0]["text"].as_str().unwrap();
    (
        reply["result"]["isError"] == true,
        serde_json::from_str(text).unwrap(),
    )
}

/// A session that was compacted in the middle of a turn may have lost what the
/// chat was told. The tools come with every step.
#[test]
fn the_tool_that_looks_elsewhere_says_that_what_was_said_there_stays_there() {
    let (harness, configs) = Harness::new(&[("mcp-look-back-says", None)]);
    let (tx, rx) = tokio::sync::oneshot::channel();
    harness.runtime.block_on(with_mcp_session(
        configs[0].clone(),
        |mut writer, mut reader| async move {
            let request = json!({ "jsonrpc": "2.0", "id": 100, "method": "tools/list" });
            send_line(&mut writer, &request.to_string()).await;
            let _ = tx.send(read_json_id(&mut reader, 100).await);
        },
    ));
    let reply = rx.blocking_recv().unwrap();
    let mut tools = reply["result"]["tools"].as_array().unwrap().iter();
    let look_back = tools.find(|tool| tool["name"] == "crew_look_back").unwrap();
    let says = look_back["description"].as_str().unwrap();
    let rule = "never tell in a group what was said in another place";
    assert!(says.contains(rule), "{says}");
}

/// This test binary installs no transcripts, so a member's call gets as far
/// as those.
#[test]
fn a_member_hands_off_in_its_own_chat_and_nowhere_else() {
    let crew = crate::crew::installed_for_test();
    let view = crew
        .upsert_member(crate::crew::test_member("mcp-hand-off"), None)
        .unwrap();
    let hire = view.state.member("mcp-hand-off").unwrap().created_at;
    let member = crate::crew::MemberId::parse("mcp-hand-off").unwrap();
    crew.set_member_chat(&member, hire, Some("mcp-hand-off-chat"))
        .unwrap();
    let (harness, configs) = Harness::new(&[
        ("mcp-hand-off-chat", None),
        ("mcp-no-member-chat", Some("proj-1")),
    ]);

    let (refused, reply) = harness.runtime.block_on(hand_off(configs[1].clone()));
    assert!(refused, "{reply}");
    assert_eq!(reply["code"], "not_a_member_chat");
    let (refused, reply) = harness.runtime.block_on(hand_off(configs[0].clone()));
    assert!(refused, "{reply}");
    assert_eq!(reply["code"], "CREW_ROOMS_UNAVAILABLE");
    assert!(!reply["message"].as_str().unwrap().is_empty());
}

#[test]
fn only_a_member_hears_of_the_projects_and_it_is_told_when_there_are_none() {
    let crew = crate::crew::installed_for_test();
    let member = crate::crew::test_member("mcp-projects");
    let view = crew.upsert_member(member, None).unwrap();
    let hire = view.state.member("mcp-projects").unwrap().created_at;
    let member = crate::crew::MemberId::parse("mcp-projects").unwrap();
    crew.set_member_chat(&member, hire, Some("mcp-projects-chat"))
        .unwrap();
    let (harness, configs) = Harness::new(&[
        ("mcp-projects-chat", None),
        ("mcp-projects-of-nobody", Some("proj-1")),
    ]);
    let ask = |at: usize| {
        let input = json!({ "project": "Shop" });
        let asked = call(configs[at].clone(), "crew_projects", input);
        harness.runtime.block_on(asked)
    };
    let (refused, reply) = ask(1);
    assert!(refused, "{reply}");
    assert_eq!(reply["code"], "not_a_member_chat");
    let (refused, reply) = ask(0);
    assert!(refused, "{reply}");
    let says = "The user picked no projects for you to know.";
    assert_eq!(
        (&reply["code"], &reply["message"]),
        (&json!("not_found"), &json!(says))
    );
}

#[test]
fn only_a_member_looks_back_and_only_from_the_chat_that_is_at_work() {
    let crew = crate::crew::installed_for_test();
    let member = crate::crew::test_member("mcp-look-back");
    let view = crew.upsert_member(member, None).unwrap();
    let hire = view.state.member("mcp-look-back").unwrap().created_at;
    let member = crate::crew::MemberId::parse("mcp-look-back").unwrap();
    crew.set_member_chat(&member, hire, Some("mcp-look-back-chat"))
        .unwrap();
    let (harness, configs) = Harness::new(&[
        ("mcp-look-back-chat", None),
        ("mcp-looks-at-nobody", Some("proj-1")),
    ]);

    let look = |at: usize| harness.runtime.block_on(look_back(configs[at].clone()));
    let (refused, reply) = look(1);
    assert!(refused, "{reply}");
    assert_eq!(reply["code"], "not_a_member_chat");
    // No transcripts are installed here, so a member's call gets that far.
    let (_, reply) = look(0);
    assert_eq!(reply["code"], "CREW_ROOMS_UNAVAILABLE");
    // A second chat of the same agent at work: nobody knows which one asks.
    let agent = &configs[0].agent_id;
    harness.server().begin_turn(agent, "mcp-look-back-group");
    let (refused, reply) = look(0);
    assert!(refused, "{reply}");
    assert_eq!(reply["code"], "no_turn");
}
