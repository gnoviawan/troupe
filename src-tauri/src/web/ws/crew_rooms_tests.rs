#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The group conversation requests end to end through the command path. Tests
//! share the installed crew, each with its own member and group; the engine
//! and its transcripts are each test's own.

use super::*;
use crate::acp::manager::FakeTurn;
use crate::crew::rooms::model::{NewTurn, Target};
use crate::crew::rooms::store::{Ask, RoomStore, DB_FILE_NAME};
use crate::crew::rooms::{test_install, RoomsSink};
use crate::crew::{CrewStore, MemberId};
use crate::web::ws::tests::{test_env, test_outbound};
use crate::web::ws::OutboundReceiver;

#[path = "crew_rooms_files_tests.rs"]
mod files_tests;
#[path = "crew_rooms_read_tests.rs"]
mod read_tests;
#[path = "crew_rooms_take_back_tests.rs"]
mod take_back_tests;
#[path = "crew_rooms_turn_tests.rs"]
mod turn_tests;
#[path = "crew_works_tests.rs"]
mod works_tests;

struct Host {
    env: HandlerEnv,
    crew: Arc<CrewStore>,
    out: OutboundReceiver,
    _installed: test_install::Installed,
    _dir: tempfile::TempDir,
}

/// A group `<name>-group` led by the member `<name>`, whose chat for it,
/// `<name>-launch`, is live on a test agent that ends its prompts as `turns`
/// says.
fn host_with(name: &str, turns: Vec<FakeTurn>) -> Host {
    let crew = crate::crew::installed_for_test();
    let view = crew
        .upsert_member(crate::crew::test_member(name), None)
        .unwrap();
    let hire = view.state.member(name).unwrap().created_at;
    let chat = format!("{name}-chat");
    crew.set_member_chat(&MemberId::parse(name).unwrap(), hire, Some(&chat))
        .unwrap();
    let group = json!({
        "id": format!("{name}-group"), "name": "Launch", "members": [name], "lead": name
    });
    let group: crate::crew::CrewGroup = serde_json::from_value(group).unwrap();
    crew.upsert_group(group).unwrap();
    let in_group = format!("{name}-launch");
    crew.chat_in_group(name, &format!("{name}-group"), &in_group);

    let dir = tempfile::tempdir().unwrap();
    let sink = RoomsSink::new();
    let relay = Arc::new(WsRelaySink::new());
    let acp = Arc::new(AcpManager::new(vec![relay.clone(), sink.clone()]));
    let agent = crate::acp::AgentId(format!("{name}-agent"));
    acp.install_scripted_agent_with_chats(agent, vec![chat, in_group], turns);
    let engine = RoomsEngine::new(
        RoomStore::open(&dir.path().join(DB_FILE_NAME)).unwrap(),
        Arc::clone(&crew),
        Arc::clone(&acp),
        Arc::clone(&relay),
        sink,
        Box::new(|_| None),
    );
    engine.start_queue(&tokio::runtime::Handle::current());
    let registry = Arc::new(ProjectRegistry::new());
    let (tx, out) = test_outbound();
    let subs = Arc::new(Subscriptions::default());
    Host {
        env: test_env(&acp, &relay, &registry, &tx, &subs),
        crew,
        out,
        _installed: test_install::install(engine),
        _dir: dir,
    }
}

fn host(name: &str) -> Host {
    host_with(name, vec![])
}

/// The same host with an empty command ledger, as after a restart.
fn without_ledger(env: &HandlerEnv) -> HandlerEnv {
    let (tx, _out) = test_outbound();
    let relay = Arc::new(WsRelaySink::new());
    let subs = Arc::new(Subscriptions::default());
    test_env(&env.acp, &relay, &env.registry, &tx, &subs)
}

/// Sends `request` as a client does; `command` is its command id.
async fn send_request(
    env: &HandlerEnv,
    request: &str,
    command: Option<&str>,
    payload: Value,
) -> WsReply {
    let mut wire = json!({ "id": "r", "type": request, "payload": payload });
    if let Some(command) = command {
        wire["command_id"] = json!(command);
    }
    Box::pin(super::super::commands::execute_request(
        serde_json::from_value(wire).unwrap(),
        env,
    ))
    .await
}

