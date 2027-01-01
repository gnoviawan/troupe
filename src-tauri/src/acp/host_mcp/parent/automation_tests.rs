//! Proposing a routine whose app is slow or does not answer.

use std::time::Duration;

use super::*;
use crate::automation::mcp::test_support::{registry, server, tool, FakeMcp};
use crate::automation::mcp::ToolSchema;
use crate::automation::page::test_site::TestSite;
use crate::automation::routines::answers_of;
use crate::automation::store::AutomationStore;
use crate::automation::test_support::{
    no_history, test_engine_with_apps, test_engine_with_pages, FakeChats,
};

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
    let proposal = read_proposal(&service, &member, None, Some(new_mail()))
        .await
        .map_err(|refusal| refusal.code)
        .unwrap();
    let late = Instant::now()
        .checked_sub(PROPOSAL_SAVED_WITHIN + Duration::from_secs(1))
        .unwrap();
    let save = |asked| {
        let (name, proposal) = ("Late".into(), proposal.clone());
        save_proposal(&service, &crew, &member, name, proposal, None, asked)
    };
    let saved = save(late);
    assert_eq!(saved.map_err(|refusal| refusal.code), Err("unavailable"));
    assert!(service.routines().unwrap().is_empty());

    assert!(save(Instant::now()).is_ok());
    assert_eq!(service.routines().unwrap().len(), 1);
}

fn digest() -> Value {
    json!({
        "name": "Digest", "message": "Sum up my inbox.",
        "when": { "kind": "cron", "expr": "0 8 * * 1-5", "timezone": "UTC" }
    })
}

/// `(chat, turn, goes on with)` of the only routine.
fn suggested_in(service: &AutomationService) -> (Option<String>, Option<String>, Option<String>) {
    let routines = service.routines().unwrap();
    assert_eq!(routines.len(), 1);
    let from = routines[0].suggested_in.clone().unwrap();
    assert!(from.at > 0);
    (from.chat_id, from.turn_id, from.goes_on_with)
}

#[tokio::test]
async fn a_proposal_tells_the_answer_it_is_part_of_and_the_newest_one_wins() {
    let (crew, member) = hired("mcp-link");
    let hire = crew.state().member("mcp-link").unwrap().created_at;
    let (service, _) = host();
    let text = |text: &str| Some(text.to_string());
    let turn = |id: &str, goes_on_with: Option<String>| {
        let admitted = crate::crew::turns::AdmittedTurn {
            chat: "mcp-link-chat".to_string(),
            member: member.clone(),
            hire,
        };
        crew.remembers(admitted, text(id), goes_on_with)
    };
    let propose = || propose_routine(service.clone(), "mcp-link-chat", Some(digest()));

    let first = turn("t-1", None).await.unwrap();
    assert!(propose().await.ok);
    first.end().await;
    let chat = text("mcp-link-chat");
    assert_eq!(suggested_in(&service), (chat.clone(), text("t-1"), None));

    // The same again is the same routine, and it waits where it was said last.
    let second = turn("t-2", text("t-1")).await.unwrap();
    assert!(propose().await.ok);
    second.end().await;
    let newest = (chat.clone(), text("t-2"), text("t-1"));
    assert_eq!(suggested_in(&service), newest);

    // Outside a turn only the chat is known.
    assert!(propose().await.ok);
    assert_eq!(suggested_in(&service), (chat, None, None));
}

fn group(id: &str, members: &[&str], keeps_to_itself: bool) -> CrewGroup {
    let group = json!({
        "id": id, "name": "Shop team", "members": members, "lead": members[0],
        "keepsToItself": keeps_to_itself,
    });
    serde_json::from_value(group).unwrap()
}

fn for_group() -> Value {
    let mut plan = digest();
    plan["for_group"] = json!(true);
    plan
}

/// The host reads the group from the chat, so no other one can be named.
#[tokio::test]
async fn a_member_proposes_for_the_group_it_speaks_in_and_for_no_other() {
    let (crew, _) = hired("mcp-nina");
    hired("mcp-raka");
    let (service, _) = host();
    // One that keeps to itself is told of it in its own chat there.
    let team = group("mcp-team", &["mcp-nina", "mcp-raka"], true);
    crew.upsert_group(team).unwrap();
    for id in ["mcp-nina", "mcp-raka"] {
        crew.chat_in_group(id, "mcp-team", &format!("{id}-in-team"));
    }
    let propose = |chat: &'static str, input: Value| {
        let service = service.clone();
        async move { propose_routine(service, chat, Some(input)).await }
    };
    let code = |reply: FrameReply| reply.result.unwrap()["code"].clone();
    // Also when what the person picked was forgotten, so it says what to do then.
    let refused = propose("mcp-raka-chat", for_group()).await.result.unwrap();
    assert_eq!(refused["code"], "no_group");
    let says = refused["message"].as_str().unwrap();
    assert!(says.contains("pick the group and ask you again"), "{says}");
    let mut mail = new_mail();
    mail["for_group"] = json!(true);
    assert_eq!(
        code(propose("mcp-raka-in-team", mail).await),
        "invalid_input"
    );
    assert!(service.routines().unwrap().is_empty());

    assert!(propose("mcp-raka-in-team", for_group()).await.ok);
    assert!(propose("mcp-raka-in-team", for_group()).await.ok);
    // Who leads it answers without being picked.
    assert!(propose("mcp-nina-in-team", for_group()).await.ok);
    assert!(propose("mcp-raka-in-team", digest()).await.ok);
    let mut all: Vec<_> = service
        .routines()
        .unwrap()
        .iter()
        .map(|routine| {
            let answers = answers_of(routine).map(str::to_string);
            assert_eq!(routine.approved_revision, None);
            (routine.project_id.clone(), answers)
        })
        .collect();
    all.sort();
    let of_team = "crew:group:mcp-team".to_string();
    let raka = Some("mcp-raka".to_string());
    let own = "crew:mcp-raka".to_string();
    assert_eq!(all, [(of_team.clone(), None), (of_team, raka), (own, None)]);
}

#[tokio::test]
async fn a_page_is_proposed_without_a_look_at_it_and_a_bad_address_is_not() {
    hired("mcp-page");
    let site = TestSite::open().await;
    let engine = test_engine_with_pages(
        Arc::new(AutomationStore::open_in_memory().unwrap()),
        FakeChats::delivering(),
        site.door(),
    )
    .engine;
    let service = Arc::new(AutomationService::new(engine, no_history()));
    let propose = |url: &str| {
        let input = json!({
            "name": "Kopi", "message": "Is it a good price?",
            "when": { "kind": "page", "url": url, "tell": "price_under", "under": 900_000,
                      "currency": "IDR" }
        });
        propose_routine(service.clone(), "mcp-page-chat", Some(input))
    };
    for url in [
        "https://192.168.1.1/",
        "https://toko.example/kopi?access_token=abc",
    ] {
        let reply = propose(url).await;
        assert!(!reply.ok);
        let body = reply.result.unwrap();
        assert_eq!(body["issues"][0]["code"], "page_address_refused", "{url}");
    }
    let reply = propose("https://toko.example/kopi").await;
    let body = reply.result.unwrap();
    assert_eq!(
        body["whenLabel"],
        "When the price at toko.example is under Rp 900.000, looked at every hour"
    );
    service.engine().tick();
    let routines = service.routines().unwrap();
    assert_eq!(routines.len(), 1);
    assert!(!routines[0].armed(), "a person turns it on");
    assert!(site.asked().is_empty());
}
