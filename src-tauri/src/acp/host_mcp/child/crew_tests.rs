//! `crew_hand_off` as an agent calls it: an MCP client on the child's stdio
//! transport, through the real parent.

use serde_json::{json, Value};

use super::super::tests::{read_json_id, send_line, with_mcp_session};
use super::super::ChildConfig;
use crate::acp::host_mcp::gateway_harness::Harness;

/// `(is_error, reply)` of one call.
async fn hand_off(config: ChildConfig) -> (bool, Value) {
    let (tx, rx) = tokio::sync::oneshot::channel();
    with_mcp_session(config, |mut writer, mut reader| async move {
        let request = json!({
            "jsonrpc": "2.0", "id": 100, "method": "tools/call",
            "params": { "name": "crew_hand_off", "arguments": {
                "to": "ben", "title": "Check the stock", "message": "How many are left?" } },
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
