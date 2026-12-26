use std::sync::Arc;

use axum::body::Body;
use axum::extract::connect_info::MockConnectInfo;
use axum::http::Request;
use serde_json::{json, Value};
use tower::ServiceExt;

use super::*;
use crate::automation::mcp::test_support::{registry, server, tool, FakeMcp};
use crate::automation::test_support::FakeClock;
use crate::web::auth::approving_off::ApprovingOff;

fn fixture() -> (Arc<FakeMcp>, Arc<McpTools>) {
    let fake = FakeMcp::new();
    let mut list = tool("list_items", json!({ "type": "object" }), None);
    list.read_only = true;
    let make = tool("make_item", json!({ "type": "object" }), None);
    fake.lists("my hub", Ok(vec![list, make]));
    let tools = McpTools::new(
        registry(vec![server("s1", "my"), server("s2", "my hub")]),
        Arc::new(|project: &str| Some(std::path::PathBuf::from(format!("/projects/{project}")))),
        fake.clone(),
        FakeClock::at(1_000),
        Arc::new(|_: &str, _: &[String]| {}),
    );
    (fake, tools)
}

async fn send(tools: &Arc<McpTools>, peer: [u8; 4], body: Value, approving: bool) -> Value {
    let state = McpCallState {
        tools: Some(tools.clone()),
        chat_servers: Arc::new(|chat: &str| match chat {
            "all" => None,
            "one" => Some(vec!["s2".to_owned()]),
            _ => Some(Vec::new()),
        }),
        write_flags: WriteFlags { allow_remote_writes: false, shared_live_writes_denied: false },
    };
    let app = mcp_call_router::<()>(state).layer(MockConnectInfo(SocketAddr::from((peer, 4000))));
    let mut request = Request::post(ROUTE).body(Body::from(body.to_string())).expect("a request");
    if !approving {
        request.extensions_mut().insert(ApprovingOff);
    }
    let response = app.oneshot(request).await.expect("a response");
    let body = axum::body::to_bytes(response.into_body(), usize::MAX).await.expect("a body");
    serde_json::from_slice(&body).expect("JSON")
}

const HERE: [u8; 4] = [127, 0, 0, 1];

#[tokio::test]
async fn a_tool_that_only_reads_runs_in_the_projects_folder_and_its_text_is_read_as_json() {
    let (fake, tools) = fixture();
    let text = |text: &str| ToolResponse::Complete { structured: None, text: text.to_owned(), is_error: false };
    fake.answers("list_items", text(r#"[{"id":1}]"#));
    for name in ["mcp__my_hub__list_items", "my_hub.list_items", "my hub.list_items"] {
        let reply = send(&tools, HERE, json!({ "projectId": "p1", "tool": name, "arguments": { "page": 2 } }), true).await;
        assert_eq!(reply, json!({ "success": true, "data": { "result": [{ "id": 1 }] } }), "{name}");
    }
    let call = fake.calls.lock()[0].clone();
    assert_eq!((call.server.as_str(), call.tool.as_str()), ("my hub", "list_items"));
    assert_eq!((call.cwd, Value::Object(call.arguments)), (Some("/projects/p1".into()), json!({ "page": 2 })));
    fake.answers("list_items", text("12"));
    let reply = send(&tools, HERE, json!({ "tool": "my_hub.list_items" }), true).await;
    assert_eq!(reply["data"]["result"], "12", "plain words stay words");
}

#[tokio::test]
async fn a_tool_that_can_change_things_waits_for_the_user() {
    let (fake, tools) = fixture();
    let ask = |approved: bool| json!({ "projectId": "p1", "tool": "my_hub.make_item", "approved": approved });
    let reply = send(&tools, HERE, ask(false), true).await;
    assert_eq!(reply["code"], "NEEDS_APPROVAL");
    let reply = send(&tools, HERE, ask(true), false).await;
    assert_eq!(reply["code"], crate::web::auth::devices::APPROVE_NOT_ALLOWED_CODE, "a device that may not approve");
    assert!(fake.calls.lock().is_empty(), "nothing ran");
    let reply = send(&tools, HERE, ask(true), true).await;
    assert_eq!(reply["success"], true);
    assert_eq!(fake.calls.lock().len(), 1);
}

#[tokio::test]
async fn what_cannot_run_says_why() {
    let (fake, tools) = fixture();
    let remote = send(&tools, [192, 168, 1, 9], json!({ "tool": "my_hub.list_items" }), true).await;
    assert_eq!(remote["code"], "FORBIDDEN");
    let unknown = send(&tools, HERE, json!({ "tool": "list_items" }), true).await;
    assert_eq!(unknown["code"], "MCP_SERVER_UNKNOWN");
    assert!(unknown["error"].as_str().is_some_and(|e| e.contains("my_hub")), "{unknown}");
    fake.answers("list_items", ToolResponse::Complete { structured: None, text: "no such page".into(), is_error: true });
    let failed = send(&tools, HERE, json!({ "tool": "my_hub.list_items" }), true).await;
    assert_eq!((failed["code"].as_str(), failed["error"].as_str()), (Some("MCP_TOOL_ERROR"), Some("no such page")));
    let large = ToolResponse::Complete { structured: Some(json!("x".repeat(MAX_RESULT_BYTES))), text: String::new(), is_error: false };
    fake.answers("list_items", large);
    let large = send(&tools, HERE, json!({ "tool": "my_hub.list_items" }), true).await;
    assert_eq!(large["code"], "MCP_RESULT_TOO_LARGE");
}

#[tokio::test]
async fn a_card_reaches_only_the_servers_its_chat_has() {
    let (fake, tools) = fixture();
    for (chat, reaches) in [("all", true), ("one", true), ("none", false)] {
        let ask = json!({ "projectId": "p1", "chatId": chat, "tool": "my_hub.make_item", "approved": true });
        let reply = send(&tools, HERE, ask, true).await;
        assert_eq!(reply["success"] == true, reaches, "{chat}: {reply}");
        assert!(reaches || reply["code"] == "MCP_SERVER_UNKNOWN", "{reply}");
    }
    assert_eq!(fake.calls.lock().len(), 2);
}