async fn ok(env: &HandlerEnv, request: &str, command: Option<&str>, payload: Value) -> Value {
    let reply = send_request(env, request, command, payload).await;
    assert!(reply.ok, "{request}: {reply:?}");
    reply.payload.unwrap()
}

async fn code(env: &HandlerEnv, request: &str, command: Option<&str>, payload: Value) -> String {
    let reply = send_request(env, request, command, payload).await;
    assert!(!reply.ok, "{request} should be refused: {reply:?}");
    reply.err.unwrap().code
}

/// The turn `id` once it ended, as a page shows it.
async fn ended(env: &HandlerEnv, group: &str, id: &Value) -> Value {
    let began = std::time::Instant::now();
    while began.elapsed() < std::time::Duration::from_secs(20) {
        let page = ok(
            env,
            "crew_group_messages",
            None,
            json!({ "groupId": group }),
        )
        .await;
        let entries = page["entries"].as_array().unwrap();
        let turn = entries.iter().find(|entry| &entry["id"] == id).unwrap();
        if !turn["finishedAt"].is_null() {
            return turn.clone();
        }
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }
    panic!("the turn did not end");
}

#[tokio::test]
async fn a_message_is_posted_once_answered_and_paged() {
    let host = host("rm-send");
    let env = &host.env;
    let message = json!({ "groupId": "rm-send-group", "text": "Draft it", "mentions": [] });
    let sent = ok(env, "crew_group_send", Some("send-1"), message.clone()).await;
    let entries = sent["entries"].as_array().unwrap();
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0]["kind"], "message");
    assert_eq!(entries[0]["text"], "Draft it");
    let turn = &entries[1];
    let expected = json!({
        "kind": "turn", "id": turn["id"], "seq": turn["seq"], "rev": turn["rev"],
        "groupId": "rm-send-group", "requestId": entries[0]["id"],
        "memberId": "rm-send", "memberName": "Member rm-send",
        "fromTurnId": null, "fromMemberId": null, "fromMemberName": null,
        "cause": "message", "hop": 0, "hopCap": 0, "title": null, "ask": null,
        "text": null, "truncated": false, "state": "queued", "waiting": null,
        "reason": null, "question": null, "canContinue": false, "retryOf": null,
        "chatId": null, "chatTurnId": null, "fromChatTurnId": null,
        "createdAt": turn["createdAt"], "startedAt": null, "finishedAt": null
    });
    assert_eq!(turn, &expected);

    // The same command again answers the same entries and posts nothing.
    let again = ok(env, "crew_group_send", Some("send-1"), message.clone()).await;
    assert_eq!(again, sent);
    let done = ended(env, "rm-send-group", &turn["id"]).await;
    assert_eq!(done["state"], "done");
    let later = without_ledger(env);
    let again = ok(&later, "crew_group_send", Some("send-1"), message).await;
    assert_eq!(again["entries"], json!([entries[0], done]));
    assert_eq!(done["chatId"], "rm-send-launch");

    let newest = json!({ "groupId": "rm-send-group", "limit": 1 });
    let page = ok(env, "crew_group_messages", None, newest).await;
    assert_eq!(page["entries"][0]["id"], turn["id"]);
    assert_eq!(page["hasMore"], true);
    let before = json!({ "groupId": "rm-send-group", "before": turn["seq"] });
    let page = ok(env, "crew_group_messages", None, before).await;
    assert_eq!(page["entries"], json!([entries[0]]));
    assert_eq!(page["hasMore"], false);
}

/// The app draws the line from the message. There is none over the first one.
#[tokio::test]
async fn a_message_begins_a_new_topic_in_the_group() {
    let host = host("rm-topic");
    let (env, group) = (&host.env, "rm-topic-group");
    let rooms = crate::crew::rooms::installed().unwrap();
    let shown = || crate::crew::rooms::watch::group_value(rooms.store(), group);
    assert_eq!(shown()["takesNewTopic"], true);
    for (command, begins) in [("topic-1", Value::Null), ("topic-2", json!(true))] {
        let message = json!({ "groupId": group, "text": "Go", "mentions": [], "newTopic": true });
        let sent = ok(env, "crew_group_send", Some(command), message.clone()).await;
        assert_eq!(sent["entries"][0]["newTopic"], begins);
        let later = without_ledger(env);
        let again = ok(&later, "crew_group_send", Some(command), message).await;
        assert_eq!(again["entries"][0], sent["entries"][0]);
        ended(env, group, &sent["entries"][1]["id"]).await;
        let page = shown();
        let entries = page["entries"].as_array().unwrap();
        let posted = entries
            .iter()
            .find(|it| it["id"] == sent["entries"][0]["id"]);
        assert_eq!(posted.unwrap()["newTopic"], begins);
    }
}

