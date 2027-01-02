use std::sync::Arc;

use rmcp::ServerHandler;
use serde_json::json;

use super::super::tests::{read_json_id, send_line, with_mcp_session};
use super::*;
use crate::acp::host_mcp::parent::opencode::share;
use crate::acp::host_mcp::parent::HostPlanServer;
use crate::acp::vendor::opencode::live_for_test;

#[test]
fn the_calling_session_reaches_the_host() {
    let agent = format!("oc-child-{}", uuid::Uuid::new_v4());
    let server = HostPlanServer::start(vec![], None);
    live_for_test(&agent, &["ses_a", "ses_b"]);
    let (port, token, id) = server.register_session(&agent);
    let (shared, shared_id) = share(&agent, &token, &id, &Arc::default()).unwrap();
    server.bind_session(&token, "ses_a");
    let (_, other, _) = server.register_session(&agent);
    server.bind_session(&other, "ses_b");
    let config = ChildConfig { port, token: shared, session_id: shared_id, agent_id: agent, cards: false, member: false };
    let info = TermulPlanServer::new(config.clone(), None, vec![]).get_info();
    assert!(info.instructions.unwrap().contains("tools.troupe.plan"));
    let check = Arc::clone(&server);
    tokio::runtime::Runtime::new().unwrap().block_on(with_mcp_session(config, |mut writer, mut reader| async move {
        let call = |id: i64, meta: Value| {
            json!({ "jsonrpc": "2.0", "id": id, "method": "tools/call", "params": {
                "name": "plan", "arguments": { "todos": [{ "content": "x" }] }, "_meta": meta } })
            .to_string()
        };
        send_line(&mut writer, &call(2, json!({ "ai.opencode/sessionID": "ses_b" }))).await;
        let reply = read_json_id(&mut reader, 2).await;
        assert_eq!(reply["result"]["content"][0]["text"], "plan updated", "{reply}");
        assert!(check.plan_cached_for_test("ses_b") && !check.plan_cached_for_test("ses_a"));
        send_line(&mut writer, &call(3, json!({}))).await;
        let reply = read_json_id(&mut reader, 3).await;
        assert!(reply["result"]["content"][0]["text"].as_str().unwrap().contains("cannot tell which chat"), "{reply}");
    }));
}
