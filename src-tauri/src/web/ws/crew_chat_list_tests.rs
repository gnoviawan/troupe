#![allow(clippy::unwrap_used, clippy::expect_used)]
//! `list_persisted_sessions` answers a crew member's home chat as a crew chat
//! with no project, as the `chat_history` watch does. The chat opened by id
//! stays a quick chat and says that it is a crew chat.

use std::sync::Arc;

use super::tests::{route, test_env, test_outbound};
use super::*;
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