/// The app sends such words only to a host that says it knows the mark. A mark
/// that this host does not know says as well that they are not the person's.
#[tokio::test]
async fn a_message_keeps_that_an_ai_wrote_it() {
    let host = host("rm-by-ai");
    let (env, group) = (&host.env, "rm-by-ai-group");
    let rooms = crate::crew::rooms::installed().unwrap();
    let shown = || crate::crew::rooms::watch::group_value(rooms.store(), group);
    assert_eq!(shown()["takesWrittenBy"], true);
    for (command, mark, kept) in [
        ("by-1", json!("ai"), json!("ai")),
        ("by-2", json!("another"), json!("ai")),
        ("by-3", Value::Null, Value::Null),
    ] {
        let message = json!({ "groupId": group, "text": "Go", "mentions": [], "writtenBy": mark });
        let sent = ok(env, "crew_group_send", Some(command), message).await;
        assert_eq!(sent["entries"][0]["writtenBy"], kept, "{command}");
        ended(env, group, &sent["entries"][1]["id"]).await;
        let page = shown();
        let entries = page["entries"].as_array().unwrap();
        let posted = entries
            .iter()
            .find(|it| it["id"] == sent["entries"][0]["id"]);
        assert_eq!(posted.unwrap()["writtenBy"], kept, "{command}");
    }
}

/// Escaping makes the reply larger than what the command ledger keeps.
#[tokio::test]
async fn a_large_message_sent_again_answers_its_entries() {
    let host = host("rm-large");
    let env = &host.env;
    let text = "\\".repeat(crate::crew::rooms::model::MAX_MESSAGE_BYTES);
    let message = json!({ "groupId": "rm-large-group", "text": text, "mentions": [] });
    let sent = ok(env, "crew_group_send", Some("large-1"), message.clone()).await;
    let done = ended(env, "rm-large-group", &sent["entries"][1]["id"]).await;
    let again = ok(env, "crew_group_send", Some("large-1"), message).await;
    assert_eq!(again["entries"], json!([sent["entries"][0], done]));
}

#[tokio::test]
async fn a_stopped_turn_is_tried_again() {
    let (_never, release) = tokio::sync::oneshot::channel();
    let (entered, runs) = tokio::sync::oneshot::channel();
    let host = host_with("rm-stop", vec![FakeTurn::Hold { release, entered }]);
    let env = &host.env;
    let message = json!({ "groupId": "rm-stop-group", "text": "Go", "mentions": ["rm-stop"] });
    let sent = ok(env, "crew_group_send", Some("stop-1"), message).await;
    let (message, turn) = (&sent["entries"][0]["id"], &sent["entries"][1]["id"]);
    runs.await.unwrap();

    let stopped = ok(env, "crew_turn_stop", None, json!({ "requestId": message })).await;
    assert_eq!(stopped, json!({ "stopped": 1 }));
    let stopped = ok(env, "crew_turn_stop", None, json!({ "turnId": turn })).await;
    assert_eq!(stopped, json!({ "stopped": 0 }));
    let retry = json!({ "turnId": turn });
    let again = ok(env, "crew_turn_retry", Some("retry-1"), retry.clone()).await;
    assert_eq!(again["turn"]["kind"], "turn");
    assert_eq!(&again["turn"]["retryOf"], turn);
    let done = ended(env, "rm-stop-group", &again["turn"]["id"]).await;
    assert_eq!(done["state"], "done");
    let later = without_ledger(env);
    let again = ok(&later, "crew_turn_retry", Some("retry-1"), retry).await;
    assert_eq!(again["turn"], done);
    let done = json!({ "turnId": done["id"] });
    assert_eq!(
        code(env, "crew_turn_retry", Some("retry-2"), done).await,
        "CREW_TURN_STATE"
    );
}

