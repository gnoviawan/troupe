#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Crew request payloads are checked before the store is reached. The store
//! itself is covered by `crate::crew::store_tests`.

use super::*;

fn code(reply: &WsReply) -> String {
    reply
        .err
        .as_ref()
        .map(|e| e.code.clone())
        .unwrap_or_default()
}

#[tokio::test]
async fn a_malformed_payload_is_a_validation_error() {
    let acp = Arc::new(AcpManager::new(vec![]));
    let cases = [
        handle_crew_member_upsert("c1".into(), &json!({ "member": { "id": "ana" } }), &acp, None).await,
        handle_crew_member_upsert("c2".into(), &json!({ "member": null, "extra": 1 }), &acp, None).await,
        handle_crew_member_let_go("c3".into(), &json!({ "id": "ana" })),
        handle_crew_group_upsert("c4".into(), &json!({}), None),
        handle_crew_group_delete("c5".into(), &json!({ "groupId": 7 })),
        handle_crew_set_paused("c6".into(), &json!({ "pausedUntil": "soon" })),
    ];
    for reply in cases {
        assert!(!reply.ok, "{}", reply.id);
        assert_eq!(code(&reply), "VALIDATION_ERROR", "{}", reply.id);
    }
}

#[test]
fn the_payloads_parse_with_only_their_required_fields() {
    let upsert: MemberUpsertPayload = serde_json::from_value(json!({
        "member": { "id": "ana", "name": "Ana", "brain": { "agentId": "claude-acp" } }
    }))
    .unwrap();
    assert_eq!(upsert.role, None);
    assert_eq!(upsert.member.member.brain.agent_id, "claude-acp");
    let group: GroupUpsertPayload = serde_json::from_value(json!({
        "group": { "id": "desk", "name": "Desk" }
    }))
    .unwrap();
    assert_eq!(group.group.group.hop_cap, crate::crew::model::DEFAULT_HOP_CAP);
    let resume: SetPausedPayload = serde_json::from_value(json!({ "pausedUntil": null })).unwrap();
    assert_eq!(resume.paused_until, None);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn upsert_changes_the_member_chats_saved_apps() {
    use crate::acp::claude_limit::real_loop_tests::Host;
    let Some(host) = Host::start(&[("default", 10.0)], "default").await else {
        return;
    };
    let store = crate::crew::installed_for_test();
    let mut member = crate::crew::test_member("ws-apps-memory-test");
    store.upsert_member(member.clone(), None).unwrap();
    let config = host.mock_agent_config(&[("MOCK_SESSION_IDS", "unique")]);
    let resolve = move |_: &str| Some(config.clone());
    let chat = crate::crew::chat::open_member_chat(&host.acp, &store, &member.id, &resolve).await.unwrap();
    member.mcp_servers = vec!["registry-id-only".into()];
    let reply = handle_crew_member_upsert("apps-update".into(), &json!({"member": member}), &host.acp, None).await;
    assert!(reply.ok);
    assert_eq!(host.acp.chat_mcp_server_ids(&chat).unwrap(), Some(vec!["registry-id-only".into()]));
    host.acp.delete_persisted_session(&host.persistence, &chat).await.unwrap();
    member.mcp_servers = vec!["updated-without-history".into()];
    let reply = handle_crew_member_upsert("missing-history".into(), &json!({"member": member}), &host.acp, None).await;
    assert!(reply.ok, "a missing chat record does not undo a member upsert");
    assert_eq!(store.state().member(&member.id).unwrap().mcp_servers, member.mcp_servers);
    for agent in host.acp.list_agents() {
        let _ = host.acp.kill(&agent).await;
    }
}

#[tokio::test]
async fn memory_commands_round_trip_and_refuse_unknown_notes() {
    let store = crate::crew::installed_for_test();
    store.upsert_member(crate::crew::test_member("ws-memory-roundtrip"), None).unwrap();
    let reply = handle_crew_member_memory("add".into(), "crew_member_memory_add", &json!({"memberId": "ws-memory-roundtrip", "text": "  Hello  "})).await;
    assert!(reply.ok);
    let payload = reply.payload.unwrap();
    assert_eq!(payload["file"], "MEMORY.md");
    assert_eq!(payload["notes"][0]["text"], "Hello");
    let note_id = payload["notes"][0]["id"].as_str().unwrap();
    let removed = handle_crew_member_memory("remove".into(), "crew_member_memory_remove", &json!({"memberId": "ws-memory-roundtrip", "noteId": note_id})).await;
    assert!(removed.ok);
    assert_eq!(removed.payload.unwrap()["notes"], json!([]));
    let unknown = handle_crew_member_memory("unknown".into(), "crew_member_memory_remove", &json!({"memberId": "ws-memory-roundtrip", "noteId": note_id})).await;
    assert_eq!(code(&unknown), "VALIDATION_ERROR");
}

#[tokio::test]
async fn a_change_of_the_notes_is_taken_back_and_put_in_place_over_the_socket() {
    let store = crate::crew::installed_for_test();
    store
        .upsert_member(crate::crew::test_member("ws-remembered"), None)
        .unwrap();
    let ask = |request: &'static str, payload: Value| async move {
        handle_crew_member_memory("m".into(), request, &payload).await
    };
    let added = ask(
        "crew_member_memory_add",
        json!({"memberId": "ws-remembered", "text": "Hello"}),
    )
    .await;
    let note = added.payload.unwrap()["notes"][0].clone();
    assert_eq!(note["from"]["by"], "user");
    let removed = ask(
        "crew_member_memory_remove",
        json!({"memberId": "ws-remembered", "noteId": note["id"]}),
    )
    .await;
    let change = removed.payload.unwrap()["changeId"].clone();
    let set = |undone: bool| {
        let payload = json!({"changeId": change, "undone": undone});
        async move { handle_crew_remembered_set("set".into(), &payload).await }
    };
    let back = set(true).await;
    assert_eq!(back.payload.unwrap()["undone"], true);
    let read = ask("crew_member_memory", json!({"memberId": "ws-remembered"})).await;
    assert_eq!(
        read.payload.unwrap()["notes"],
        json!([note]),
        "with its id and date"
    );
    // It was changed since.
    let file = store
        .homes()
        .home_dir(&crate::crew::MemberId::parse("ws-remembered").unwrap())
        .join("MEMORY.md");
    std::fs::write(file, "- Other\n").unwrap();
    assert_eq!(code(&set(false).await), "CREW_NOTE_CHANGED");
    let bad = handle_crew_remembered_set("bad".into(), &json!({"undone": true})).await;
    assert_eq!(code(&bad), "VALIDATION_ERROR");
}

