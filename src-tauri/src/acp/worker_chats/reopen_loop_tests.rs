//! `send_to_chat` to a worker chat whose agent stopped: the chat reopens
//! from its saved session under the caller's cap, or is refused with a typed,
//! caller-safe reason.

use super::real_loop_tests::{kill_all, request, start_host, turn_ended, UNIQUE_IDS};
use super::{WorkerChatError, MAX_LIVE_CHILDREN};
use crate::acp::claude_limit::real_loop_tests::{texts, Host};
use crate::acp::config::SessionId;
use crate::acp::session_persistence::PersistedSessionStatus;

/// Save the same host registry entry the shared spawn path records. The
/// fixture has no globally installed automation service.
fn save_agent(host: &Host, child: &SessionId) {
    let recipe = host.acp.launch_recipe(child).unwrap();
    crate::automation::agents::AgentRegistry::open(
        host.state().join(crate::automation::agents::FILE_NAME),
    )
    .record(&recipe.launch.config);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn send_to_a_reaped_chat_restores_its_saved_agent_and_account() {
    let Some((host, chats)) =
        start_host(&[("default", 90.0), ("Work", 50.0), ("Spare", 10.0)]).await
    else {
        return;
    };
    let caller = host.open_chat_with(&UNIQUE_IDS).await.session_id;
    let child = SessionId(
        chats
            .start(request(&caller, "Troupe first"))
            .await
            .unwrap()
            .chat_id,
    );
    turn_ended(&host, &child, 1).await;
    save_agent(&host, &child);
    let old = host.acp.launch_recipe(&child).unwrap().agent_id;
    host.acp.reap_agent(&old).await.unwrap();
    host.acp.forget_recipes_without_agent();
    assert!(host.acp.launch_recipe(&child).is_none());

    chats
        .send(caller, child.clone(), "pid".to_string())
        .await
        .unwrap();
    let records = turn_ended(&host, &child, 2).await;
    assert_eq!(texts(&records, "user_prompt"), vec!["Troupe first", "pid"]);
    let recipe = host.acp.launch_recipe(&child).unwrap();
    assert_ne!(recipe.agent_id, old);
    assert_eq!(
        recipe.launch.claude,
        crate::acp::claude_agent::ClaudeLaunchAuth::Account(host.accounts["Spare"].clone())
    );
    kill_all(&host).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn concurrent_sends_to_a_stopped_chat_spawn_only_one_agent() {
    let Some((host, chats)) =
        start_host(&[("default", 90.0), ("Work", 50.0), ("Spare", 10.0)]).await
    else {
        return;
    };
    let caller = host
        .open_chat_with(&[UNIQUE_IDS[0], ("MOCK_RESUME_DELAY", "0.3")])
        .await
        .session_id;
    let child = SessionId(
        chats
            .start(request(&caller, "Troupe first"))
            .await
            .unwrap()
            .chat_id,
    );
    turn_ended(&host, &child, 1).await;
    save_agent(&host, &child);
    let old = host.acp.launch_recipe(&child).unwrap().agent_id;
    host.acp.reap_agent(&old).await.unwrap();
    host.acp.forget_recipes_without_agent();

    let (a, b) = tokio::join!(
        chats.send(caller.clone(), child.clone(), "hang".to_string()),
        chats.send(caller.clone(), child.clone(), "hang".to_string()),
    );
    // Existing busy admission still applies; recovery does not queue turns.
    assert!(
        matches!(
            (&a, &b),
            (Ok(()), Err(WorkerChatError::Busy(_))) | (Err(WorkerChatError::Busy(_)), Ok(()))
        ),
        "{a:?}, {b:?}"
    );
    assert_eq!(
        host.acp.list_agents().len(),
        2,
        "one caller and one recovered worker"
    );
    let owners = host.acp.list_agents();
    let mut holding = 0;
    for agent in owners {
        holding += usize::from(host.acp.owns_session(&agent, child.clone()).await.unwrap());
    }
    assert_eq!(holding, 1);
    kill_all(&host).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn failed_reopen_is_typed_and_does_not_leave_an_agent() {
    let Some((host, chats)) =
        start_host(&[("default", 90.0), ("Work", 50.0), ("Spare", 10.0)]).await
    else {
        return;
    };
    let caller = host
        .open_chat_with(&[UNIQUE_IDS[0], ("MOCK_RESUME_OK", "0")])
        .await
        .session_id;
    let child = SessionId(
        chats
            .start(request(&caller, "Troupe first"))
            .await
            .unwrap()
            .chat_id,
    );
    turn_ended(&host, &child, 1).await;
    save_agent(&host, &child);
    let old = host.acp.launch_recipe(&child).unwrap().agent_id;
    host.acp.reap_agent(&old).await.unwrap();
    host.acp.forget_recipes_without_agent();

    let error = chats
        .send(caller, child.clone(), "pid".to_string())
        .await
        .unwrap_err();
    assert_eq!(error.code(), "reopen_failed");
    assert!(
        matches!(&error, WorkerChatError::ReopenFailed(id, reason) if id == &child.0 && reason == "the agent could not restore the saved session"),
        "{error:?}"
    );
    assert_eq!(
        host.acp.list_agents().len(),
        1,
        "failed recovery cleans up its process"
    );
    kill_all(&host).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_failed_writer_is_refused_until_the_disk_persists_then_reopens() {
    let Some((host, chats)) =
        start_host(&[("default", 90.0), ("Work", 50.0), ("Spare", 10.0)]).await
    else {
        return;
    };
    let caller = host.open_chat_with(&UNIQUE_IDS).await.session_id;
    let child = SessionId(
        chats
            .start(request(&caller, "Troupe first"))
            .await
            .unwrap()
            .chat_id,
    );
    turn_ended(&host, &child, 1).await;
    save_agent(&host, &child);
    host.persistence
        .mark_writer_unhealthy_for_test(&child.0, "disk full");
    let old = host.acp.launch_recipe(&child).unwrap().agent_id;
    host.acp.kill(&old).await.unwrap();

    // The disk still cannot persist: the probe fails before any agent starts.
    let index = host.persistence.index_path_for_test();
    let _ = std::fs::remove_file(&index);
    std::fs::create_dir_all(index.join("blocker")).unwrap();
    let error = chats
        .send(caller.clone(), child.clone(), "pid".to_string())
        .await
        .unwrap_err();
    assert_eq!(error.code(), "reopen_failed");
    assert!(
        error.message().contains("history cannot be saved"),
        "{error:?}"
    );
    assert_eq!(host.acp.list_agents().len(), 1, "no worker agent started");

    // Space is back: the next send probes, reopens and delivers.
    std::fs::remove_dir_all(&index).unwrap();
    chats
        .send(caller, child.clone(), "pid".to_string())
        .await
        .expect("a writable disk heals the chat");
    host.persistence.ensure_writer_healthy(&child.0).unwrap();
    let records = turn_ended(&host, &child, 2).await;
    assert_eq!(texts(&records, "user_prompt"), vec!["Troupe first", "pid"]);
    kill_all(&host).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn sending_to_a_deleted_worker_does_not_recreate_it() {
    let Some((host, chats)) =
        start_host(&[("default", 90.0), ("Work", 50.0), ("Spare", 10.0)]).await
    else {
        return;
    };
    let caller = host.open_chat_with(&UNIQUE_IDS).await.session_id;
    let child = SessionId(
        chats
            .start(request(&caller, "Troupe first"))
            .await
            .unwrap()
            .chat_id,
    );
    turn_ended(&host, &child, 1).await;
    let old = host.acp.launch_recipe(&child).unwrap().agent_id;
    host.acp.kill(&old).await.unwrap();
    host.acp
        .delete_persisted_session(&host.persistence, &child.0)
        .await
        .unwrap();
    assert_eq!(
        chats.send(caller, child.clone(), "pid".to_string()).await,
        Err(WorkerChatError::NotYourChat(child.0.clone()))
    );
    assert!(host.persistence.metadata(&child.0).is_err());
    assert_eq!(host.acp.list_agents().len(), 1);
    kill_all(&host).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn reopening_a_stopped_worker_takes_a_place_under_the_cap() {
    let Some((host, chats)) =
        start_host(&[("default", 90.0), ("Work", 50.0), ("Spare", 10.0)]).await
    else {
        return;
    };
    let caller = host.open_chat_with(&UNIQUE_IDS).await.session_id;
    let first = SessionId(
        chats
            .start(request(&caller, "Troupe first"))
            .await
            .unwrap()
            .chat_id,
    );
    turn_ended(&host, &first, 1).await;
    save_agent(&host, &first);
    let old = host.acp.launch_recipe(&first).unwrap().agent_id;
    host.acp.kill(&old).await.unwrap();

    let mut replacements = Vec::new();
    for n in 0..MAX_LIVE_CHILDREN {
        let chat = chats
            .start(request(&caller, &format!("Troupe replacement {n}")))
            .await
            .expect("a stopped worker frees its place");
        replacements.push(SessionId(chat.chat_id));
    }
    assert_eq!(
        chats
            .send(caller.clone(), first.clone(), "pid".to_string())
            .await,
        Err(WorkerChatError::CapReached)
    );
    assert_eq!(
        host.acp.list_agents().len(),
        MAX_LIVE_CHILDREN + 1,
        "no worker agent starts past the cap"
    );

    let freed = host.acp.launch_recipe(&replacements[0]).unwrap().agent_id;
    host.acp.kill(&freed).await.unwrap();
    chats
        .send(caller.clone(), first.clone(), "pid".to_string())
        .await
        .expect("a freed place reopens the worker");
    assert_eq!(
        chats.start(request(&caller, "Troupe one too many")).await,
        Err(WorkerChatError::CapReached),
        "the reopened worker holds its place"
    );
    kill_all(&host).await;
}

/// The detach-before-finalize window: the stopped agent left the live map
/// but its teardown has not finalized the chat's writer when the send
/// reopens the chat. Reinstalling the writer after the reap stands in for
/// that teardown; its late finalize must leave the recovered chat's writer.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_send_during_the_stopped_agents_teardown_keeps_the_recovered_writer() {
    let Some((host, chats)) =
        start_host(&[("default", 90.0), ("Work", 50.0), ("Spare", 10.0)]).await
    else {
        return;
    };
    let caller = host.open_chat_with(&UNIQUE_IDS).await.session_id;
    let child = SessionId(
        chats
            .start(request(&caller, "Troupe first"))
            .await
            .unwrap()
            .chat_id,
    );
    turn_ended(&host, &child, 1).await;
    save_agent(&host, &child);
    let old = host.acp.launch_recipe(&child).unwrap().agent_id;
    host.acp.reap_agent(&old).await.unwrap();
    // The old agent's writer, still installed: its teardown is pending.
    host.persistence.reopen_writer(&child.0).await.unwrap();

    chats
        .send(caller, child.clone(), "pid".to_string())
        .await
        .unwrap();
    let recovered = host.acp.launch_recipe(&child).unwrap().agent_id;
    assert_ne!(recovered, old);
    // The old agent's teardown finalizes late.
    host.persistence
        .finalize_session_for(
            &child.0,
            PersistedSessionStatus::Closed,
            Some(old.0.as_str()),
        )
        .await
        .unwrap();
    host.persistence.ensure_writer_healthy(&child.0).unwrap();

    let records = turn_ended(&host, &child, 2).await;
    assert_eq!(texts(&records, "user_prompt"), vec!["Troupe first", "pid"]);
    assert!(
        texts(&records, "message_chunk")
            .iter()
            .any(|text| text.starts_with("pid=")),
        "the recovered turn's reply is durable"
    );
    kill_all(&host).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_host_reopen_launches_with_the_saved_mcp_servers_and_keeps_the_saved_ids() {
    let Some((host, chats)) =
        start_host(&[("default", 90.0), ("Work", 50.0), ("Spare", 10.0)]).await
    else {
        return;
    };
    let list = serde_json::json!({ "_version": 1, "data": [
        { "id": "gh", "name": "github", "command": "/opt/gh/server", "args": ["--stdio"] }
    ]});
    host.acp.set_mcp_registry(std::sync::Arc::new(move |_| {
        crate::automation::mcp::parse_registry(&list)
    }));
    let caller = host.open_chat_with(&UNIQUE_IDS).await.session_id;
    let child = SessionId(
        chats
            .start(request(&caller, "Troupe first"))
            .await
            .unwrap()
            .chat_id,
    );
    turn_ended(&host, &child, 1).await;
    save_agent(&host, &child);
    // "later" is in no list yet: it resolves to nothing now, and a host
    // reopen that saved what it launched with would drop it.
    let saved = vec!["gh".to_string(), "later".to_string()];
    host.acp
        .set_chat_mcp_server_ids(&child.0, Some(saved.clone()))
        .await
        .unwrap();
    let old = host.acp.launch_recipe(&child).unwrap().agent_id;
    host.acp.reap_agent(&old).await.unwrap();
    host.acp.forget_recipes_without_agent();
    assert!(host.acp.launch_recipe(&child).is_none());

    chats
        .send(caller, child.clone(), "pid".to_string())
        .await
        .unwrap();
    turn_ended(&host, &child, 2).await;
    let launched: Vec<String> = host
        .acp
        .launch_recipe(&child)
        .unwrap()
        .mcp_servers
        .unwrap_or_default()
        .iter()
        .map(|server| {
            serde_json::to_value(server).unwrap()["name"]
                .as_str()
                .unwrap()
                .to_string()
        })
        .collect();
    assert_eq!(launched, vec!["github"]);
    assert_eq!(
        host.acp.chat_mcp_server_ids(&child.0).unwrap(),
        Some(saved),
        "a host reopen never replaces the saved ids"
    );
    kill_all(&host).await;
}