#[tokio::test]
async fn hand_offs_are_listed_and_a_reached_limit_is_lifted_once() {
    let host = host("rm-limit");
    let env = &host.env;
    let rooms = crate::crew::rooms::installed().unwrap();
    let store = rooms.store();
    let member = host.crew.state().member("rm-limit").cloned().unwrap();
    let target = || Target {
        member_id: member.id.clone(),
        name: member.name.clone(),
        hire: i64::try_from(member.created_at).unwrap(),
    };
    let first = NewTurn::on_message("rm-limit-group", "a-message", target());
    let first = store.queue(&first, 1).unwrap();
    let ask = |to| Ask {
        target: to,
        title: "Check",
        message: "Please check",
        chat_turn: "crew-1",
        barred: None,
    };
    let refused = store.hand_off(&first, ask(target()), 0, 2).unwrap();
    let cap = store.queue_cap(&first, Some(target()), 3).unwrap().unwrap();

    let all = ok(env, "crew_handoffs", None, json!({})).await;
    let turns = all["turns"].as_array().unwrap();
    assert_eq!(turns.len(), 2);
    assert_eq!(turns[0]["id"], cap.id);
    assert_eq!(turns[0]["cause"], "cap");
    assert_eq!(turns[0]["canContinue"], true);
    assert_eq!(turns[1]["id"], refused.turn.unwrap().id);
    assert_eq!(turns[1]["kind"], "turn");
    assert_eq!(turns[1]["state"], "refused");
    assert_eq!(turns[1]["reason"], "hop_cap");
    let earlier = json!({ "memberId": "rm-limit", "before": 3, "limit": 1 });
    let earlier = ok(env, "crew_handoffs", None, earlier).await;
    assert_eq!(earlier["turns"], json!([turns[1]]));
    let nobody = ok(env, "crew_handoffs", None, json!({ "memberId": "x" })).await;
    assert_eq!(nobody, json!({ "turns": [] }));

    let go_on = json!({ "turnId": cap.id });
    let more = ok(env, "crew_turn_continue", Some("go-1"), go_on.clone()).await;
    let more = &more["turn"];
    assert_eq!(more["kind"], "turn");
    assert_eq!(more["cause"], "continue");
    assert_eq!(more["fromTurnId"], cap.id);
    let later = without_ledger(env);
    let again = ok(&later, "crew_turn_continue", Some("go-1"), go_on.clone()).await;
    assert_eq!(again["turn"]["id"], more["id"]);
    let stored = stored_reply("crew_turn_continue", &go_on, "go-1").unwrap();
    assert_eq!(
        stored["turn"]["id"], more["id"],
        "without the ledger's reply"
    );
    assert_eq!(
        code(env, "crew_turn_continue", Some("go-2"), go_on).await,
        "CREW_TURN_STATE"
    );
}

