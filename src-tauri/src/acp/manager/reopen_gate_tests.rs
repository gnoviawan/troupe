use std::sync::Arc;
use std::time::Duration;

use crate::acp::config::{AgentId, SessionId};
use crate::acp::AcpManager;

use super::super::{AcpCommand, AgentEntry};

fn agent(id: &str) -> AgentId {
    AgentId(id.to_string())
}

fn chat() -> SessionId {
    SessionId("s1".to_string())
}

const SETTLE: Duration = Duration::from_millis(200);

#[tokio::test]
async fn a_client_reopen_of_a_chat_waits_for_the_hosts_move_of_it() {
    let manager = Arc::new(AcpManager::new(vec![]));
    let client = AgentId("client".to_string());
    let _sent = manager.install_test_agent_with_resume(client.clone(), Default::default());
    let moving = manager
        .begin_host_move(&SessionId("s1".to_string()))
        .await;

    let reopen = tokio::spawn({
        let manager = Arc::clone(&manager);
        async move {
            manager
                .resume_session(
                    &client,
                    SessionId("s1".to_string()),
                    "/work".to_string(),
                    Vec::new(),
                    None,
                )
                .await
        }
    });
    tokio::time::sleep(SETTLE).await;
    assert!(!reopen.is_finished(), "the reopen ran during the host move");

    drop(moving);
    let reopened = tokio::time::timeout(Duration::from_secs(5), reopen)
        .await
        .expect("the reopen ran after the host move")
        .unwrap();
    assert!(reopened.is_ok(), "{reopened:?}");
}

#[tokio::test]
async fn a_reopen_of_another_chat_does_not_wait_for_a_host_move() {
    let manager = AcpManager::new(vec![]);
    let client = AgentId("client".to_string());
    let _sent = manager.install_test_agent_with_resume(client.clone(), Default::default());
    let _moving = manager
        .begin_host_move(&SessionId("s1".to_string()))
        .await;

    let reopened = tokio::time::timeout(
        Duration::from_secs(5),
        manager.resume_session(
            &client,
            SessionId("s2".to_string()),
            "/work".to_string(),
            Vec::new(),
            None,
        ),
    )
    .await
    .expect("another chat reopens during the move");
    assert!(reopened.is_ok(), "{reopened:?}");
}

#[tokio::test]
async fn an_agent_listing_waits_for_a_host_move() {
    let manager = Arc::new(AcpManager::new(vec![]));
    let moving = manager
        .begin_host_move(&SessionId("s1".to_string()))
        .await;

    let listing = tokio::spawn({
        let manager = Arc::clone(&manager);
        async move { manager.list_agent_summaries_with_ownership().await.len() }
    });
    tokio::time::sleep(SETTLE).await;
    assert!(!listing.is_finished(), "the listing ran during the host move");

    drop(moving);
    let listed = tokio::time::timeout(Duration::from_secs(5), listing)
        .await
        .expect("the listing ran after the host move")
        .unwrap();
    assert_eq!(listed, 0);
}

#[tokio::test]
async fn a_chat_moves_until_its_host_move_drops() {
    let manager = AcpManager::new(vec![]);
    assert!(!manager.is_host_moving("s1"));
    let chat = SessionId("s1".to_string());
    let moving = manager.begin_host_move(&chat).await;
    assert!(manager.is_host_moving("s1"));
    assert!(!manager.is_host_moving("s2"));
    let over = tokio::time::timeout(SETTLE, manager.host_move_over("s1")).await;
    assert!(over.is_err(), "the move is not over");

    drop(moving);
    assert!(!manager.is_host_moving("s1"));
    let over = tokio::time::timeout(Duration::from_secs(5), manager.host_move_over("s1")).await;
    assert!(over.is_ok(), "the move is over");
}

#[tokio::test]
async fn a_chat_is_not_reopened_in_place_while_another_agent_takes_it() {
    let manager = AcpManager::new(vec![]);
    let taking = manager.begin_taking(&agent("new"), &chat()).await.unwrap();
    let refused = manager.begin_in_place(&agent("old"), &chat()).err();
    let refused = refused.expect("both would have the chat");
    assert!(refused.starts_with(super::ACP_CHAT_MOVING), "{refused}");
    let another = SessionId("s2".to_string());
    assert!(manager.begin_in_place(&agent("old"), &another).is_ok());
    assert!(manager.begin_in_place(&agent("new"), &chat()).is_ok());

    // The driver may still have the other half.
    let driver = Arc::clone(&taking);
    drop(taking);
    assert!(manager.begin_in_place(&agent("old"), &chat()).is_err());
    drop(driver);
    assert!(manager.begin_in_place(&agent("old"), &chat()).is_ok());
    assert!(!manager.is_reopening(&chat()));
}

