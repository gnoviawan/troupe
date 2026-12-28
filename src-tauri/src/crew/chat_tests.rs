#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Opening a member's home chat: once, in the member's home folder, as a
//! quick chat, recorded on the member and reused while an agent owns it or
//! it has a message. A chat that was never used is replaced once its agent
//! is gone, and left in place. The real-loop tests run against the managed mock agent of the
//! real-loop harness.

use std::sync::Arc;

use super::*;
use crate::acp::claude_agent::SignInCheck;
use crate::acp::claude_limit::real_loop_tests::{has_config_dir_chunk, texts, Host};
use crate::acp::session_persistence::SessionKind;
use crate::crew::test_member;

fn hire(store: &CrewStore, id: &str) {
    store
        .upsert_member(test_member(id), Some("Answer email kindly.".to_string()))
        .unwrap();
}

async fn kill_all(host: &Host) {
    for agent in host.acp.list_agents() {
        let _ = host.acp.kill(&agent).await;
    }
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

    let (first, again) = tokio::join!(
        open_member_chat(&host.acp, &store, "ana", &resolve),
        open_member_chat(&host.acp, &store, "ana", &resolve),
    );
    let first = first.expect("the member chat opens");
    assert_eq!(again.expect("the member chat is answered again"), first);
    assert_eq!(host.acp.list_agents().len(), 1, "one agent was started");
    let reused = open_member_chat(&host.acp, &store, "ana", &resolve)
        .await
        .expect("the live chat is answered");
    assert_eq!(reused, first);
    assert_eq!(
        host.acp.list_agents().len(),
        1,
        "a live chat starts no agent"
    );

    let metadata = host.persistence.metadata(&first).unwrap();
    assert_eq!(metadata.kind, SessionKind::Quick, "older hosts can read it");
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

    kill_all(&host).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_unused_chat_whose_agent_died_is_replaced_once_and_left_in_place() {
    let Some(host) = Host::start(&[("default", 10.0)], "default").await else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let store = CrewStore::open(dir.path());
    hire(&store, "ana");
    let config = host.mock_agent_config(&[("MOCK_SESSION_IDS", "unique")]);
    let resolve = move |agent: &str| (agent == "claude-acp").then(|| config.clone());
    let unused = open_member_chat(&host.acp, &store, "ana", &resolve)
        .await
        .expect("the member chat opens");
    kill_all(&host).await;

    let (replaced, again) = tokio::join!(
        open_member_chat(&host.acp, &store, "ana", &resolve),
        open_member_chat(&host.acp, &store, "ana", &resolve),
    );
    let replaced = replaced.expect("a new chat opens");
    assert_eq!(again.expect("the new chat is answered"), replaced);
    assert_ne!(replaced, unused, "the unused chat is not answered");
    assert_eq!(host.acp.list_agents().len(), 1, "one new agent was started");
    assert_eq!(
        host.persistence.metadata(&unused).unwrap().message_count,
        0,
        "the unused chat is left in place, still empty"
    );
    assert_eq!(
        store.state().member("ana").unwrap().chat_id.as_deref(),
        Some(replaced.as_str()),
        "the new chat is recorded on the member"
    );
    kill_all(&host).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_used_chat_whose_agent_died_is_still_the_members_chat() {
    let Some(host) = Host::start(&[("default", 10.0)], "default").await else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let store = CrewStore::open(dir.path());
    hire(&store, "ana");
    let config = host.mock_agent_config(&[("MOCK_SESSION_IDS", "unique")]);
    let resolve = move |agent: &str| (agent == "claude-acp").then(|| config.clone());
    let used = open_member_chat(&host.acp, &store, "ana", &resolve)
        .await
        .expect("the member chat opens");
    let chat = SessionId(used.clone());
    let agent = live_owner(&host.acp, &chat)
        .await
        .expect("the chat has a live agent");
    host.prompt(&agent, &chat, "ok").await;
    host.persistence.flush_session(&used).await.unwrap();
    kill_all(&host).await;

    let stopped = open_member_chat(&host.acp, &store, "ana", &resolve)
        .await
        .expect("a stopped chat with a turn is still the member's chat");
    assert_eq!(stopped, used);
    assert!(
        host.acp.list_agents().is_empty(),
        "answering a saved chat starts no agent"
    );
    assert!(host.persistence.metadata(&used).unwrap().message_count > 0);
}

fn save_shop(store: &CrewStore, members: &[&str]) {
    let group = serde_json::json!({ "id": "shop", "name": "Shop team", "members": members });
    let group: crate::crew::CrewGroup = serde_json::from_value(group).unwrap();
    store.upsert_group(group).unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_member_gets_one_chat_for_its_group_beside_its_own() {
    let Some(host) = Host::start(&[("default", 10.0)], "default").await else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let store = CrewStore::open(dir.path());
    hire(&store, "ana");
    save_shop(&store, &["ana"]);
    let shop = Place::Group { id: "shop".into() };
    let config = host.mock_agent_config(&[("MOCK_SESSION_IDS", "unique")]);
    let resolve = move |agent: &str| (agent == "claude-acp").then(|| config.clone());
    let open = || open_place_chat(&host.acp, &store, "ana", &shop, &resolve);

    let own = open_member_chat(&host.acp, &store, "ana", &resolve);
    let (own, first, again) = tokio::join!(own, open(), open());
    let (own, first) = (own.unwrap(), first.unwrap());
    assert_eq!(again.unwrap(), first, "a repeat starts no second chat");
    assert_ne!(own, first);
    assert_eq!(host.acp.list_agents().len(), 2);
    let ana = || store.state().member("ana").cloned().unwrap();
    assert_eq!(ana().chat_id.as_deref(), Some(own.as_str()));
    let saved = host.persistence.metadata(&first).unwrap();
    assert_eq!(saved.title.as_deref(), Some("Member ana in Shop team"));

    // Nobody said anything in it and its agent is gone.
    kill_all(&host).await;
    let second = open().await.unwrap();
    assert_ne!(second, first);
    assert_eq!(
        store.gone_chats(),
        [first],
        "nothing in it is worth keeping"
    );
    assert_eq!(open().await.unwrap(), second);

    // With work in it, only another agent takes the place away from it.
    let chat = SessionId(second.clone());
    let agent = live_owner(&host.acp, &chat).await.unwrap();
    host.prompt(&agent, &chat, "ok").await;
    host.persistence.flush_session(&second).await.unwrap();
    kill_all(&host).await;
    assert_eq!(open().await.unwrap(), second);
    let mut other = host.mock_agent_config(&[("MOCK_SESSION_IDS", "unique")]);
    other.config_id = Some("another-agent".into());
    let other = move |_: &str| Some(other.clone());
    let third = open_place_chat(&host.acp, &store, "ana", &shop, &other);
    let third = third.await.unwrap();
    assert_ne!(third, second);
    let chats = store.state().chats_of(&ana());
    let chats = chats.iter().map(|chat| (chat.chat_id.as_str(), chat.ended));
    let wanted = [
        (own.as_str(), false),
        (second.as_str(), true),
        (third.as_str(), false),
    ];
    assert_eq!(chats.collect::<Vec<_>>(), wanted);
    kill_all(&host).await;
}

/// The account a person picked in the member's own chat also pays for what the
/// member does in a group.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_new_chat_for_a_group_runs_on_the_account_picked_in_the_members_own() {
    let usage = [("default", 10.0), ("Spare", 10.0)];
    let Some(host) = Host::start(&usage, "default").await else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let store = CrewStore::open(dir.path());
    hire(&store, "ana");
    save_shop(&store, &["ana"]);
    let config = host.mock_agent_config(&[("MOCK_SESSION_IDS", "unique")]);
    let resolve = move |_: &str| Some(config.clone());
    let own = open_member_chat(&host.acp, &store, "ana", &resolve);
    let own = own.await.unwrap();
    let claude = host.acp.claude_agent();
    let spare = host.accounts["Spare"].as_str();
    let picked = claude.set_chat_account("", &own, Some(spare), None, SignInCheck::Skip);
    picked.await.unwrap();

    let shop = Place::Group { id: "shop".into() };
    let chat = open_place_chat(&host.acp, &store, "ana", &shop, &resolve);
    let chat = SessionId(chat.await.unwrap());
    let agent = live_owner(&host.acp, &chat).await.unwrap();
    host.prompt(&agent, &chat, "Troupe asks").await;
    let records = host.log_until(&chat, has_config_dir_chunk).await;
    let folder = host.state().join("claude-accounts").join(spare);
    let folder = format!("config_dir={}", folder.display());
    assert_eq!(texts(&records, "message_chunk"), [folder.as_str()]);
    kill_all(&host).await;
}

/// The group is deleted while the agent of the new chat starts.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_chat_that_opens_for_a_group_that_goes_is_deleted() {
    let Some(host) = Host::start(&[("default", 10.0)], "default").await else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let store = CrewStore::open(dir.path());
    hire(&store, "ana");
    save_shop(&store, &["ana"]);
    let saved_before = host.persistence.list_sessions().len();
    let config = host.mock_agent_config(&[("MOCK_SESSION_IDS", "unique")]);
    let resolve = |_: &str| {
        store.delete_group("shop").unwrap();
        Some(config.clone())
    };
    let shop = Place::Group { id: "shop".into() };
    let lost = open_place_chat(&host.acp, &store, "ana", &shop, &resolve).await;
    let lost = lost.unwrap_err();
    assert_eq!(lost.code(), "not_found", "{lost:?}");
    assert!(host.acp.list_agents().is_empty());
    assert_eq!(host.persistence.list_sessions().len(), saved_before);
    assert!(store.state().place_chats.is_empty());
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
    kill_all(&host).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn member_apps_reach_the_recipe_and_only_ids_are_saved() {
    let Some(host) = Host::start(&[("default", 10.0)], "default").await else {
        return;
    };
    let registry = crate::automation::mcp::parse_registry(&serde_json::json!({
        "_version": 1,
        "data": [{"id": "notes-app", "name": "notes", "command": "notes-mcp",
            "env": [{"name": "TOKEN", "value": "fixture-memory-token"}]},
            {"id": "disabled-app", "name": "disabled", "command": "disabled", "enabled": false}]
    }));
    host.acp.set_mcp_registry(Arc::new(move |_| registry.clone()));
    let store = crate::crew::installed_for_test();
    let mut member = test_member("apps-memory-test");
    member.mcp_servers = vec!["notes-app".into(), "disabled-app".into(), "missing-app".into()];
    store.upsert_member(member.clone(), None).unwrap();
    let config = host.mock_agent_config(&[("MOCK_SESSION_IDS", "unique")]);
    let resolve = move |_: &str| Some(config.clone());
    let chat = open_member_chat(&host.acp, &store, &member.id, &resolve).await.unwrap();
    assert_eq!(host.acp.chat_mcp_server_ids(&chat).unwrap(), Some(member.mcp_servers.clone()));
    let recipe = host.acp.launch_recipe(&SessionId(chat.clone())).unwrap();
    let configs = serde_json::to_value(recipe.mcp_servers.unwrap()).unwrap();
    assert_eq!(configs.as_array().unwrap().len(), 1);
    assert_eq!(configs[0]["name"], "notes");
    let stored = serde_json::to_string(&host.persistence.metadata(&chat).unwrap()).unwrap();
    assert!(!stored.contains("fixture-memory-token"));
    assert!(!stored.contains("notes-mcp"));
    fn check_disk(path: &std::path::Path) {
        for entry in std::fs::read_dir(path).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                check_disk(&path);
            } else if path.file_name().is_some_and(|name| name == "metadata.json") {
                let text = std::fs::read_to_string(path).unwrap();
                assert!(!text.contains("fixture-memory-token"));
                assert!(!text.contains("notes-mcp"));
            }
        }
    }
    check_disk(host.persistence.root());
    member.mcp_servers.clear();
    store.upsert_member(member.clone(), None).unwrap();
    open_member_chat(&host.acp, &store, &member.id, &resolve).await.unwrap();
    assert_eq!(host.acp.chat_mcp_server_ids(&chat).unwrap(), Some(vec![]));
    assert!(host.acp.mcp_servers_for_chat(&chat, None).await.unwrap().is_empty());
    kill_all(&host).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn member_chat_opens_and_reuses_without_durable_history() {
    let Some(host) = Host::start(&[("default", 10.0)], "default").await else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let store = CrewStore::open(dir.path());
    hire(&store, "ana");
    let config = host.mock_agent_config(&[("MOCK_SESSION_IDS", "unique")]);
    let resolve = move |_: &str| Some(config.clone());
    let acp = AcpManager::new(vec![]);
    let chat = open_member_chat(&acp, &store, "ana", &resolve).await.unwrap();
    assert!(acp.persistence().is_none());
    assert_eq!(open_member_chat(&acp, &store, "ana", &resolve).await.unwrap(), chat);
    assert_eq!(store.state().member("ana").unwrap().chat_id.as_deref(), Some(chat.as_str()));
    for agent in acp.list_agents() {
        let _ = acp.kill(&agent).await;
    }
    kill_all(&host).await;
}