#[tokio::test]
async fn malformed_and_unknown_requests_are_refused() {
    let host = host("rm-bad");
    let env = &host.env;
    let group = "rm-bad-group";
    for (request, payload) in [
        ("crew_group_messages", json!({})),
        (
            "crew_group_messages",
            json!({ "groupId": group, "limit": 0 }),
        ),
        (
            "crew_group_messages",
            json!({ "groupId": group, "limit": 101 }),
        ),
        ("crew_group_mark_read", json!({ "groupId": group })),
        (
            "crew_group_mark_read",
            json!({ "groupId": group, "rev": 1, "extra": 1 }),
        ),
        ("crew_talk_seen", json!({ "groupId": group })),
        ("crew_talk_seen", json!({ "rev": 1 })),
        (
            "crew_talk_seen",
            json!({ "groupId": group, "memberId": "ana", "rev": 1 }),
        ),
        ("crew_message_take_back", json!({ "groupId": group })),
        (
            "crew_message_take_back",
            json!({ "groupId": group, "messageId": "a", "extra": 1 }),
        ),
        ("crew_turn_stop", json!({})),
        ("crew_turn_stop", json!({ "turnId": "a", "requestId": "b" })),
        ("crew_turn_stop", json!({ "turnId": "a", "extra": 1 })),
        ("crew_handoffs", json!({ "limit": 0 })),
        ("crew_handoffs", json!({ "limit": 101 })),
        ("crew_handoffs", json!({ "groupId": group })),
    ] {
        assert_eq!(
            code(env, request, None, payload.clone()).await,
            "VALIDATION_ERROR",
            "{request} {payload}"
        );
    }
    let no_mentions = json!({ "groupId": group, "text": "Hi" });
    assert_eq!(
        code(env, "crew_group_send", Some("bad-1"), no_mentions).await,
        "VALIDATION_ERROR"
    );
    for (request, command, payload) in [
        ("crew_group_messages", None, json!({ "groupId": "rm-none" })),
        (
            "crew_group_mark_read",
            None,
            json!({ "groupId": "rm-none", "rev": 1 }),
        ),
        (
            "crew_message_take_back",
            None,
            json!({ "groupId": group, "messageId": "none" }),
        ),
        ("crew_turn_stop", None, json!({ "turnId": "none" })),
        ("crew_turn_stop", None, json!({ "requestId": "none" })),
        (
            "crew_turn_retry",
            Some("bad-2"),
            json!({ "turnId": "none" }),
        ),
        (
            "crew_turn_continue",
            Some("bad-4"),
            json!({ "turnId": "none" }),
        ),
        (
            "crew_group_send",
            Some("bad-3"),
            json!({ "groupId": "rm-none", "text": "Hi", "mentions": [] }),
        ),
        (
            "watch",
            None,
            json!({ "watch": "crew", "scope": "group:rm-none" }),
        ),
    ] {
        assert_eq!(
            code(env, request, command, payload).await,
            "not_found",
            "{request}"
        );
    }
    for request in ["crew_group_send", "crew_turn_retry", "crew_turn_continue"] {
        assert_eq!(
            code(env, request, None, json!({})).await,
            "invalid_command_id"
        );
    }
}

#[tokio::test]
async fn a_watch_starts_with_the_newest_entries_and_ends_with_the_group() {
    let mut host = host("rm-watch");
    let env = &host.env;
    let group = "rm-watch-group";
    let message = json!({ "groupId": group, "text": "Go", "mentions": [] });
    let sent = ok(env, "crew_group_send", Some("watch-1"), message).await;
    ended(env, group, &sent["entries"][1]["id"]).await;

    let scope = format!("group:{group}");
    ok(
        env,
        "watch",
        None,
        json!({ "watch": "crew", "scope": scope }),
    )
    .await;
    ok(
        env,
        "watch",
        None,
        json!({ "watch": "crew", "scope": "groups" }),
    )
    .await;
    let mut state = || -> Value {
        loop {
            if let Outbound::Watch(frame) = host.out.try_recv().unwrap() {
                if let Some(state) = frame.state_value() {
                    return state.clone();
                }
            }
        }
    };
    let of_group = state();
    assert_eq!(of_group["groupId"], group);
    assert_eq!(of_group["entries"].as_array().unwrap().len(), 2);
    assert_eq!(of_group["hasMore"], false);
    let of_all = state();
    let ours = of_all["groups"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["groupId"] == group)
        .unwrap();
    assert_eq!(ours["running"], 0);
    assert_eq!(ours["last"], json!({ "memberId": null, "line": "Go" }));
    assert_eq!(of_all["handoffsRev"], 0);

    host.crew.delete_group(group).unwrap();
    let gone = code(
        &host.env,
        "crew_group_messages",
        None,
        json!({ "groupId": group }),
    );
    assert_eq!(gone.await, "not_found");
    let mut last = None;
    while let Ok(frame) = host.out.try_recv() {
        if let Outbound::Watch(frame) = frame {
            let delta = frame.delta_value().cloned();
            last = delta.filter(|delta| delta["groupId"] == group).or(last);
        }
    }
    assert_eq!(last.unwrap()["deleted"], true);
}

#[tokio::test]
async fn without_the_transcripts_groups_are_unavailable() {
    let Host {
        env, _installed, ..
    } = host("rm-off");
    drop(_installed);
    let page = json!({ "groupId": "rm-off-group" });
    assert_eq!(
        code(&env, "crew_group_messages", None, page).await,
        "CREW_ROOMS_UNAVAILABLE"
    );
    for scope in ["groups", "group:rm-off-group"] {
        let watch = json!({ "watch": "crew", "scope": scope });
        assert_eq!(
            code(&env, "watch", None, watch).await,
            "CREW_ROOMS_UNAVAILABLE"
        );
    }
}
