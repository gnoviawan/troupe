#![allow(clippy::unwrap_used, clippy::expect_used)]
//! `list_persisted_sessions` answers a crew member's home chat as a crew chat
//! with no project, as the `chat_history` watch does. The chat opened by id
//! stays a quick chat and says that it is a crew chat. What a member works in for
//! a group is in no list, and nobody writes in it or deletes it from here.

use std::sync::Arc;

use super::tests::{route, test_env, test_outbound};
use super::*;
use crate::acp::session_persistence::UNASSIGNED_PROJECT_ID;
use crate::crew::listing::listing_tests::sessions_with_member_chat;
use crate::web::project_registry::ProjectRegistry;

#[tokio::test]
async fn the_list_and_the_opened_chat_say_a_members_chat_is_a_crew_chat() {
    let dir = tempfile::tempdir().unwrap();
    let sessions = sessions_with_member_chat(dir.path(), "ws-list-ana", "chat-ws-list-ana").await;
    let relay = Arc::new(WsRelaySink::with_persistence(8, sessions));
    let (tx, _rx) = test_outbound();
    let env = HandlerEnv {
        history_mode: HistoryMode::Server,
        ..test_env(
            &Arc::new(AcpManager::new(vec![])),
            &relay,
            &Arc::new(ProjectRegistry::new()),
            &tx,
            &Arc::new(Subscriptions::default()),
        )
    };

    let ask = async |request: &str| {
        let payload = json!({ "sessionId": "chat-ws-list-ana" });
        let frame = json!({ "id": "r1", "type": request, "payload": payload });
        let reply = route(&frame.to_string(), &env).await;
        reply.payload.expect(request)
    };
    let rows = ask("list_persisted_sessions").await;
    assert_eq!(rows.as_array().map(Vec::len), Some(1));
    assert_eq!(rows[0]["sessionId"], "chat-ws-list-ana");
    assert_eq!(rows[0]["kind"], "crew");
    assert_eq!(rows[0].get("projectId"), None);

    for request in ["get_session_payload", "get_session_payload_tail"] {
        let opened = &ask(request).await["metadata"];
        assert_eq!(opened["kind"], "quick", "{request}");
        assert_eq!(opened["crew"], true, "{request}");
    }
    crate::crew::installed_for_test()
        .let_go("ws-list-ana")
        .unwrap();
    let opened = &ask("get_session_payload").await["metadata"];
    assert_eq!(opened["kind"], "quick");
    assert_eq!(opened.get("crew"), None);
}

#[tokio::test]
async fn a_members_chat_for_a_group_opens_and_nobody_writes_in_it_or_deletes_it() {
    let dir = tempfile::tempdir().unwrap();
    let (own, chat) = ("chat-ws-keeps-own", "chat-ws-keeps-shop");
    let sessions = sessions_with_member_chat(dir.path(), "ws-keeps-raka", own).await;
    let home = std::fs::canonicalize(dir.path()).unwrap();
    let registration = crate::acp::SessionRegistration {
        session_id: chat.to_string(),
        project_id: Some(UNASSIGNED_PROJECT_ID.to_string()),
        cwd: home.clone(),
        ..Default::default()
    };
    // As the host stores every chat of a member.
    sessions
        .register_home_session(registration, home)
        .await
        .unwrap();
    crate::crew::place::test_place_chat("ws-keeps-raka", chat);
    let relay = Arc::new(WsRelaySink::with_persistence(8, sessions.clone()));
    let (tx, _rx) = test_outbound();
    let env = HandlerEnv {
        history_mode: HistoryMode::Server,
        ..test_env(
            &Arc::new(AcpManager::new(vec![])),
            &relay,
            &Arc::new(ProjectRegistry::new()),
            &tx,
            &Arc::new(Subscriptions::default()),
        )
    };
    let ask = async |request: &str, payload: Value| {
        let frame = json!({ "id": "r1", "type": request, "payload": payload });
        route(&frame.to_string(), &env).await
    };

    let opened = ask("get_session_payload", json!({ "sessionId": chat })).await;
    let opened = opened.payload.unwrap();
    assert_eq!(opened["metadata"]["crew"], true);
    let rows = ask("list_persisted_sessions", json!({})).await.payload;
    let rows = rows.unwrap();
    assert_eq!(rows.as_array().map(Vec::len), Some(1));
    assert_eq!(rows[0]["sessionId"], own);

    // The host alone writes there, so what is said has a turn in the group.
    let prompt = json!({ "agentId": "any", "sessionId": chat, "text": "Hi" });
    let prompt = accept_send_prompt("r1".into(), &prompt, &env.acp, &relay).await;
    let refused = prompt.err().unwrap().err.unwrap();
    assert_eq!(refused.code, "not_the_personal_chat");
    let switch = json!({
        "sessionId": chat, "fromConfigId": "claude", "toConfigId": "codex",
        "newSessionId": "chat-ws-keeps-new", "summaryText": "Orders"
    });
    let refused = ask("record_agent_switch", switch).await;
    assert_eq!(refused.err.unwrap().code, "not_the_personal_chat");

    // A copy would be a chat in the member's home that is no member's, where
    // nothing asks first.
    for chat in [own, chat] {
        let frame = json!({
            "id": "r1", "type": "fork_session", "command_id": format!("fork-{chat}"),
            "payload": { "sessionId": chat }
        });
        let refused = route(&frame.to_string(), &env).await.err.unwrap();
        assert_eq!(refused.code, "unsupported");
        assert_eq!(refused.message, "A crew member's chat cannot be forked.");
    }
    assert_eq!(sessions.last_seq(chat).unwrap(), 0, "nothing was written");

    for only_if_empty in [true, false] {
        let delete = json!({ "sessionId": chat, "onlyIfEmpty": only_if_empty });
        let refused = ask("delete_session", delete).await;
        assert_eq!(refused.err.unwrap().code, "not_the_personal_chat");
        assert!(sessions.metadata(chat).is_ok());
    }
    // Clients ask for the agent's own copy first.
    let delete = json!({ "agentId": "any", "sessionId": chat });
    let refused = ask("delete_agent_session", delete).await;
    assert_eq!(refused.err.unwrap().code, "not_the_personal_chat");
}
