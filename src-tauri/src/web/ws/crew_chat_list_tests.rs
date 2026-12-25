#![allow(clippy::unwrap_used, clippy::expect_used)]
//! `list_persisted_sessions` answers a crew member's home chat as a crew chat
//! with no project, as the `chat_history` watch does.

use std::sync::Arc;

use super::tests::{route, test_env, test_outbound};
use super::*;
use crate::crew::listing::listing_tests::sessions_with_member_chat;
use crate::web::project_registry::ProjectRegistry;

#[tokio::test]
async fn list_persisted_sessions_says_a_members_chat_is_a_crew_chat() {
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

    let frame = json!({ "id": "r1", "type": "list_persisted_sessions", "payload": {} });
    let reply = route(&frame.to_string(), &env).await;

    let rows = reply.payload.expect("the chat list");
    assert_eq!(rows.as_array().map(Vec::len), Some(1));
    assert_eq!(rows[0]["sessionId"], "chat-ws-list-ana");
    assert_eq!(rows[0]["kind"], "crew");
    assert_eq!(rows[0].get("projectId"), None);
}
