#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The routine requests end to end through the command path. Tests share the
//! installed crew, each with its own members; the automation service is each
//! test's own.

use std::time::Duration;

use super::*;
use crate::automation::engine::{MemberChats, RoutinePostError};
use crate::automation::model::RunStatus;
use crate::automation::test_support::{
    hourly, no_history, run_settled, test_engine_with_chats, test_install, FakeChats,
};
use crate::crew::routine_watch;
use crate::web::capabilities::{ws_requirement, Requirement};
use crate::web::ws::protocol_fixture_tests::assert_refusal;
use crate::web::ws::tests::{test_env, test_outbound};

#[path = "crew_group_routines_tests.rs"]
mod group_tests;

struct Host {
    service: Arc<AutomationService>,
    crew: Arc<CrewStore>,
    chats: Arc<FakeChats>,
    env: HandlerEnv,
    out: crate::web::ws::OutboundReceiver,
    _installed: test_install::Installed,
}

fn host(members: &[&str]) -> Host {
    let crew = crate::crew::installed_for_test();
    for id in members {
        crew.upsert_member(crate::crew::test_member(id), None)
            .unwrap();
    }
    let chats = FakeChats::delivering();
    let posted: Arc<dyn MemberChats> = chats.clone();
    let engine = test_engine_with_chats(Some(posted)).engine;
    let service = Arc::new(AutomationService::new(engine, no_history()));
    let relay = Arc::new(WsRelaySink::new());
    let acp = Arc::new(AcpManager::new(vec![relay.clone()]));
    let registry = Arc::new(ProjectRegistry::new());
    let (tx, out) = test_outbound();
    let subs = Arc::new(Subscriptions::default());
    Host {
        env: test_env(&acp, &relay, &registry, &tx, &subs),
        _installed: test_install::install(service.clone()),
        service,
        crew,
        chats,
        out,
    }
}

/// Sends `request` as a client does; `command` is its command id.
async fn send(env: &HandlerEnv, request: &str, command: Option<&str>, payload: Value) -> WsReply {
    let mut wire = json!({ "id": "r", "type": request, "payload": payload });
    if let Some(command) = command {
        wire["command_id"] = json!(command);
    }
    // Boxed so a test of many requests does not hold each one's future.
    Box::pin(super::super::commands::execute_request(
        serde_json::from_value(wire).unwrap(),
        env,
    ))
    .await
}

async fn ok(env: &HandlerEnv, request: &str, command: Option<&str>, payload: Value) -> Value {
    let reply = send(env, request, command, payload).await;
    assert!(reply.ok, "{request}: {reply:?}");
    reply.payload.unwrap()
}

async fn code(env: &HandlerEnv, request: &str, command: Option<&str>, payload: Value) -> String {
    let reply = send(env, request, command, payload).await;
    assert!(!reply.ok, "{request} should be refused: {reply:?}");
    reply.err.unwrap().code
}

fn digest(member: &str) -> Value {
    json!({ "memberId": member, "name": "Digest", "message": "Sum up my inbox.",
            "when": { "kind": "every", "every_ms": 3_600_000, "anchor_ms": 0 } })
}