#[tokio::test]
async fn a_note_of_a_private_group_is_made_to_count_everywhere_over_the_socket() {
    let store = crate::crew::installed_for_test();
    let member = "ws-private-note";
    store.upsert_member(crate::crew::test_member(member), None).unwrap();
    let group = json!({
        "id": "ws-board", "name": "Board", "members": [member], "keepsToItself": true,
    });
    let group: crate::crew::CrewGroup = serde_json::from_value(group).unwrap();
    store.upsert_group(group).unwrap();
    store.chat_in_group(member, "ws-board", "ws-board-chat");
    let admitted = crate::crew::turns::AdmittedTurn {
        chat: "ws-board-chat".into(),
        member: crate::crew::MemberId::parse(member).unwrap(),
        hire: store.state().member(member).unwrap().created_at,
    };
    let home = store.homes().home_dir(&admitted.member);
    let turn = store.remembers(admitted, None, None).await.unwrap();
    std::fs::write(home.join("MEMORY.md"), "- Closes in May\n").unwrap();
    turn.end().await;

    let ask = |request: &'static str, payload: Value| async move {
        handle_crew_member_memory("m".into(), request, &payload).await
    };
    let read = ask("crew_member_memory", json!({"memberId": member})).await;
    let note = read.payload.unwrap()["notes"][0].clone();
    assert_eq!(note["onlyIn"], json!(["ws-board"]));
    let everywhere = "crew_member_memory_everywhere";
    let payload = |text: &str| json!({"memberId": member, "noteId": note["id"], "text": text});
    let other = ask(everywhere, payload("- Closes in June")).await;
    assert_eq!(code(&other), "CREW_NOTE_CHANGED", "not the words that were pressed");
    let untold = ask(everywhere, json!({"memberId": member, "noteId": note["id"]})).await;
    assert_eq!(code(&untold), "VALIDATION_ERROR");
    let done = ask(everywhere, payload("- Closes in May")).await.payload.unwrap();
    assert_eq!(done["notes"][0]["text"], "- Closes in May");
    assert!(done["notes"][0].get("onlyIn").is_none());
}

