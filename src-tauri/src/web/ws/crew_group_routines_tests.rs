//! The same requests for a group.

use super::*;
use crate::automation::scope::Owner;
use crate::crew::CrewGroup;

/// The group `id` of `members`; the first leads. All have the same name.
fn group(id: &str, members: &[&str], keeps_to_itself: bool) -> CrewGroup {
    serde_json::from_value(json!({
        "id": id, "name": "Shop team", "members": members, "lead": members.first(),
        "keepsToItself": keeps_to_itself
    }))
    .unwrap()
}

fn plan(group: &str) -> Value {
    json!({ "groupId": group, "name": "Plan", "message": "Post the plan.",
            "when": { "kind": "every", "every_ms": 3_600_000, "anchor_ms": 0 } })
}

fn owner(group: &str) -> Owner {
    Owner::Group(group.to_string())
}

#[tokio::test]
async fn a_group_has_its_own_routines_also_next_to_one_of_the_same_name() {
    let host = host(&["gr-ana", "gr-ben"]);
    for id in ["gr-shop", "gr-shop-2"] {
        let group = group(id, &["gr-ana", "gr-ben"], false);
        host.crew.upsert_group(group).unwrap();
    }
    let env = &host.env;
    let mut draft = plan("gr-shop");
    draft["answers"] = json!("gr-ben");
    let saved = ok(env, "crew_routine_save", Some("gr-1"), draft.clone()).await;
    let routine = &saved["routine"];
    assert_eq!(routine["groupId"], "gr-shop");
    assert_eq!(routine["answers"], "gr-ben");
    assert_eq!(routine.get("memberId"), None);
    assert_eq!(
        (&routine["armed"], &routine["revision"]),
        (&json!(true), &json!(1))
    );
    assert!(routine["whenLabel"].is_string() && routine["upcoming"].is_array());
    let id = routine["id"].clone();
    ok(env, "crew_routine_save", Some("gr-2"), plan("gr-shop-2")).await;

    let of = |filter: Value| ok(env, "crew_routines", None, filter);
    let shop = of(json!({ "groupId": "gr-shop" })).await;
    assert_eq!(shop["routines"], json!([]));
    assert_eq!(shop["groupRoutines"], json!([routine]));
    let lead = of(json!({ "memberId": "gr-ana" })).await;
    let none = json!({ "watchesPages": true, "routines": [], "groupRoutines": [] });
    assert_eq!(lead, none);
    let all = of(json!({})).await;
    assert_eq!(all["groupRoutines"].as_array().unwrap().len(), 2);

    let run = json!({ "routineId": id, "revision": 1 });
    let ran = ok(env, "crew_routine_run_now", Some("gr-3"), run).await;
    assert_eq!(ran["run"]["groupId"], "gr-shop");
    let run = RunId::from(ran["run"]["runId"].as_str().unwrap().to_string());
    run_settled(host.service.engine().store(), &run).await;
    {
        let to = host.chats.to_groups.lock();
        let to: Vec<_> = to
            .iter()
            .map(|to| (to.group_id.as_str(), to.answers.as_deref()))
            .collect();
        assert_eq!(to, [("gr-shop", Some("gr-ben"))]);
    }
    for (filter, count) in [
        (json!({ "groupId": "gr-shop" }), 1),
        (json!({ "groupId": "gr-shop-2" }), 0),
        (json!({ "memberId": "gr-ben" }), 0),
    ] {
        let runs = ok(env, "crew_routine_runs", None, filter.clone()).await;
        assert_eq!(runs["runs"].as_array().unwrap().len(), count, "{filter}");
    }

    // The routine of one group cannot be saved as that of the other.
    let mut edit = plan("gr-shop-2");
    edit["routineId"] = id.clone();
    edit["baseRevision"] = json!(1);
    let taken = code(env, "crew_routine_save", Some("gr-4"), edit.clone()).await;
    assert_eq!(taken, "not_found");
    edit["groupId"] = json!("gr-shop");
    let edited = ok(env, "crew_routine_save", Some("gr-5"), edit).await;
    assert_eq!(
        edited["routine"].get("answers"),
        None,
        "it is up to the group"
    );
}