#[tokio::test]
async fn a_saved_routine_is_armed_edited_run_and_deleted() {
    let host = host(&["rt-save"]);
    let env = &host.env;
    let saved = ok(env, "crew_routine_save", Some("save-1"), digest("rt-save")).await;
    let routine = &saved["routine"];
    assert_eq!(routine["memberId"], "rt-save");
    assert_eq!(routine["armed"], true);
    assert_eq!(routine["proposed"], false);
    assert_eq!(routine["missed"], "run_once");
    assert_eq!(routine["nextRunAt"], 3_600_000);
    let id = routine["id"].as_str().unwrap().to_string();

    // An edit needs the revision it read; one without `missed` keeps it.
    let mut edit = digest("rt-save");
    edit["routineId"] = json!(id);
    assert_eq!(
        code(env, "crew_routine_save", Some("save-2"), edit.clone()).await,
        "VALIDATION_ERROR"
    );
    edit["baseRevision"] = json!(9);
    let stale = send(env, "crew_routine_save", Some("save-3"), edit.clone()).await;
    assert_refusal("crew_routine_save.revision_conflict", &stale);
    edit["baseRevision"] = json!(1);
    edit["missed"] = json!("skip");
    let edited = ok(env, "crew_routine_save", Some("save-4"), edit.clone()).await;
    assert_eq!(edited["routine"]["revision"], 2);
    assert_eq!(edited["routine"]["missed"], "skip");
    edit["baseRevision"] = json!(2);
    edit.as_object_mut().unwrap().remove("missed");
    let edited = ok(env, "crew_routine_save", Some("save-5"), edit.clone()).await;
    assert_eq!(edited["routine"]["missed"], "skip");
    assert_eq!(edited["routine"]["armed"], true);

    let off = ok(
        env,
        "crew_routine_set_enabled",
        None,
        json!({ "routineId": id, "enabled": false }),
    )
    .await;
    assert_eq!(off["routine"]["enabled"], false);
    assert_eq!(off["routine"]["upcoming"], json!([]));

    // An edit from a dialog opened before the pause does not undo it.
    edit["baseRevision"] = json!(3);
    let edited = ok(env, "crew_routine_save", Some("save-6"), edit).await;
    assert_eq!(edited["routine"]["revision"], 4);
    assert_eq!(edited["routine"]["enabled"], false);

    // A resent run_now answers the first run and starts no other.
    let ran = ok(
        env,
        "crew_routine_run_now",
        Some("run-1"),
        json!({ "routineId": id }),
    )
    .await;
    let again = ok(
        env,
        "crew_routine_run_now",
        Some("run-1"),
        json!({ "routineId": id }),
    )
    .await;
    assert_eq!(ran["run"]["runId"], again["run"]["runId"]);
    let run = RunId::from(ran["run"]["runId"].as_str().unwrap().to_string());
    let settled = run_settled(host.service.engine().store(), &run).await;
    assert_eq!(settled.status, RunStatus::Succeeded);
    assert_eq!(host.chats.posts.lock().len(), 1);

    let runs = ok(
        env,
        "crew_routine_runs",
        None,
        json!({ "memberId": "rt-save" }),
    )
    .await;
    assert_eq!(runs["runs"].as_array().unwrap().len(), 1);
    assert_eq!(runs["runs"][0]["routineName"], "Digest");
    assert_eq!(runs["runs"][0]["status"], "succeeded");
    assert_eq!(runs["runs"][0]["chatId"], "chat-ana");
    let ended = ok(
        env,
        "crew_routine_cancel_run",
        None,
        json!({ "runId": run.as_str() }),
    )
    .await;
    assert_eq!(ended["cancelled"], false);

    for _ in 0..2 {
        let gone = ok(env, "crew_routine_delete", None, json!({ "routineId": id })).await;
        assert_eq!(gone, json!({}));
    }
    let listed = ok(env, "crew_routines", None, json!({ "memberId": "rt-save" })).await;
    assert_eq!(listed["routines"], json!([]));
}

#[tokio::test]
async fn a_delete_of_a_routine_approved_meanwhile_is_a_conflict() {
    let host = host(&["rt-stale-delete"]);
    let env = &host.env;
    let member = MemberId::parse("rt-stale-delete").unwrap();
    let proposed = host
        .service
        .create_routine(&member, hourly("Digest", "hi"))
        .unwrap();
    let approve = json!({
        "routineId": proposed.id, "revision": proposed.revision, "enabled": true,
    });
    let approved = ok(env, "crew_routine_approve", Some("stale-1"), approve).await;
    let current = approved["routine"]["revision"].as_u64().unwrap();
    assert_eq!(approved["routine"]["approvedRevision"], current);

    let stale = json!({ "routineId": proposed.id, "revision": proposed.revision });
    let refused = send(env, "crew_routine_delete", None, stale).await;
    let error = refused.err.unwrap();
    assert_eq!(error.code, "REVISION_CONFLICT");
    assert_eq!(error.details, Some(json!({ "currentRevision": current })));
    let of_member = json!({ "memberId": "rt-stale-delete" });
    let listed = ok(env, "crew_routines", None, of_member.clone()).await;
    assert_eq!(listed["routines"][0]["armed"], true);

    let read = json!({ "routineId": proposed.id, "revision": current });
    assert_eq!(ok(env, "crew_routine_delete", None, read).await, json!({}));
    let listed = ok(env, "crew_routines", None, of_member).await;
    assert_eq!(listed["routines"], json!([]));
}

