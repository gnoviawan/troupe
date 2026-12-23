#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The two requests of the event routine editor as a client sends them.

use std::time::Duration;

use tokio_util::sync::CancellationToken;

use super::*;
use crate::automation::mcp::test_support::{registry, server, tool, FakeMcp};
use crate::automation::mcp::{ToolResponse, ToolSchema};
use crate::automation::store::AutomationStore;
use crate::automation::test_support::{no_history, test_engine_with_apps, test_install, FakeChats};
use crate::web::capabilities::{ws_requirement, Requirement};
use crate::web::ws::tests::{test_access, test_env, test_outbound, test_policy};

struct Host {
    app: Arc<FakeMcp>,
    env: HandlerEnv,
    out: OutboundReceiver,
    _installed: test_install::Installed,
}

/// `member` with the app Mail.
fn host(member: &str) -> Host {
    crate::crew::installed_for_test()
        .upsert_member(crate::crew::test_member(member), None)
        .unwrap();
    let app = FakeMcp::new();
    app.lists(
        "Mail",
        Ok(vec![
            ToolSchema {
                read_only: true,
                ..tool("search_mail", json!({ "type": "object" }), None)
            },
            tool("send_mail", json!({ "type": "object" }), None),
        ]),
    );
    app.answers(
        "search_mail",
        ToolResponse::Complete {
            structured: Some(json!({ "messages": [
                { "id": "m1", "received_at": "2026-12-23T08:00:00Z", "subject": "Refund" }
            ] })),
            text: String::new(),
            is_error: false,
        },
    );
    let engine = test_engine_with_apps(
        Arc::new(AutomationStore::open_in_memory().unwrap()),
        FakeChats::delivering(),
        registry(vec![server("srv-mail", "Mail")]),
        app.clone(),
    )
    .engine;
    let relay = Arc::new(WsRelaySink::new());
    let acp = Arc::new(AcpManager::new(vec![relay.clone()]));
    let (tx, out) = test_outbound();
    Host {
        env: test_env(
            &acp,
            &relay,
            &Arc::new(ProjectRegistry::new()),
            &tx,
            &Arc::new(Subscriptions::default()),
        ),
        _installed: test_install::install(Arc::new(AutomationService::new(engine, no_history()))),
        out,
        app,
    }
}

async fn send(env: &HandlerEnv, request: &str, payload: Value) -> WsReply {
    let wire = json!({ "id": "r", "type": request, "payload": payload });
    Box::pin(super::super::commands::execute_request(
        serde_json::from_value(wire).unwrap(),
        env,
    ))
    .await
}

fn sample_of(member: &str, tool: &str) -> Value {
    json!({ "memberId": member, "serverId": "srv-mail", "tool": tool, "arguments": [] })
}

#[tokio::test]
async fn a_members_app_is_listed_and_sampled() {
    let host = host("ac-mail");
    let member = json!({ "memberId": "ac-mail" });
    let listed = send(&host.env, "crew_app_checks", member).await;
    assert_eq!(
        listed.payload.unwrap(),
        json!({ "apps": [{
            "serverId": "srv-mail", "name": "Mail", "status": "ready", "notCheckable": 1,
            "tools": [{ "name": "search_mail", "description": "search_mail tool",
                        "inputSchema": { "type": "object" } }]
        }] })
    );
    let sampled = send(
        &host.env,
        "crew_app_sample",
        sample_of("ac-mail", "search_mail"),
    )
    .await;
    assert_eq!(
        sampled.payload.unwrap(),
        json!({ "lists": [{
            "items": "{{result.messages}}", "count": 1,
            "keys": ["{{item.id}}"],
            "times": ["{{item.received_at}}"],
            "preview": [{ "title": "Refund", "key": "m1", "at": 1_798_012_800_000_i64 }]
        }] })
    );
}

#[tokio::test]
async fn a_refusal_names_its_issue_and_calls_nothing() {
    let host = host("ac-refuse");
    let refused = send(
        &host.env,
        "crew_app_sample",
        sample_of("ac-refuse", "send_mail"),
    )
    .await;
    let refusal = refused.err.unwrap();
    assert_eq!(refusal.code, "VALIDATION_ERROR");
    assert_eq!(
        refusal.details.unwrap()["issues"][0]["code"],
        "mcp_tool_not_read_only"
    );

    let nobody = json!({ "memberId": "ac-nobody" });
    let mut misspelled = sample_of("ac-refuse", "search_mail");
    misspelled["arguments"] = json!([{ "name": "query", "value": "x", "typo": 1 }]);
    for (request, payload, code) in [
        ("crew_app_checks", nobody, "not_found"),
        (
            "crew_app_sample",
            sample_of("ac-nobody", "search_mail"),
            "not_found",
        ),
        ("crew_app_checks", json!({}), "VALIDATION_ERROR"),
        ("crew_app_sample", misspelled, "VALIDATION_ERROR"),
    ] {
        let refused = send(&host.env, request, payload).await;
        assert_eq!(refused.err.unwrap().code, code, "{request}");
    }
    assert!(host.app.calls.lock().is_empty());
}

#[tokio::test]
async fn a_view_only_device_is_refused() {
    let mut host = host("ac-view");
    let view_only = ConnectionAccess::granted(test_policy([127, 0, 0, 1], false, true));
    let mut conn = ConnState::authenticated(view_only);
    let exec = KeyedExecutor::new(CancellationToken::new());
    for (request, payload) in [
        ("crew_app_checks", json!({ "memberId": "ac-view" })),
        ("crew_app_sample", sample_of("ac-view", "search_mail")),
    ] {
        assert!(matches!(ws_requirement(request), Requirement::Write));
        let frame = json!({ "id": "r", "type": request, "payload": payload }).to_string();
        assert!(dispatch_connection_text(&frame, &mut conn, &host.env, &exec).await);
        let Some(Outbound::Reply(refused)) = host.out.recv().await else {
            panic!("no reply to {request}");
        };
        assert_eq!(refused.err.unwrap().code, "forbidden", "{request}");
    }
    assert_eq!(host.app.list_count(), 0);
    assert!(host.app.calls.lock().is_empty());
}

/// All three go through one connection's request queue.
#[tokio::test(start_paused = true)]
async fn a_pause_does_not_wait_for_an_app_that_hangs() {
    let mut host = host("ac-queue");
    *host.app.call_delay.lock() = Some(Duration::from_secs(20));
    let mut conn = ConnState::authenticated(test_access());
    let exec = KeyedExecutor::new(CancellationToken::new());
    for (id, request, payload) in [
        (
            "first",
            "crew_app_sample",
            sample_of("ac-queue", "search_mail"),
        ),
        (
            "second",
            "crew_app_sample",
            sample_of("ac-queue", "search_mail"),
        ),
        ("pause", "crew_set_paused", json!({ "pausedUntil": null })),
    ] {
        let frame = json!({ "id": id, "type": request, "payload": payload }).to_string();
        assert!(dispatch_connection_text(&frame, &mut conn, &host.env, &exec).await);
    }

    let mut replies = Vec::new();
    while replies.len() < 3 {
        if let Outbound::Reply(reply) = host.out.recv().await.unwrap() {
            replies.push((reply.id, reply.err.map(|error| error.code)));
        }
    }
    let refused = Some("VALIDATION_ERROR".to_string());
    assert_eq!(
        replies,
        [
            ("pause".to_string(), None),
            ("second".to_string(), refused),
            ("first".to_string(), None),
        ]
    );
    assert_eq!(host.app.calls.lock().len(), 1);
}
