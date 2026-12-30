#![allow(clippy::unwrap_used, clippy::expect_used)]
//! A page routine as a client makes one, against a site in the test.

use tokio_util::sync::CancellationToken;

use super::*;
use crate::automation::page::test_site::{Reply, TestSite};
use crate::automation::routines::RoutineDraft;
use crate::automation::scope::Missed;
use crate::automation::store::AutomationStore;
use crate::automation::test_support::{
    no_history, test_engine_with_pages, test_install, FakeChats, FakeClock,
};
use crate::crew::MemberId;
use crate::web::capabilities::{ws_requirement, Requirement};
use crate::web::ws::protocol_fixture_tests::assert_refusal;
use crate::web::ws::tests::{test_env, test_outbound, test_policy};

struct Host {
    site: TestSite,
    env: HandlerEnv,
    out: OutboundReceiver,
    clock: Arc<FakeClock>,
    _installed: test_install::Installed,
}

const KOPI: &str = "https://toko.example/kopi";

/// `member`, and a shop that sells coffee for Rp 1.150.000.
async fn host(member: &str) -> Host {
    crate::crew::installed_for_test()
        .upsert_member(crate::crew::test_member(member), None)
        .unwrap();
    let site = TestSite::open().await;
    let page = "<h1>Kopi Gayo 5 kg</h1><p>Rp 1.150.000</p><p>Disangrai setiap Selasa dan dikirim \
                ke seluruh Indonesia.</p>";
    site.has("toko.example/kopi", Reply::html(page));
    let te = test_engine_with_pages(
        Arc::new(AutomationStore::open_in_memory().unwrap()),
        FakeChats::delivering(),
        site.door(),
    );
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
        _installed: test_install::install(Arc::new(AutomationService::new(
            te.engine,
            no_history(),
        ))),
        clock: te.clock,
        out,
        site,
    }
}

async fn send(env: &HandlerEnv, request: &str, payload: Value) -> WsReply {
    let command = uuid::Uuid::new_v4().to_string();
    let wire = json!({ "id": "r", "type": request, "command_id": command, "payload": payload });
    Box::pin(super::super::commands::execute_request(
        serde_json::from_value(wire).unwrap(),
        env,
    ))
    .await
}

async fn ok(env: &HandlerEnv, request: &str, payload: Value) -> Value {
    let reply = send(env, request, payload).await;
    assert!(reply.ok, "{request}: {reply:?}");
    reply.payload.unwrap()
}

/// The code of the first issue of a refusal.
fn issue(refused: &WsReply) -> Value {
    let refused = refused.err.as_ref().unwrap();
    assert_eq!(refused.code, "VALIDATION_ERROR");
    refused.details.as_ref().unwrap()["issues"][0]["code"].clone()
}

fn under(member: &str, rupiah: u64) -> Value {
    json!({
        "memberId": member, "name": "Kopi", "message": "Is it a good price?",
        "when": { "kind": "page", "url": KOPI, "tell": "price_under", "under": rupiah,
                  "currency": "IDR" }
    })
}

#[tokio::test]
async fn a_page_is_tried_and_its_refusal_names_the_reason() {
    let host = host("pg-try").await;
    let tried = ok(&host.env, "crew_page_try", json!({ "url": KOPI })).await;
    assert_eq!(
        tried,
        json!({
            "changes": true,
            "preview": ["Kopi Gayo 5 kg", "Rp 1.150.000",
                        "Disangrai setiap Selasa dan dikirim ke seluruh Indonesia."],
            "prices": [{ "amount": 1_150_000, "currency": "IDR", "shown": "Rp 1.150.000",
                         "beside": "Kopi Gayo 5 kg" }]
        })
    );
    host.site
        .has("toko.example/k", Reply::to("https://toko.example/kopi"));
    let short = json!({ "url": "https://toko.example/k" });
    let tried = ok(&host.env, "crew_page_try", short).await;
    assert_eq!(tried["foundAt"], KOPI);

    let gone = json!({ "url": "https://toko.example/teh" });
    let refused = send(&host.env, "crew_page_try", gone).await;
    assert_refusal("crew_page_try.issues", &refused);
    let own = json!({ "url": "https://192.168.1.1/" });
    let refused = send(&host.env, "crew_page_try", own).await;
    assert_eq!(issue(&refused), "page_address_refused");
}