/// To turn a proposal on for somebody else is a yes to the routine. It is no
/// proof for the addresses that the member wrote into it.
#[tokio::test]
async fn an_address_in_a_proposal_is_not_known_when_a_person_moves_or_changes_it() {
    let host = host(&["rt-idea", "rt-moved"]);
    let env = &host.env;
    let has = |address: &str| {
        let list = host.crew.known_addresses(address, None).unwrap();
        list.to_string().contains(address)
    };
    let agus = "agus@idea-of-a-member.example";
    let sari = "sari@typed-by-a-person.example";
    let message = format!("Every Friday send the stock list to {agus}");
    let member = MemberId::parse("rt-idea").unwrap();
    let proposed = host
        .service
        .create_routine(&member, hourly("Digest", &message))
        .unwrap();

    let mut moved = digest("rt-moved");
    moved["message"] = json!(message);
    ok(env, "crew_routine_save", Some("idea-1"), moved).await;
    assert!(!has(agus), "moved as it is");

    let mut moved = digest("rt-moved");
    moved["message"] = json!(format!("Every Monday send it to {agus} and {sari}"));
    ok(env, "crew_routine_save", Some("idea-2"), moved).await;
    assert!(!has(agus), "moved and changed");
    assert!(has(sari), "the person typed that one");

    let mut changed = digest("rt-idea");
    changed["message"] = json!(message.replace("Friday", "Tuesday"));
    changed["routineId"] = json!(proposed.id);
    changed["baseRevision"] = json!(proposed.revision);
    ok(env, "crew_routine_save", Some("idea-3"), changed).await;
    assert!(!has(agus), "one word changed");
}

