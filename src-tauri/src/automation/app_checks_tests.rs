//! Which tools of a member's apps are offered, through the real service
//! against fake apps.

use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Value};

use super::mcp::test_support::{registry, server, tool, FakeMcp, SENTINEL_SECRET};
use super::mcp::{McpFailure, ToolSchema};
use super::service::AutomationService;
use super::store::AutomationStore;
use super::test_support::{no_history, test_engine_with_apps, FakeChats};
use crate::crew::model::MemberId;

fn ana() -> MemberId {
    MemberId::parse("ana").unwrap()
}

/// A member with the apps `names`, whose ids are `srv-<name>`.
fn service(names: &[&str], app: &Arc<FakeMcp>) -> AutomationService {
    let servers = names
        .iter()
        .map(|name| server(&format!("srv-{name}"), name))
        .collect();
    let te = test_engine_with_apps(
        Arc::new(AutomationStore::open_in_memory().unwrap()),
        FakeChats::delivering(),
        registry(servers),
        app.clone(),
    );
    AutomationService::new(te.engine, no_history())
}

fn reads(name: &str) -> ToolSchema {
    ToolSchema {
        read_only: true,
        ..tool(name, json!({ "type": "object" }), None)
    }
}

async fn checks(service: &AutomationService) -> Value {
    serde_json::to_value(service.app_checks(&ana()).await).unwrap()
}

#[tokio::test]
async fn an_app_that_fails_hides_no_other_and_its_words_stay_here() {
    let app = FakeMcp::new();
    app.lists(
        "mail",
        Ok(vec![
            reads("search_mail"),
            tool("send_mail", json!({ "type": "object" }), None),
        ]),
    );
    app.lists("notes", Err(McpFailure::AuthRequired));
    app.lists(
        "board",
        Err(McpFailure::Unavailable("spawn /opt/board failed".into())),
    );
    app.lists(
        "files",
        Ok(vec![tool("delete_file", json!({ "type": "object" }), None)]),
    );
    let listed = checks(&service(&["mail", "notes", "board", "files"], &app)).await;
    assert_eq!(
        listed,
        json!([
            { "serverId": "srv-mail", "name": "mail", "status": "ready", "notCheckable": 1,
              "tools": [{ "name": "search_mail", "description": "search_mail tool",
                          "inputSchema": { "type": "object" } }] },
            { "serverId": "srv-notes", "name": "notes", "status": "sign_in_needed",
              "notCheckable": 0, "tools": [] },
            { "serverId": "srv-board", "name": "board", "status": "unavailable",
              "notCheckable": 0, "tools": [] },
            { "serverId": "srv-files", "name": "files", "status": "ready",
              "notCheckable": 1, "tools": [] }
        ])
    );
    let text = listed.to_string();
    assert!(
        !text.contains("/opt/") && !text.contains(SENTINEL_SECRET),
        "{text}"
    );
    assert!(app.calls.lock().is_empty());
}

#[tokio::test]
async fn a_member_without_apps_has_none_to_check() {
    assert_eq!(checks(&service(&[], &FakeMcp::new())).await, json!([]));
}

#[tokio::test(start_paused = true)]
async fn an_app_that_does_not_answer_is_unavailable_after_the_deadline() {
    let app = FakeMcp::new();
    app.lists("mail", Ok(vec![reads("search_mail")]));
    *app.list_delay.lock() = Some(Duration::from_secs(60));
    let listed = checks(&service(&["mail"], &app)).await;
    assert_eq!(listed[0]["status"], "unavailable");
}

#[tokio::test]
async fn what_is_listed_is_cut_to_size() {
    let app = FakeMcp::new();
    let mut tools: Vec<ToolSchema> = (0..120).map(|n| reads(&format!("read_{n}"))).collect();
    tools[0].description = Some("é".repeat(301));
    tools[0].input_schema = json!({ "type": "object", "description": "x".repeat(16 * 1024) });
    tools[1].description = Some("é".repeat(300));
    tools[2].description = Some("  ".into());
    app.lists("mail", Ok(tools));
    let listed = checks(&service(&["mail"], &app)).await;
    let tools = listed[0]["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 100);
    assert_eq!(listed[0]["notCheckable"], 0);
    assert_eq!(
        tools[0],
        json!({ "name": "read_0", "description": format!("{}…", "é".repeat(299)) })
    );
    assert_eq!(tools[1]["description"], "é".repeat(300));
    assert!(tools[2].get("description").is_none());
}

#[tokio::test(start_paused = true)]
async fn callers_at_the_same_time_share_one_listing() {
    let app = FakeMcp::new();
    app.lists("mail", Ok(vec![reads("search_mail")]));
    *app.list_delay.lock() = Some(Duration::from_secs(2));
    let service = service(&["mail"], &app);
    let (one, two) = tokio::join!(checks(&service), checks(&service));
    assert_eq!(one, two);
    assert_eq!(one[0]["status"], "ready");
    assert_eq!(app.list_count(), 1);

    checks(&service).await;
    assert_eq!(app.list_count(), 2, "a later call lists again");

    // Nobody waits for this one any more, so the next call starts its own.
    let left = tokio::time::timeout(Duration::from_secs(1), checks(&service)).await;
    assert!(left.is_err());
    tokio::time::sleep(Duration::from_secs(60)).await;
    assert_eq!(checks(&service).await[0]["status"], "ready");
    assert_eq!(app.list_count(), 4);
}
