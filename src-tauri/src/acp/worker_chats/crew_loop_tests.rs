#![allow(clippy::unwrap_used, clippy::expect_used)]
//! `send_to_chat` only reaches chats the caller started, so a crew member's
//! home chat, which no chat started, is refused at the real entry point
//! before any turn: hand-offs to a member do not go through worker chats.
//! And a member's chat starts no worker chat, so no work of a member, or of a
//! group it works for, goes on in a chat that runs in a mode of its own.

use super::real_loop_tests::{kill_all, request, start_host, UNIQUE_IDS};
use super::WorkerChatError;
use crate::acp::config::SessionId;
use crate::crew::chat::open_member_chat;
use crate::crew::{test_member, CrewStore};

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn send_to_chat_never_reaches_a_crew_members_home_chat() {
    let Some((host, chats)) =
        start_host(&[("default", 90.0), ("Work", 50.0), ("Spare", 10.0)]).await
    else {
        return;
    };
    let caller = host.open_chat_with(&UNIQUE_IDS).await.session_id;
    let dir = tempfile::tempdir().unwrap();
    let store = CrewStore::open(dir.path());
    store
        .upsert_member(test_member("ana"), Some("Answer email.".to_string()))
        .unwrap();
    let config = host.mock_agent_config(&UNIQUE_IDS);
    let resolve = move |agent: &str| (agent == "claude-acp").then(|| config.clone());
    let member_chat = open_member_chat(&host.acp, &store, "ana", &resolve)
        .await
        .expect("the member chat opens");

    let refused = chats
        .send(
            caller,
            SessionId(member_chat.clone()),
            "Troupe: a hand-off".to_string(),
        )
        .await;
    assert_eq!(
        refused,
        Err(WorkerChatError::NotYourChat(member_chat.clone()))
    );
    let records = host
        .persistence
        .replay_after(&member_chat, 0)
        .unwrap_or_default();
    assert!(
        records.iter().all(|record| record.type_ != "user_prompt"),
        "no turn reached the member chat"
    );
    kill_all(&host).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_crew_members_home_chat_starts_no_worker_chat() {
    let Some((host, chats)) =
        start_host(&[("default", 90.0), ("Work", 50.0), ("Spare", 10.0)]).await
    else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let store = CrewStore::open(dir.path());
    store.upsert_member(test_member("ana"), None).unwrap();
    let config = host.mock_agent_config(&UNIQUE_IDS);
    let resolve = move |agent: &str| (agent == "claude-acp").then(|| config.clone());
    let member_chat = open_member_chat(&host.acp, &store, "ana", &resolve)
        .await
        .expect("the member chat opens");
    let known = host.persistence.list_sessions().len();

    let refused = chats
        .start(request(&SessionId(member_chat), "do the work"))
        .await;
    assert_eq!(refused.unwrap_err(), WorkerChatError::QuickChat);
    assert_eq!(host.persistence.list_sessions().len(), known);
    kill_all(&host).await;
}