#[tokio::test]
async fn a_proposal_is_listed_and_waits_for_its_approval() {
    let host = host(&["rt-first", "rt-second"]);
    let env = &host.env;
    let member = |id: &str| MemberId::parse(id).unwrap();
    let make = |id: &str, name: &str| {
        host.service
            .create_routine(&member(id), hourly(name, "hi"))
            .unwrap()
    };
    let proposed = make("rt-second", "Digest");
    make("rt-first", "beta");
    make("rt-first", "Alpha");

    let listed = ok(env, "crew_routines", None, json!({})).await;
    let names: Vec<&str> = listed["routines"]
        .as_array()
        .unwrap()
        .iter()
        .map(|routine| routine["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["Alpha", "beta", "Digest"]);
    assert_eq!(listed["routines"][2]["proposed"], true);
    assert_eq!(listed["routines"][2]["proposedBy"], "Member rt-second");

    let id = proposed.id.as_str();
    assert_eq!(
        code(
            env,
            "crew_routine_run_now",
            Some("run-2"),
            json!({ "routineId": id })
        )
        .await,
        "CREW_ROUTINE_NOT_APPROVED"
    );
    let approve = json!({ "routineId": id, "revision": proposed.revision, "enabled": true });
    let approved = ok(env, "crew_routine_approve", Some("approve-1"), approve).await;
    assert_eq!(approved["routine"]["armed"], true);
    assert_eq!(approved["routine"]["proposed"], false);
    assert!(approved["routine"].get("proposedBy").is_none());
}

#[tokio::test]
async fn letting_a_member_go_deletes_their_routines() {
    let host = host(&["rt-gone"]);
    let env = &host.env;
    ok(env, "crew_routine_save", Some("gone-1"), digest("rt-gone")).await;
    let reply = super::super::crew::handle_crew_member_let_go(
        "gone".into(),
        &json!({ "memberId": "rt-gone" }),
    );
    assert!(reply.ok, "{reply:?}");
    assert!(host.service.routines().unwrap().is_empty());
    for (request, command) in [
        ("crew_routine_save", "gone-2"),
        ("crew_routine_ask", "gone-3"),
    ] {
        let payload = if request == "crew_routine_ask" {
            json!({ "memberId": "rt-gone", "text": "Every day" })
        } else {
            digest("rt-gone")
        };
        assert_eq!(
            code(env, request, Some(command), payload).await,
            "not_found"
        );
    }
}

#[tokio::test]
async fn a_let_go_that_was_not_synced_still_deletes_the_routines() {
    let host = host(&["rt-unsynced"]);
    let env = &host.env;
    ok(
        env,
        "crew_routine_save",
        Some("unsynced-1"),
        digest("rt-unsynced"),
    )
    .await;
    let data_dir = host.crew.homes().root().parent().unwrap().to_path_buf();
    let reply = crate::acp::atomic_file::sync_fault::during(&data_dir, || {
        super::super::crew::handle_crew_member_let_go(
            "unsynced".into(),
            &json!({ "memberId": "rt-unsynced" }),
        )
    });
    assert_eq!(reply.err.unwrap().code, "CREW_WRITE_FAILED");
    assert!(host.crew.state().member("rt-unsynced").is_none());
    assert!(host.service.routines().unwrap().is_empty());
}

#[tokio::test]
async fn a_refused_let_go_deletes_no_routine() {
    // `rt-refused` is not on the crew, as when a damaged record hides it.
    let host = host(&["rt-refused-2"]);
    host.crew.let_go("rt-refused-2").unwrap();
    let hidden = MemberId::parse("rt-refused").unwrap();
    host.service
        .create_routine(&hidden, hourly("Digest", "hi"))
        .unwrap();
    let reply = super::super::crew::handle_crew_member_let_go(
        "refused".into(),
        &json!({ "memberId": "rt-refused" }),
    );
    assert_eq!(reply.err.unwrap().code, "not_found");
    assert_eq!(scopes(&host.service), ["crew:rt-refused"]);
}

/// The scope of every routine, sorted.
fn scopes(service: &AutomationService) -> Vec<String> {
    let mut scopes: Vec<String> = service
        .routines()
        .unwrap()
        .into_iter()
        .map(|routine| routine.project_id)
        .collect();
    scopes.sort();
    scopes
}

/// A crew of `writer` and `reader` in `dir` that let `writer-2` go, and a
/// service with one routine of each that no let-go reached.
fn left_behind(
    dir: &std::path::Path,
) -> (
    AutomationService,
    crate::automation::test_support::TestEngine,
) {
    let crew = CrewStore::open(dir);
    for id in ["writer", "reader", "writer-2"] {
        crew.upsert_member(crate::crew::test_member(id), None)
            .unwrap();
    }
    crew.let_go("writer-2").unwrap();
    let chats: Arc<dyn MemberChats> = FakeChats::delivering();
    let te = test_engine_with_chats(Some(chats));
    let service = AutomationService::new(te.engine.clone(), no_history());
    for id in ["writer", "reader", "writer-2"] {
        service
            .create_routine(&MemberId::parse(id).unwrap(), hourly("Digest", "hi"))
            .unwrap();
    }
    (service, te)
}

/// Rewrites the crew record in `dir`.
fn edit_record(dir: &std::path::Path, edit: impl FnOnce(&mut Value)) {
    let path = dir.join("crew.json");
    let mut record: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    edit(&mut record);
    std::fs::write(&path, record.to_string()).unwrap();
}

fn drop_writer(record: &mut Value) {
    record["members"]
        .as_array_mut()
        .unwrap()
        .retain(|member| member["id"] != "writer");
}

#[tokio::test]
async fn routines_left_by_a_let_go_are_deleted_at_start() {
    let dir = tempfile::tempdir().unwrap();
    let (service, _te) = left_behind(dir.path());
    routine_watch::delete_orphans(&service, &CrewStore::open(dir.path()));
    assert_eq!(scopes(&service), ["crew:reader", "crew:writer"]);
}

#[tokio::test]
async fn a_member_missing_from_a_whole_record_keeps_their_routines_at_start() {
    let dir = tempfile::tempdir().unwrap();
    let (service, _te) = left_behind(dir.path());
    edit_record(dir.path(), drop_writer);
    routine_watch::delete_orphans(&service, &CrewStore::open(dir.path()));
    // The folder `writer-2-<ms>` is no proof that `writer` was let go.
    assert_eq!(scopes(&service), ["crew:reader", "crew:writer"]);
}

/// A way to spoil the crew folder, with the name a failure prints.
type Damage = (&'static str, fn(&std::path::Path));

#[tokio::test]
async fn a_crew_record_that_did_not_load_whole_deletes_nothing_at_start() {
    let damages: [Damage; 4] = [
        ("missing", |dir| {
            std::fs::remove_file(dir.join("crew.json")).unwrap();
        }),
        ("corrupt", |dir| {
            std::fs::write(dir.join("crew.json"), "{ not json").unwrap();
        }),
        ("an invalid entry", |dir| {
            edit_record(dir, |record| {
                record["members"][0]["id"] = json!("Not An Id")
            });
        }),
        ("a newer version", |dir| {
            edit_record(dir, |record| record["version"] = json!(9_999));
        }),
    ];
    for (damage, apply) in damages {
        let dir = tempfile::tempdir().unwrap();
        let (service, _te) = left_behind(dir.path());
        apply(dir.path());
        routine_watch::delete_orphans(&service, &CrewStore::open(dir.path()));
        assert_eq!(
            scopes(&service),
            ["crew:reader", "crew:writer", "crew:writer-2"],
            "{damage}"
        );
    }
}

#[tokio::test]
async fn a_later_member_with_a_let_go_id_keeps_their_routines() {
    let dir = tempfile::tempdir().unwrap();
    let (service, te) = left_behind(dir.path());
    let id = MemberId::parse("writer-2").unwrap();
    let crew = CrewStore::open(dir.path());
    let let_go_at = i64::try_from(crew.let_go_at(&id).unwrap()).unwrap();
    te.clock.set(let_go_at + 1);
    let newer = service.create_routine(&id, hourly("Newer", "hi")).unwrap();

    // The proof of the first let-go is still there and the record does not
    // name the later hire: only what the first hire left goes.
    routine_watch::delete_orphans(&service, &crew);
    assert_eq!(
        scopes(&service),
        ["crew:reader", "crew:writer", "crew:writer-2"]
    );
    assert!(service.routine(&newer.id).is_ok());
}

#[tokio::test]
async fn seen_clears_the_failures_and_a_past_time_is_refused() {
    let host = host(&["rt-seen"]);
    let env = &host.env;
    *host.chats.reply.lock() = Some(Err(RoutinePostError::Unavailable("chat_unavailable")));
    let saved = ok(env, "crew_routine_save", Some("seen-1"), digest("rt-seen")).await;
    let id = saved["routine"]["id"].as_str().unwrap().to_string();
    let by_id = json!({ "routineId": id });
    let ran = ok(env, "crew_routine_run_now", Some("seen-2"), by_id.clone()).await;
    let run = RunId::from(ran["run"]["runId"].as_str().unwrap().to_string());
    run_settled(host.service.engine().store(), &run).await;
    let listed = ok(env, "crew_routines", None, json!({ "memberId": "rt-seen" })).await;
    assert_eq!(listed["routines"][0]["unseenFailures"], 1);
    for _ in 0..2 {
        let seen = ok(env, "crew_routine_seen", None, by_id.clone()).await;
        assert_eq!(seen["routine"]["unseenFailures"], 0);
        assert_eq!(seen["routine"]["lastRun"]["status"], "failed");
    }

    let mut past = digest("rt-seen");
    past["when"] = json!({ "kind": "at", "at": 1 });
    let refused = send(env, "crew_routine_save", Some("seen-3"), past).await;
    assert_refusal("crew_routine_save.issues", &refused);

    // The run id only breaks a tie on `before`.
    let runs = json!({ "beforeRunId": run.as_str() });
    assert_eq!(
        code(env, "crew_routine_runs", None, runs).await,
        "VALIDATION_ERROR"
    );
    let started = ran["run"]["startedAt"].as_i64().unwrap();
    let runs = json!({ "before": started, "beforeRunId": run.as_str() });
    let rest = ok(env, "crew_routine_runs", None, runs).await;
    assert_eq!(rest["runs"], json!([]));
}

#[tokio::test]
async fn an_event_routine_turns_on_only_with_an_app_that_can_be_checked() {
    let host = host(&["rt-event"]);
    let env = &host.env;
    let mut mail = digest("rt-event");
    mail["when"] = json!({ "kind": "app_items", "server_id": "srv-mail", "tool": "search_mail",
        "arguments": [], "items": "{{result.messages}}", "key": "{{item.id}}",
        "every_ms": 300_000 });
    // This host has no apps.
    let refused = send(env, "crew_routine_save", Some("event-1"), mail.clone()).await;
    let refusal = refused.err.unwrap();
    assert_eq!(refusal.code, "VALIDATION_ERROR");
    assert_eq!(
        refusal.details.unwrap()["issues"][0]["code"],
        "unknown_mcp_server"
    );
    assert!(host.service.routines().unwrap().is_empty());

    mail["enabled"] = json!(false);
    let off = ok(env, "crew_routine_save", Some("event-2"), mail.clone()).await;
    let routine = &off["routine"];
    assert_eq!(routine["when"], mail["when"]);
    assert_eq!(routine["armed"], false);
    assert_eq!(routine["upcoming"], json!([]));
    assert_eq!(routine["eventsToday"], 0);
    assert_eq!(routine["failing"], false);
    let id = &routine["id"];
    let on = json!({ "routineId": id, "enabled": true });
    assert_eq!(
        code(env, "crew_routine_set_enabled", None, on).await,
        "VALIDATION_ERROR"
    );
    let approve = json!({ "routineId": id, "revision": 1, "enabled": true });
    assert_eq!(
        code(env, "crew_routine_approve", Some("event-3"), approve).await,
        "VALIDATION_ERROR"
    );
    let stale = json!({ "routineId": id, "revision": 9 });
    let refused = send(env, "crew_routine_run_now", Some("event-4"), stale).await;
    let refusal = refused.err.unwrap();
    assert_eq!(refusal.code, "REVISION_CONFLICT");
    assert_eq!(refusal.details.unwrap()["currentRevision"], 1);
    // The command id now stands for revision 9.
    let current = json!({ "routineId": id, "revision": 1 });
    assert_eq!(
        code(env, "crew_routine_run_now", Some("event-4"), current).await,
        "command_conflict"
    );

    // A schedule routine has none of the event fields.
    let hourly = ok(
        env,
        "crew_routine_save",
        Some("event-5"),
        digest("rt-event"),
    )
    .await;
    assert!(hourly["routine"].get("eventsToday").is_none());
    assert!(hourly["routine"].get("failing").is_none());
}

#[tokio::test]
async fn an_app_that_is_down_blocks_only_a_change_of_what_is_watched() {
    let host = host(&["rt-down"]);
    let env = &host.env;
    let mut mail = digest("rt-down");
    mail["when"] = json!({ "kind": "app_items", "server_id": "srv-mail", "tool": "search_mail",
        "arguments": [], "items": "{{result.messages}}", "key": "{{item.id}}",
        "every_ms": 300_000 });
    // Turned on while the app was there; this host has it no more.
    let on = host
        .service
        .save_routine(
            &MemberId::parse("rt-down").unwrap(),
            None,
            RoutineDraft {
                name: "Digest".into(),
                message: "Sum up my inbox.".into(),
                when: serde_json::from_value(mail["when"].clone()).unwrap(),
                missed: crate::automation::scope::Missed::RunOnce,
                answers: None,
            },
            Some(true),
        )
        .unwrap();
    mail["routineId"] = json!(on.id);
    mail["baseRevision"] = json!(on.revision);
    mail["message"] = json!("Answer my inbox.");
    mail["when"]["every_ms"] = json!(600_000);
    let edited = ok(env, "crew_routine_save", Some("down-1"), mail.clone()).await;
    assert_eq!(edited["routine"]["message"], "Answer my inbox.");
    assert_eq!(edited["routine"]["armed"], true);

    mail["baseRevision"] = edited["routine"]["revision"].clone();
    mail["when"]["tool"] = json!("list_mail");
    assert_eq!(
        code(env, "crew_routine_save", Some("down-2"), mail).await,
        "VALIDATION_ERROR"
    );
    assert_eq!(
        host.service.routine(&on.id).unwrap().revision,
        on.revision + 1
    );
}

#[tokio::test]
async fn a_projects_automation_and_bad_requests_are_refused() {
    let host = host(&["rt-bad"]);
    let env = &host.env;
    let project = host.service.create("p1", "Digest").unwrap();
    let id = project.id.as_str();
    let by_id = json!({ "routineId": id });
    for (request, command, payload) in [
        ("crew_routine_delete", None, by_id.clone()),
        ("crew_routine_seen", None, by_id.clone()),
        ("crew_routine_run_now", Some("bad-1"), by_id),
        (
            "crew_routine_set_enabled",
            None,
            json!({ "routineId": id, "enabled": true }),
        ),
        (
            "crew_routine_approve",
            Some("bad-2"),
            json!({ "routineId": id, "revision": 1, "enabled": true }),
        ),
        ("crew_routine_cancel_run", None, json!({ "runId": "none" })),
        ("crew_routines", None, json!({ "memberId": "rt-nobody" })),
    ] {
        assert_eq!(
            code(env, request, command, payload).await,
            "not_found",
            "{request}"
        );
    }
    assert!(host.service.get(&project.id).is_ok());

    let mut never = digest("rt-bad");
    never["when"] = json!({ "kind": "cron", "expr": "nope", "timezone": "UTC" });
    let refused = send(env, "crew_routine_save", Some("bad-3"), never).await;
    let refusal = refused.err.unwrap();
    assert_eq!(refusal.code, "VALIDATION_ERROR");
    assert!(!refusal.details.unwrap()["issues"]
        .as_array()
        .unwrap()
        .is_empty());
    for (command, text) in [
        ("bad-4", String::new()),
        ("bad-5", "x".repeat(MAX_ASK_BYTES + 1)),
    ] {
        let payload = json!({ "memberId": "rt-bad", "text": text });
        assert_eq!(
            code(env, "crew_routine_ask", Some(command), payload).await,
            "VALIDATION_ERROR"
        );
    }
}

#[tokio::test]
async fn a_routine_request_goes_to_the_members_chat() {
    let host = host(&["rt-ask"]);
    let hire = host.crew.state().member("rt-ask").unwrap().created_at;
    let member = MemberId::parse("rt-ask").unwrap();
    host.crew
        .set_member_chat(&member, hire, Some("rt-ask-chat"))
        .unwrap();
    let prompts = host
        .env
        .acp
        .install_approval_test_agent(crate::acp::AgentId("rt-ask-agent".into()), "rt-ask-chat");
    let payload = json!({ "memberId": "rt-ask", "text": "Every morning sum up my inbox" });
    let asked = ok(&host.env, "crew_routine_ask", Some("ask-1"), payload).await;
    assert_eq!(asked["chatId"], "rt-ask-chat");
    let sent = prompts.lock()[0].to_string();
    assert!(sent.contains("Every morning sum up my inbox"), "{sent}");
    assert!(sent.contains("troupe-routine-request"), "{sent}");
}

#[tokio::test]
async fn reads_need_view_and_changes_need_write_and_a_command_id() {
    let host = host(&[]);
    for request in ["crew_routines", "crew_routine_runs"] {
        assert!(
            matches!(ws_requirement(request), Requirement::View),
            "{request}"
        );
    }
    for request in [
        "crew_routine_save",
        "crew_routine_approve",
        "crew_routine_set_enabled",
        "crew_routine_seen",
        "crew_routine_run_now",
        "crew_routine_cancel_run",
        "crew_routine_delete",
        "crew_routine_ask",
    ] {
        assert!(
            matches!(ws_requirement(request), Requirement::Write),
            "{request}"
        );
    }
    for request in [
        "crew_routine_save",
        "crew_routine_approve",
        "crew_routine_run_now",
        "crew_routine_ask",
    ] {
        assert_eq!(
            code(&host.env, request, None, json!({})).await,
            "invalid_command_id"
        );
    }
}

#[tokio::test]
async fn without_an_automation_service_routines_are_unavailable() {
    let Host {
        env, _installed, ..
    } = host(&[]);
    drop(_installed);
    assert_eq!(
        code(&env, "crew_routines", None, json!({})).await,
        "CREW_ROUTINES_UNAVAILABLE"
    );
    let watch = json!({ "watch": "crew", "scope": "routines" });
    assert_eq!(
        code(&env, "watch", None, watch).await,
        "CREW_ROUTINES_UNAVAILABLE"
    );
}

#[tokio::test]
async fn a_burst_of_changes_reaches_a_watcher_as_one_delta() {
    let mut host = host(&["rt-watch"]);
    let member = MemberId::parse("rt-watch").unwrap();
    let watch = json!({ "watch": "crew", "scope": "routines" });
    ok(&host.env, "watch", None, watch).await;
    let Ok(Outbound::Watch(state)) = host.out.try_recv() else {
        panic!("the state comes first");
    };
    assert_eq!(state.state_value().unwrap()["routines"], json!([]));

    tokio::spawn(routine_watch::forward_changes(
        host.service.subscribe(),
        Arc::downgrade(&host.service),
        host.env.relay.clone(),
    ));
    // A project's automation is not the watchers' business.
    host.service.create("p1", "Digest").unwrap();
    for name in ["One", "Two", "Three"] {
        host.service
            .create_routine(&member, hourly(name, "hi"))
            .unwrap();
    }
    tokio::time::sleep(Duration::from_millis(1_500)).await;
    let Ok(Outbound::Watch(delta)) = host.out.try_recv() else {
        panic!("one delta for the burst");
    };
    let routines = &delta.delta_value().unwrap()["routines"];
    assert_eq!(routines.as_array().unwrap().len(), 3);
    assert_eq!(routines[0]["memberId"], "rt-watch");
    assert!(host.out.try_recv().is_err(), "exactly one delta");
}

/// A host with one routine of `member`, whose watcher has the state already.
async fn watched_routine(member: &str) -> Host {
    let mut host = host(&[member]);
    let id = MemberId::parse(member).unwrap();
    host.service
        .create_routine(&id, hourly("Digest", "hi"))
        .unwrap();
    let watch = json!({ "watch": "crew", "scope": "routines" });
    ok(&host.env, "watch", None, watch).await;
    assert!(matches!(host.out.try_recv(), Ok(Outbound::Watch(_))));
    tokio::spawn(routine_watch::forward_changes(
        host.service.subscribe(),
        Arc::downgrade(&host.service),
        host.env.relay.clone(),
    ));
    // The task reads the names it starts from before it first waits.
    tokio::task::yield_now().await;
    host
}

/// A proposal is signed with its member's name, so a new name is a change of
/// the routines. Another change of the crew is not.
#[tokio::test]
async fn a_renamed_member_signs_its_routines_with_the_new_name() {
    let mut host = watched_routine("rt-renamed").await;
    let mut member = crate::crew::test_member("rt-renamed");
    member.title = "Editor".to_string();
    host.crew.upsert_member(member.clone(), None).unwrap();
    tokio::time::sleep(Duration::from_millis(1_000)).await;
    assert!(host.out.try_recv().is_err(), "no routine changed");

    member.name = "Nadia".to_string();
    host.crew.upsert_member(member, None).unwrap();
    tokio::time::sleep(Duration::from_millis(1_500)).await;
    let Ok(Outbound::Watch(delta)) = host.out.try_recv() else {
        panic!("a delta for the new name");
    };
    let routines = &delta.delta_value().unwrap()["routines"];
    assert_eq!(routines[0]["proposedBy"], "Nadia");
}

#[tokio::test]
async fn a_new_name_waits_until_the_routines_can_be_read() {
    let mut host = watched_routine("rt-unread").await;
    let table = |from: &str, to: &str| {
        let sql = format!("ALTER TABLE {from} RENAME TO {to};");
        host.service.engine().store().raw_sql(&sql);
    };
    tokio::time::pause();
    table("automation", "unread");
    let mut member = crate::crew::test_member("rt-unread");
    member.name = "Nadia".to_string();
    host.crew.upsert_member(member, None).unwrap();
    tokio::time::sleep(Duration::from_millis(1_500)).await;
    assert!(host.out.try_recv().is_err(), "nothing was read");

    table("unread", "automation");
    tokio::time::sleep(routine_watch::LOOKUP_RETRY * 2).await;
    let Ok(Outbound::Watch(delta)) = host.out.try_recv() else {
        panic!("a delta for the new name");
    };
    let routines = &delta.delta_value().unwrap()["routines"];
    assert_eq!(routines[0]["proposedBy"], "Nadia");
}

/// The change of a routine has no other event, so the delta must not be lost,
/// and an empty list would tell the watchers that every routine is gone.
#[tokio::test]
async fn a_changed_routine_waits_until_the_routines_can_be_read() {
    let mut host = watched_routine("rt-changed").await;
    let store = host.service.engine().store();
    tokio::time::pause();
    let id = MemberId::parse("rt-changed").unwrap();
    host.service
        .create_routine(&id, hourly("Report", "hi"))
        .unwrap();
    store.raw_sql("ALTER TABLE automation RENAME TO unread;");
    tokio::time::sleep(Duration::from_millis(1_500)).await;
    assert!(host.out.try_recv().is_err(), "nothing was read");

    store.raw_sql("ALTER TABLE unread RENAME TO automation;");
    tokio::time::sleep(routine_watch::LOOKUP_RETRY * 2).await;
    let Ok(Outbound::Watch(delta)) = host.out.try_recv() else {
        panic!("a delta for the new routine");
    };
    let routines = &delta.delta_value().unwrap()["routines"];
    assert_eq!(routines.as_array().unwrap().len(), 2);
}

#[tokio::test]
async fn a_watch_is_refused_while_the_routines_cannot_be_read() {
    let mut host = host(&["rt-first-look"]);
    let store = host.service.engine().store();
    let watch = || json!({ "watch": "crew", "scope": "routines" });
    store.raw_sql("ALTER TABLE automation RENAME TO unread;");
    let refused = code(&host.env, "watch", None, watch()).await;
    assert_eq!(refused, "CREW_ROUTINES_FAILED");
    assert!(host.out.try_recv().is_err(), "no empty list");

    store.raw_sql("ALTER TABLE unread RENAME TO automation;");
    ok(&host.env, "watch", None, watch()).await;
    assert!(matches!(host.out.try_recv(), Ok(Outbound::Watch(_))));
}