/// The press of another device was first, so this one only gets the chat.
#[tokio::test]
async fn a_new_topic_that_began_already_answers_its_chat() {
    let store = crate::crew::installed_for_test();
    let member = crate::crew::test_member("ws-topic");
    store.upsert_member(member.clone(), None).unwrap();
    let hire = store.state().member(&member.id).unwrap().created_at;
    let id = crate::crew::MemberId::parse(&member.id).unwrap();
    store.set_member_chat(&id, hire, Some("ws-topic-before")).unwrap();
    let began = store.state().member(&member.id).cloned().unwrap();
    let topic = crate::crew::another_ai::GoOn {
        agent: "claude-acp",
        instead_of: "ws-topic-before",
        may_approve: false,
        new_topic: true,
    };
    store.goes_on_in(&began, &topic, "ws-topic-now", true).unwrap();
    let acp = Arc::new(AcpManager::new(vec![]));
    let ask = |go_on: Value| {
        let acp = Arc::clone(&acp);
        async move {
            let payload = json!({ "memberId": "ws-topic", "goOn": go_on });
            handle_crew_member_open_chat("t".into(), &payload, &acp, None).await
        }
    };
    let begins =
        json!({ "agentId": "claude-acp", "insteadOf": "ws-topic-before", "newTopic": true });
    let answer = ask(begins).await.payload.unwrap();
    let now = json!({
        "memberId": "ws-topic", "chatId": "ws-topic-now", "changed": false, "stopped": false,
    });
    assert_eq!(answer, now);
    let misspelt = json!({ "agentId": "claude-acp", "insteadOf": "x", "newTopics": true });
    assert_eq!(code(&ask(misspelt).await), "VALIDATION_ERROR");
}

#[tokio::test]
async fn upsert_succeeds_when_the_member_chat_has_no_history() {
    let store = crate::crew::installed_for_test();
    let member = crate::crew::test_member("ws-apps-no-history");
    store.upsert_member(member.clone(), None).unwrap();
    let hire = store.state().member(&member.id).unwrap().created_at;
    store.set_member_chat(&crate::crew::MemberId::parse(&member.id).unwrap(), hire, Some("missing-history")).unwrap();
    let acp = Arc::new(AcpManager::new(vec![]));
    let mut member = member;
    member.mcp_servers = vec!["registry-id-only".into()];
    let reply = handle_crew_member_upsert("no-history".into(), &json!({"member": member}), &acp, None).await;
    assert!(reply.ok, "a committed upsert still returns its view");
    assert_eq!(store.state().member(&member.id).unwrap().mcp_servers, member.mcp_servers);
}

