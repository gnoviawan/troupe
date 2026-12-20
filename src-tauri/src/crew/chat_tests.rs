#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Opening a member's home chat: once, in the member's home folder, as a
//! quick chat, recorded on the member and reused after. The first test runs
//! against the managed mock agent of the real-loop harness.

use std::sync::Arc;

use super::*;
use crate::acp::claude_limit::real_loop_tests::Host;
use crate::acp::session_persistence::SessionKind;
use crate::crew::test_member;

fn hire(store: &CrewStore, id: &str) {
    store
        .upsert_member(test_member(id), Some("Answer email kindly.".to_string()))
        .unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_member_chat_opens_once_in_the_home_folder_and_is_reused() {
    let Some(host) = Host::start(&[("default", 10.0)], "default").await else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let store = CrewStore::open(dir.path());
    hire(&store, "ana");
    let config = host.mock_agent_config(&[("MOCK_SESSION_IDS", "unique")]);
    let resolve = move |agent: &str| (agent == "claude-acp").then(|| config.clone());

    let first = open_member_chat(&host.acp, &store, "ana", &resolve)
        .await
        .expect("the member chat opens");
    let again = open_member_chat(&host.acp, &store, "ana", &resolve)
        .await
        .expect("the member chat is answered again");
    assert_eq!(first, again);
    assert_eq!(host.acp.list_agents().len(), 1, "one agent was started");

    let metadata = host.persistence.metadata(&first).unwrap();
    assert_eq!(metadata.kind, SessionKind::Quick, "chat lists show it");
    assert_eq!(metadata.quick_chat_id, None, "it has no quick-chat folder");
    assert_eq!(
        metadata.project_id.as_deref(),
        Some(crate::acp::session_persistence::UNASSIGNED_PROJECT_ID)
    );
    let home =
        std::fs::canonicalize(store.homes().home_dir(&MemberId::parse("ana").unwrap())).unwrap();
    assert_eq!(
        metadata.cwd,
        crate::path_validation::strip_verbatim_prefix(&home.to_string_lossy())
    );
    assert_eq!(metadata.title.as_deref(), Some("Member ana"));

    let reopened = CrewStore::open(dir.path());
    assert_eq!(
        reopened.state().member("ana").unwrap().chat_id.as_deref(),
        Some(first.as_str()),
        "the chat id is saved on the member"
    );

    for agent in host.acp.list_agents() {
        let _ = host.acp.kill(&agent).await;
    }
    let stopped = open_member_chat(&host.acp, &store, "ana", &resolve)
        .await
        .expect("a stopped chat is still the member's chat");
    assert_eq!(stopped, first);
    assert!(
        host.acp.list_agents().is_empty(),
        "answering a saved chat starts no agent"
    );
}

#[tokio::test]
async fn an_unknown_or_let_go_member_and_an_unknown_agent_are_not_found() {
    let acp = Arc::new(crate::acp::AcpManager::new(Vec::new()));
    let dir = tempfile::tempdir().unwrap();
    let store = CrewStore::open(dir.path());
    hire(&store, "ana");
    let none = |_: &str| -> Option<crate::acp::config::AgentConfig> { None };

    let unknown_agent = open_member_chat(&acp, &store, "ana", &none)
        .await
        .unwrap_err();
    assert_eq!(
        unknown_agent,
        OpenMemberChatError::UnknownAgent("claude-acp".to_string())
    );
    assert_eq!(unknown_agent.code(), "not_found");

    store.let_go("ana").unwrap();
    for id in ["ana", "nobody", "Not A Slug"] {
        let refused = open_member_chat(&acp, &store, id, &none).await.unwrap_err();
        assert!(
            matches!(
                &refused,
                OpenMemberChatError::Crew(CrewError::UnknownMember(_))
            ),
            "{id}: {refused:?}"
        );
        assert_eq!(refused.code(), "not_found");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_open_that_loses_its_hire_to_a_let_go_and_rehire_is_deleted() {
    let Some(host) = Host::start(&[("default", 10.0)], "default").await else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let store = CrewStore::open(dir.path());
    hire(&store, "ana");
    let saved_before = host.persistence.list_sessions().len();
    let config = host.mock_agent_config(&[("MOCK_SESSION_IDS", "unique")]);
    let swapped = std::sync::atomic::AtomicBool::new(false);
    // The agent is resolved after the open bound itself to the first hire:
    // letting Ana go and hiring her again here is the race of a let-go and
    // a rehire while the agent starts. Her folder is removed first: a
    // parked folder would keep the id from being hired again at all.
    let home = store.homes().home_dir(&MemberId::parse("ana").unwrap());
    let resolve = |agent: &str| {
        if !swapped.swap(true, std::sync::atomic::Ordering::SeqCst) {
            std::fs::remove_dir_all(&home).unwrap();
            store.let_go("ana").unwrap();
            store
                .upsert_member(test_member("ana"), Some("The second Ana.".to_string()))
                .unwrap();
        }
        (agent == "claude-acp").then(|| config.clone())
    };

    let lost = open_member_chat(&host.acp, &store, "ana", &resolve)
        .await
        .unwrap_err();
    assert!(
        matches!(
            &lost,
            OpenMemberChatError::Crew(CrewError::UnknownMember(_))
        ),
        "{lost:?}"
    );
    assert_eq!(store.state().member("ana").unwrap().chat_id, None);
    assert!(
        host.acp.list_agents().is_empty(),
        "the losing launch's agent is stopped"
    );
    assert_eq!(
        host.persistence.list_sessions().len(),
        saved_before,
        "the losing launch's chat is deleted"
    );

    let second = open_member_chat(&host.acp, &store, "ana", &resolve)
        .await
        .expect("the new hire opens its own chat");
    assert_eq!(
        store.member_of_chat(&second),
        Some(MemberId::parse("ana").unwrap())
    );
    for agent in host.acp.list_agents() {
        let _ = host.acp.kill(&agent).await;
    }
}