#[tokio::test]
async fn a_save_is_for_one_member_or_one_group() {
    let host = host(&["gr-one", "gr-other"]);
    host.crew
        .upsert_group(group("gr-desk", &["gr-one"], false))
        .unwrap();
    let env = &host.env;
    let with = |field: &str, value: Value| {
        let mut draft = plan("gr-desk");
        draft[field] = value;
        draft
    };
    let mut nobodys = plan("gr-desk");
    nobodys.as_object_mut().unwrap().remove("groupId");
    let mut of_member = digest("gr-one");
    of_member["answers"] = json!("gr-one");
    let when = json!({ "kind": "app_items", "server_id": "srv-mail", "tool": "search_mail",
        "arguments": [], "items": "{{result.messages}}", "key": "{{item.id}}",
        "every_ms": 300_000 });
    for (n, (draft, refusal)) in [
        (with("memberId", json!("gr-one")), "VALIDATION_ERROR"),
        (nobodys, "VALIDATION_ERROR"),
        (of_member, "VALIDATION_ERROR"),
        (with("answers", json!("gr-other")), "VALIDATION_ERROR"),
        (with("when", when), "VALIDATION_ERROR"),
        (with("groupId", json!("gr-nowhere")), "not_found"),
        (with("groupId", json!("../gr")), "not_found"),
    ]
    .into_iter()
    .enumerate()
    {
        let command = format!("gr-refused-{n}");
        let got = code(env, "crew_routine_save", Some(&command), draft).await;
        assert_eq!(got, refusal, "{n}");
    }
    let both = json!({ "memberId": "gr-one", "groupId": "gr-desk" });
    for request in ["crew_routines", "crew_routine_runs"] {
        assert_eq!(
            code(env, request, None, both.clone()).await,
            "VALIDATION_ERROR"
        );
    }
    let nowhere = json!({ "groupId": "gr-nowhere" });
    assert_eq!(code(env, "crew_routines", None, nowhere).await, "not_found");
    assert!(host.service.routines().unwrap().is_empty());
}

#[tokio::test]
async fn a_deleted_group_takes_its_routines_and_their_runs_along() {
    let host = host(&["gr-gone"]);
    // The turn runs until it is stopped.
    *host.chats.reply.lock() = None;
    let team = group("gr-gone-team", &["gr-gone"], false);
    host.crew.upsert_group(team.clone()).unwrap();
    let env = &host.env;
    let saved = ok(
        env,
        "crew_routine_save",
        Some("gone-1"),
        plan("gr-gone-team"),
    )
    .await;
    let run = json!({ "routineId": saved["routine"]["id"] });
    let ran = ok(env, "crew_routine_run_now", Some("gone-2"), run).await;
    let run = RunId::from(ran["run"]["runId"].as_str().unwrap().to_string());
    let gone = json!({ "groupId": "gr-gone-team" });
    ok(env, "crew_group_delete", Some("gone-3"), gone).await;
    let ended = run_settled(host.service.engine().store(), &run).await;
    assert_eq!(ended.status, RunStatus::Cancelled);
    assert!(host.service.routines().unwrap().is_empty());

    // One that a crash left there does not come with a new group of the id. An
    // edit of that group keeps what it has.
    host.service
        .create_routine(owner("gr-gone-team"), hourly("Left", "hi"))
        .unwrap();
    let team = json!({ "group": team });
    ok(env, "crew_group_upsert", Some("gone-4"), team.clone()).await;
    assert!(host.service.routines().unwrap().is_empty());
    ok(
        env,
        "crew_routine_save",
        Some("gone-5"),
        plan("gr-gone-team"),
    )
    .await;
    ok(env, "crew_group_upsert", Some("gone-6"), team).await;
    assert_eq!(scopes(&host.service), ["crew:group:gr-gone-team"]);
}