#[tokio::test]
async fn a_routine_is_turned_on_after_one_look_and_shows_how_its_page_stands() {
    let host = host("pg-save").await;
    let saved = ok(&host.env, "crew_routine_save", under("pg-save", 900_000)).await;
    let routine = &saved["routine"];
    assert_eq!(routine["armed"], true);
    assert_eq!(routine["nextRunAt"], Value::Null, "the next look is no run");
    assert_eq!(routine["page"]["price"]["amount"], 1_150_000);
    assert!(routine["page"]["nextLookAt"].is_u64());
    assert_eq!(host.site.pages_asked().len(), 1);

    let member = json!({ "memberId": "pg-save" });
    let listed = ok(&host.env, "crew_routines", member).await;
    assert_eq!(listed["watchesPages"], true);
    assert_eq!(listed["routines"][0], *routine);

    // A new message alone asks nobody.
    let mut edit = under("pg-save", 900_000);
    edit["routineId"] = routine["id"].clone();
    edit["baseRevision"] = routine["revision"].clone();
    edit["message"] = json!("Buy it.");
    ok(&host.env, "crew_routine_save", edit).await;
    let id = json!({ "routineId": routine["id"] });
    let looked = ok(&host.env, "crew_page_look", id).await;
    assert_eq!(looked["routine"]["message"], "Buy it.");
    assert_eq!(host.site.pages_asked().len(), 1, "it was a moment ago");
}

#[tokio::test]
async fn a_page_that_cannot_be_watched_is_not_turned_on_and_one_that_is_off_is_not_fetched() {
    let host = host("pg-off").await;
    let refused = send(&host.env, "crew_routine_save", under("pg-off", 2_000_000)).await;
    assert_eq!(issue(&refused), "page_already_under");
    let looks = host.site.asked().len();

    let mut off = under("pg-off", 2_000_000);
    off["enabled"] = json!(false);
    let saved = ok(&host.env, "crew_routine_save", off).await;
    let mut group = under("pg-off", 900_000);
    group.as_object_mut().unwrap().remove("memberId");
    group["groupId"] = json!("pg-nobody");
    assert!(!send(&host.env, "crew_routine_save", group).await.ok);
    assert_eq!(host.site.asked().len(), looks, "nobody turned it on");

    let on = json!({ "routineId": saved["routine"]["id"], "enabled": true });
    let refused = send(&host.env, "crew_routine_set_enabled", on).await;
    assert_eq!(issue(&refused), "page_already_under");
    let listed = ok(&host.env, "crew_routines", json!({ "memberId": "pg-off" })).await;
    assert_eq!(listed["routines"].as_array().unwrap().len(), 1);
    assert_eq!(listed["routines"][0]["enabled"], false);
}

/// A short link: the person turns on the page that they saw, and no other.
#[tokio::test]
async fn an_address_that_leads_to_another_site_is_shown_before_it_is_turned_on() {
    let host = host("pg-short").await;
    let short = "https://pendek.example/k7";
    host.site.has("pendek.example/k7", Reply::to(KOPI));
    let mut link = under("pg-short", 900_000);
    link["when"]["url"] = json!(short);
    let refused = send(&host.env, "crew_routine_save", link.clone()).await;
    assert_eq!(issue(&refused), "page_moved");

    // A teammate suggested it.
    let draft = RoutineDraft {
        name: "Kopi".into(),
        message: "Is it a good price?".into(),
        when: serde_json::from_value(link["when"].clone()).unwrap(),
        missed: Missed::RunOnce,
        answers: None,
    };
    let member = MemberId::parse("pg-short").unwrap();
    let service = crate::automation::service::installed().unwrap();
    let suggested = service.create_routine(&member, draft).unwrap();
    let approve = json!({
        "routineId": suggested.id, "revision": suggested.revision, "enabled": true
    });
    let refused = send(&host.env, "crew_routine_approve", approve).await;
    assert_eq!(issue(&refused), "page_moved");
    assert!(!service.routine(&suggested.id).unwrap().armed());
    assert_eq!(host.site.pages_asked(), ["pendek.example/k7"; 2]);

    let tried = ok(&host.env, "crew_page_try", json!({ "url": short })).await;
    assert_eq!(tried["foundAt"], KOPI);
    link["routineId"] = json!(suggested.id);
    link["baseRevision"] = json!(suggested.revision);
    link["when"]["url"] = tried["foundAt"].clone();
    link["enabled"] = json!(true);
    let saved = ok(&host.env, "crew_routine_save", link).await;
    assert_eq!(saved["routine"]["armed"], true);
    assert_eq!(saved["routine"]["page"]["price"]["amount"], 1_150_000);
}