#[test]
fn a_stale_group_edit_answers_the_revision_the_group_is_at() {
    crate::crew::installed_for_test();
    let upsert = |name: &str, base: Value| {
        // A client that sends back all it read sends the revision too.
        let group = json!({ "id": "ws-revision", "name": name, "revision": 7 });
        let payload = json!({ "group": group, "baseRevision": base });
        handle_crew_group_upsert("g".into(), &payload, None)
    };
    let revision = |reply: WsReply| {
        let view = reply.payload.unwrap();
        let groups = view["groups"].as_array().unwrap();
        let group = groups.iter().find(|group| group["id"] == "ws-revision");
        group.unwrap()["revision"].clone()
    };
    let read = revision(upsert("New", Value::Null));
    assert_ne!(read, 7, "the host sets it");
    let current = revision(upsert("Edited", read.clone()));

    let stale = upsert("Late", read);
    assert_eq!(code(&stale), "REVISION_CONFLICT");
    let details = stale.err.unwrap().details.unwrap();
    assert_eq!(details, json!({ "currentRevision": current }));

    let gone = json!({ "group": { "id": "ws-gone", "name": "Gone" }, "baseRevision": 1 });
    let gone = handle_crew_group_upsert("g".into(), &gone, None);
    assert_eq!(code(&gone), "not_found");
}

/// A model and an option picked over the socket are the chat's own: a change of
/// the member from before them does not take them away at the next turn.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_pick_over_the_socket_is_kept_from_the_change_before_it() {
    use crate::acp::claude_limit::real_loop_tests::Host;
    use crate::web::prompt_turn::{run_prompt_turn, PromptTurnRequest, TurnOrigin};
    let Some(host) = Host::start(&[("default", 10.0)], "default").await else {
        return;
    };
    let store = crate::crew::installed_for_test();
    let mut member = crate::crew::test_member("ws-picks");
    store.upsert_member(member.clone(), None).unwrap();
    let config = host.mock_agent_config(&[
        ("MOCK_SESSION_IDS", "unique"),
        ("MOCK_MODES", "default;default,acceptEdits"),
        ("MOCK_MODEL", "small;small,big,huge"),
        ("MOCK_EFFORT", "low;low,medium,high"),
    ]);
    let resolve = move |_: &str| Some(config.clone());
    let chat = crate::crew::chat::open_member_chat(&host.acp, &store, &member.id, &resolve);
    let chat = SessionId(chat.await.unwrap());
    let agent = host.acp.launch_recipe(&chat).unwrap().agent_id;

    member.brain.model = Some("big".into());
    member.brain.config_options.insert("effort".into(), "medium".into());
    let change = json!({ "member": member });
    let reply = handle_crew_member_upsert("change".into(), &change, &host.acp, None).await;
    assert!(reply.ok);
    let model = json!({ "agentId": agent, "sessionId": chat, "modelId": "huge" });
    assert!(handle_set_model("model".into(), &model, &host.acp).await.ok);
    let effort = json!({ "agentId": agent, "sessionId": chat, "configId": "effort", "valueId": "high" });
    assert!(handle_set_config_option("effort".into(), &effort, &host.acp).await.ok);

    let text = serde_json::from_value(json!([{ "type": "text", "text": "mode" }]));
    let content: Vec<agent_client_protocol::v1::schema::ContentBlock> = text.unwrap();
    let request = PromptTurnRequest {
        agent_id: agent.clone(),
        session_id: chat.clone(),
        content: content.clone(),
        record_content: content,
        turn_id: Some("client-turn-ws-picks".into()),
        origin: TurnOrigin::User,
    };
    run_prompt_turn(&host.acp, &host.relay, request).await.unwrap();
    let now = host.acp.reported_controls(&agent, chat).await.unwrap().unwrap();
    let options = now.options.unwrap();
    let options = options.as_array().unwrap().iter();
    let values: Vec<&str> = options.map(|option| option["currentValue"].as_str().unwrap()).collect();
    assert_eq!(values, ["high", "huge"]);
    for agent in host.acp.list_agents() {
        let _ = host.acp.kill(&agent).await;
    }
}