#[tokio::test]
async fn routines_of_a_group_that_is_gone_are_deleted_at_start_when_the_record_is_whole() {
    let left = |dir: &std::path::Path| {
        let crew = CrewStore::open(dir);
        crew.upsert_member(crate::crew::test_member("reader"), None)
            .unwrap();
        crew.upsert_group(group("desk", &["reader"], false))
            .unwrap();
        let chats: Arc<dyn MemberChats> = FakeChats::delivering();
        let te = test_engine_with_chats(Some(chats));
        let service = AutomationService::new(te.engine.clone(), no_history());
        for id in ["desk", "gone"] {
            let draft = hourly("Plan", "hi");
            service.create_routine(owner(id), draft).unwrap();
        }
        service
    };
    let dir = tempfile::tempdir().unwrap();
    let service = left(dir.path());
    routine_watch::delete_orphans(&service, &CrewStore::open(dir.path()));
    assert_eq!(scopes(&service), ["crew:group:desk"]);

    let dir = tempfile::tempdir().unwrap();
    let service = left(dir.path());
    edit_record(dir.path(), |record| {
        record["groups"][0]["id"] = json!("Not An Id")
    });
    let crew = CrewStore::open(dir.path());
    routine_watch::delete_orphans(&service, &crew);
    // Nor when somebody makes the lost group again.
    routine_watch::before_group(&service, &crew, "desk");
    assert_eq!(scopes(&service), ["crew:group:desk", "crew:group:gone"]);
}

#[tokio::test]
async fn a_watcher_gets_the_routines_of_the_groups_beside_the_others() {
    let mut host = watched_routine("gr-watch").await;
    let team = group("gr-watch-team", &["gr-watch"], false);
    host.crew.upsert_group(team).unwrap();
    host.service
        .create_routine(owner("gr-watch-team"), hourly("Plan", "hi"))
        .unwrap();
    tokio::time::sleep(Duration::from_millis(1_500)).await;
    let Ok(Outbound::Watch(delta)) = host.out.try_recv() else {
        panic!("a group's routine is the watchers' business");
    };
    let delta = delta.delta_value().unwrap();
    assert_eq!(delta["routines"][0]["memberId"], "gr-watch");
    assert_eq!(delta["routines"].as_array().unwrap().len(), 1);
    assert_eq!(delta["groupRoutines"][0]["groupId"], "gr-watch-team");
    assert_eq!(delta["groupRoutines"][0]["proposed"], true);
}

/// The person wrote it for that group alone, so nowhere else is it named, and
/// it goes when the group goes.
#[tokio::test]
async fn an_address_in_the_sentence_of_a_group_that_keeps_to_itself_stays_there() {
    let host = host(&["gr-quiet"]);
    let env = &host.env;
    let private = group("gr-board", &["gr-quiet"], true);
    let open = group("gr-lobby", &["gr-quiet"], false);
    host.crew.upsert_group(private).unwrap();
    host.crew.upsert_group(open).unwrap();
    for (id, address) in [
        ("gr-board", "hendra@only-in-the-board.example"),
        ("gr-lobby", "hendra@in-the-lobby.example"),
    ] {
        let mut draft = plan(id);
        draft["message"] = json!(format!("Mail the plan to {address}"));
        ok(env, "crew_routine_save", Some(id), draft).await;
    }
    let row = |address: &'static str| async move {
        let list = ok(env, "crew_addresses", None, json!({ "query": address })).await;
        let rows = list["addresses"].as_array().unwrap().clone();
        rows.into_iter().find(|row| row["address"] == address)
    };
    let private = "hendra@only-in-the-board.example";
    assert_eq!(row(private).await.unwrap()["onlyIn"], json!(["gr-board"]));
    let open = row("hendra@in-the-lobby.example").await.unwrap();
    assert_eq!(open.get("onlyIn"), None);

    let gone = json!({ "groupId": "gr-board" });
    ok(env, "crew_group_delete", Some("quiet-1"), gone).await;
    assert_eq!(row(private).await, None);
}