#[tokio::test(start_paused = true)]
async fn an_agent_takes_a_chat_once_a_reopen_in_place_is_over() {
    // The limit is one that other tests change.
    let _serial = super::super::real_loop_tests::TIMEOUT_TEST_LOCK
        .lock()
        .await;
    let manager = AcpManager::new(vec![]);
    let start = tokio::time::Instant::now();
    let reopen = manager.begin_in_place(&agent("old"), &chat()).unwrap();
    let ends = async {
        tokio::time::sleep(Duration::from_secs(10)).await;
        drop(reopen);
    };
    let (new, old) = (agent("new"), agent("old"));
    let s1 = chat();
    let (taking, ()) = tokio::join!(manager.begin_taking(&new, &s1), ends);
    assert_eq!(start.elapsed().as_secs(), 10);
    drop(taking);

    // One that hangs keeps nobody from the chat for longer than its limit.
    let _hangs = manager.begin_in_place(&old, &s1).unwrap();
    let start = tokio::time::Instant::now();
    assert!(manager.begin_taking(&new, &s1).await.is_ok());
    assert_eq!(start.elapsed().as_secs(), 60);
}

#[tokio::test]
async fn a_closed_chat_is_free_although_its_reopen_still_runs() {
    // Whether the agent confirms the close, and whether the host still has the
    // session there afterwards. An agent that does not answer loses it.
    for (confirms, has) in [(true, false), (false, false), (false, true)] {
        let manager = AcpManager::new(vec![]);
        let (old, new, s1) = (agent("old"), agent("new"), chat());
        install_closing_agent(&manager, &old, confirms, has);
        install_closing_agent(&manager, &new, true, false);
        let _late = manager.begin_in_place(&old, &s1).unwrap();
        manager.close_session(&new, s1.clone()).await.unwrap();
        assert!(manager.is_reopening(&s1), "another agent closed its copy");
        let closed = manager.close_session(&old, s1.clone()).await;
        assert_eq!(closed.is_ok(), confirms);
        let takes = tokio::time::timeout(SETTLE, manager.begin_taking(&new, &s1));
        assert_eq!(takes.await.is_err(), has, "it waits for {confirms} {has}");
    }
}

fn install_closing_agent(manager: &AcpManager, id: &AgentId, confirms: bool, has: bool) {
    let (command_tx, mut commands) = tokio::sync::mpsc::unbounded_channel();
    tokio::spawn(async move {
        while let Some(command) = commands.recv().await {
            match command {
                AcpCommand::CloseSession { reply, .. } => {
                    let answer = if confirms { Ok(()) } else { Err("no".to_string()) };
                    let _ = reply.send(answer);
                }
                AcpCommand::OwnsSession { reply, .. } => {
                    let _ = reply.send(Ok(has));
                }
                _ => {}
            }
        }
    });
    let mut capabilities = agent_client_protocol::schema::v1::AgentCapabilities::default();
    capabilities.session_capabilities.close = Some(Default::default());
    let entry = AgentEntry {
        command_tx,
        capabilities,
        stable_namespace: None,
        name: "test-agent".to_string(),
        config_id: None,
        join_handle: None,
        exit: Default::default(),
        stamp: Default::default(),
    };
    manager.agents.lock().insert(id.clone(), entry);
}

#[tokio::test]
async fn what_is_set_counts_from_the_start_of_a_reopen_in_place() {
    let manager = AcpManager::new(vec![]);
    let (one, two, s1) = (agent("one"), agent("two"), chat());
    let note = |agent: &AgentId, value: &str| {
        let value = serde_json::json!(value);
        manager.reopen_gates.note_pick(agent, &s1, "effort", &value)
    };
    assert!(!note(&one, "low"));
    let first = manager.begin_in_place(&one, &s1).unwrap();
    assert!(note(&one, "medium"));
    let second = manager.begin_in_place(&one, &s1).unwrap();
    assert!(note(&one, "high") && !note(&two, "low"));
    let picked = |value: &str| ("effort".to_string(), serde_json::json!(value));
    assert_eq!(first.picks.all(), [picked("medium"), picked("high")]);
    assert_eq!(second.picks.all(), [picked("high")]);
    drop((first, second));
    assert!(!note(&one, "low"));
}

/// A caller may go away while it waits.
#[tokio::test]
async fn a_dropped_wait_leaves_no_mark() {
    let manager = AcpManager::new(vec![]);
    let reopen = manager.begin_in_place(&agent("old"), &chat()).unwrap();
    let (new, s1) = (agent("new"), chat());
    let waits = manager.begin_taking(&new, &s1);
    assert!(tokio::time::timeout(SETTLE, waits).await.is_err());
    drop(reopen);
    assert!(!manager.is_reopening(&s1));
}

/// A busy group reopens chats all the time, and a person's own chat opens with
/// a listing.
#[tokio::test]
async fn an_agent_listing_does_not_wait_for_the_reopen_of_a_groups_chat() {
    crate::crew::place::test_place_chat("listing-raka", "listing-shop-chat");
    for (chat, waits) in [("listing-shop-chat", false), ("listing-own-chat", true)] {
        let manager = Arc::new(AcpManager::new(vec![]));
        // The reopen waits for this one, so it is under way while it is held.
        let held = manager.reopen_gates.hold(chat).await;
        let reopen = tokio::spawn({
            let manager = Arc::clone(&manager);
            async move {
                let chat = SessionId(chat.to_string());
                crate::acp::chat_turn::owner_for_send(&manager, &chat).await
            }
        });
        tokio::time::sleep(SETTLE).await;
        assert!(!reopen.is_finished(), "{chat}");
        let listing = manager.list_agent_summaries_with_ownership();
        let listed = tokio::time::timeout(SETTLE, listing).await;
        assert_eq!(listed.is_err(), waits, "{chat}");
        drop(held);
        let _ = reopen.await;
    }
}