/// The shop put other words beside the price: what the person saves is the same as
/// before, and begins anew all the same.
#[tokio::test]
async fn a_price_that_was_to_be_picked_again_begins_anew_with_any_save() {
    let host = host("pg-pick").await;
    host.clock.set(1_800_000_000_000);
    let saved = ok(&host.env, "crew_routine_save", under("pg-pick", 100_000)).await;
    let page = "<h1>Kopi Gayo 5 kg</h1><p>Promo</p><p>Rp 850.000</p><p>Disangrai setiap \
                Selasa dan dikirim ke seluruh Indonesia.</p>";
    host.site.has("toko.example/kopi", Reply::html(page));
    let id = json!({ "routineId": saved["routine"]["id"] });
    for hour in 1..3 {
        host.clock.set(1_800_000_000_000 + hour * 3_600_000);
        ok(&host.env, "crew_page_look", id.clone()).await;
    }
    let looked = ok(&host.env, "crew_page_look", id).await;
    let page = &looked["routine"]["page"];
    assert_eq!(page["problem"], "page_price_unclear");
    assert_eq!(page["prices"].as_array().map(Vec::len), Some(1));
    assert_eq!(page["prices"][0]["shown"], "Rp 850.000");

    let mut again = under("pg-pick", 100_000);
    again["routineId"] = saved["routine"]["id"].clone();
    again["baseRevision"] = saved["routine"]["revision"].clone();
    let saved = ok(&host.env, "crew_routine_save", again).await;
    let page = &saved["routine"]["page"];
    assert_eq!(page["price"]["shown"], "Rp 850.000");
    assert_eq!(
        (&page["problem"], &page["prices"]),
        (&Value::Null, &Value::Null)
    );
    assert_eq!(saved["routine"]["failing"], false);
}

#[tokio::test]
async fn a_save_with_another_pick_keeps_what_was_asked() {
    let host = host("pg-keep").await;
    let hour = std::cell::Cell::new(0);
    let look = |id: Value| {
        hour.set(hour.get() + 13);
        host.clock.set(1_800_000_000_000 + hour.get() * 3_600_000);
        ok(&host.env, "crew_page_look", json!({ "routineId": id }))
    };
    let shows = |name: &str| {
        let page = format!(
            "<h1>Kopi Gayo 5 kg</h1><p>Rp 1.150.000</p><p>{name}</p><p>Rp 90.000</p>\
             <p>Disangrai setiap Selasa dan dikirim ke seluruh Indonesia.</p>"
        );
        host.site.has("toko.example/kopi", Reply::html(page));
    };
    host.clock.set(1_800_000_000_000);
    let saved = ok(&host.env, "crew_routine_save", under("pg-keep", 100_000)).await;
    let id = saved["routine"]["id"].clone();
    shows("Kopi Bali");
    look(id.clone()).await;
    let asked = look(id.clone()).await;
    let page = &asked["routine"]["page"];
    assert_eq!(page["problem"], "page_price_unclear");
    assert_eq!(page["prices"][1]["beside"], "Kopi Bali");

    shows("Teh Melati");
    let mut again = under("pg-keep", 100_000);
    again["when"]["beside"] = page["prices"][0]["beside"].clone();
    again["routineId"] = id.clone();
    again["baseRevision"] = asked["routine"]["revision"].clone();
    ok(&host.env, "crew_routine_save", again).await;
    shows("Kopi Bali");
    for _ in 0..4 {
        let looked = look(id.clone()).await;
        let page = &looked["routine"]["page"];
        assert_eq!(page["price"]["shown"], "Rp 1.150.000");
        assert_eq!(page["problem"], Value::Null);
    }
}

#[tokio::test]
async fn a_view_only_device_makes_nobody_fetch_a_page() {
    let mut host = host("pg-view").await;
    let view_only = ConnectionAccess::granted(test_policy([127, 0, 0, 1], false, true));
    let mut conn = ConnState::authenticated(view_only);
    let exec = KeyedExecutor::new(CancellationToken::new());
    for (request, payload) in [
        ("crew_page_try", json!({ "url": KOPI })),
        ("crew_page_look", json!({ "routineId": "any" })),
    ] {
        assert!(matches!(ws_requirement(request), Requirement::Write));
        let frame = json!({ "id": "r", "type": request, "payload": payload }).to_string();
        assert!(dispatch_connection_text(&frame, &mut conn, &host.env, &exec).await);
        let Some(Outbound::Reply(refused)) = host.out.recv().await else {
            panic!("no reply to {request}");
        };
        assert_eq!(refused.err.unwrap().code, "forbidden", "{request}");
    }
    assert!(host.site.asked().is_empty());
}