/// What a run brought is judged when it is told, not when the run ended.
#[tokio::test]
async fn what_a_run_brought_is_left_out_once_its_group_keeps_to_itself_or_is_gone() {
    let host = host(&["gr-said"]);
    *host.chats.reply.lock() = Some(Ok(crate::automation::engine::RoutineTurn {
        chat_id: "gr-said-in-team".to_string(),
        summary: Some("The shop window.".to_string()),
    }));
    let team = |keeps_to_itself| group("gr-said-team", &["gr-said"], keeps_to_itself);
    host.crew.upsert_group(team(false)).unwrap();
    let env = &host.env;
    let draft = plan("gr-said-team");
    let saved = ok(env, "crew_routine_save", Some("said-1"), draft).await;
    let run = json!({ "routineId": saved["routine"]["id"] });
    let ran = ok(env, "crew_routine_run_now", Some("said-2"), run.clone()).await;
    let id = RunId::from(ran["run"]["runId"].as_str().unwrap().to_string());
    let ended = run_settled(host.service.engine().store(), &id).await;
    assert_eq!(ended.summary.as_deref(), Some("The shop window."));

    let summary = || async {
        let mut runs = ok(env, "crew_routine_runs", None, run.clone()).await;
        let mut run = runs["runs"][0].take();
        assert_eq!(run["runId"], ran["run"]["runId"]);
        run["summary"].take()
    };
    assert_eq!(summary().await, "The shop window.");
    host.crew.upsert_group(team(true)).unwrap();
    assert_eq!(summary().await, Value::Null);
    host.crew.upsert_group(team(false)).unwrap();
    assert_eq!(summary().await, "The shop window.");

    host.crew.delete_group("gr-said-team").unwrap();
    assert_eq!(summary().await, Value::Null);
    // A later group with its id gets the runs, and none of the words.
    let team = json!({ "group": team(false) });
    ok(env, "crew_group_upsert", Some("said-3"), team).await;
    assert_eq!(summary().await, Value::Null);
}

/// The sentence stands in the member's own chat, so nothing of a group that keeps
/// to itself goes there.
#[tokio::test]
async fn a_sentence_is_for_a_group_of_the_one_who_sets_it_up() {
    let host = host(&["gr-asked", "gr-stranger"]);
    let hire = host.crew.state().member("gr-asked").unwrap().created_at;
    let member = MemberId::parse("gr-asked").unwrap();
    let chat = "gr-asked-chat";
    host.crew
        .set_member_chat(&member, hire, Some(chat))
        .unwrap();
    let agent = crate::acp::AgentId("gr-asked-agent".into());
    let prompts = host.env.acp.install_approval_test_agent(agent, chat);
    for group in [
        group("gr-open", &["gr-asked"], false),
        group("gr-private", &["gr-asked"], true),
        group("gr-others", &["gr-stranger"], false),
    ] {
        host.crew.upsert_group(group).unwrap();
    }
    let env = &host.env;
    let asks = |group: &str| json!({ "memberId": "gr-asked", "text": "Every Monday the plan", "forGroup": group });
    for (group, refusal) in [
        ("gr-nowhere", "not_found"),
        ("gr-others", "VALIDATION_ERROR"),
        ("gr-private", "VALIDATION_ERROR"),
    ] {
        let got = code(env, "crew_routine_ask", Some(group), asks(group)).await;
        assert_eq!(got, refusal, "{group}");
    }
    assert!(prompts.lock().is_empty());
    let asked = ok(env, "crew_routine_ask", Some("gr-open"), asks("gr-open")).await;
    assert_eq!(asked["chatId"], chat);
    let sent = prompts.lock()[0].to_string();
    assert!(
        sent.contains("Shop team") && sent.contains("for_group"),
        "{sent}"
    );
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
