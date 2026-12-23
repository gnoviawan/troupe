//! Proposing a routine whose app is slow or does not answer.

use std::time::Duration;

use super::*;
use crate::automation::mcp::test_support::{registry, server, tool, FakeMcp};
use crate::automation::mcp::ToolSchema;
use crate::automation::store::AutomationStore;
use crate::automation::test_support::{no_history, test_engine_with_apps, FakeChats};

/// A hired member whose home chat is `<id>-chat`.
fn hired(id: &str) -> (Arc<CrewStore>, MemberId) {
    let crew = crate::crew::installed_for_test();
    let view = crew
        .upsert_member(crate::crew::test_member(id), None)
        .unwrap();
    let hire = view.state.member(id).unwrap().created_at;
    let member = MemberId::parse(id).unwrap();
    crew.set_member_chat(&member, hire, Some(&format!("{id}-chat")))
        .unwrap();
    (crew, member)
}

/// A service whose members have the app `Mail`.
fn host() -> (Arc<AutomationService>, Arc<FakeMcp>) {
    let app = FakeMcp::new();
    let search = ToolSchema {
        read_only: true,
        ..tool("search_mail", json!({ "type": "object" }), None)
    };
    app.lists("Mail", Ok(vec![search]));
    let engine = test_engine_with_apps(
        Arc::new(AutomationStore::open_in_memory().unwrap()),
        FakeChats::delivering(),
        registry(vec![server("srv-mail", "Mail")]),
        app.clone(),
    )
    .engine;
    (Arc::new(AutomationService::new(engine, no_history())), app)
}

fn new_mail() -> Value {
    json!({
        "name": "New mail", "message": "Answer it.",
        "when": { "kind": "app_items", "server_id": "Mail", "tool": "search_mail",
            "items": "{{result.messages}}", "key": "{{item.id}}", "every_ms": 300_000 }
    })
}

#[tokio::test(start_paused = true)]
async fn an_app_that_hangs_gives_its_reason_and_a_slow_one_is_proposed() {
    hired("mcp-slow");
    let (service, app) = host();
    let propose = || propose_routine(service.clone(), "mcp-slow-chat", Some(new_mail()));

    *app.list_delay.lock() = Some(Duration::from_secs(600));
    let reply = propose().await;
    assert!(!reply.ok);
    let body = reply.result.unwrap();
    assert_eq!(body["issues"][0]["code"], "mcp_server_unavailable");
    assert!(service.routines().unwrap().is_empty());

    *app.list_delay.lock() = Some(Duration::from_secs(9));
    assert!(propose().await.ok);
    assert!(propose().await.ok, "a second try finds the first");
    assert_eq!(service.routines().unwrap().len(), 1);
}

#[tokio::test]
async fn a_proposal_is_not_saved_once_its_caller_may_be_gone() {
    let (crew, member) = hired("mcp-late");
    let (service, _) = host();
    let draft = read_proposal(&service, &member, Some(new_mail()))
        .await
        .map_err(|refusal| refusal.code)
        .unwrap();
    let late = Instant::now()
        .checked_sub(PROPOSAL_SAVED_WITHIN + Duration::from_secs(1))
        .unwrap();
    let saved = save_proposal(&service, &crew, &member, "Late".into(), draft.clone(), late);
    assert_eq!(saved.map_err(|refusal| refusal.code), Err("unavailable"));
    assert!(service.routines().unwrap().is_empty());

    let now = Instant::now();
    let saved = save_proposal(&service, &crew, &member, "Late".into(), draft, now);
    assert!(saved.is_ok());
    assert_eq!(service.routines().unwrap().len(), 1);
}
