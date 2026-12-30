//! A chat that reopens on a new agent leaves the old one, over the real
//! command loop with mock Claude agents.

use serde_json::{json, Value};

use crate::acp::claude_limit::real_loop_tests::{
    actions, eventually, has_config_dir_chunk, texts, Host, OpenChat, PROJECT,
};
use crate::acp::config::{AgentId, SessionId};
use crate::acp::session_persistence::PersistedSessionStatus;

async fn holders(host: &Host, chat: &SessionId) -> Vec<AgentId> {
    let mut holders = Vec::new();
    for agent in host.acp.list_agents() {
        if host.acp.owns_session(&agent, chat.clone()).await == Ok(true) {
            holders.push(agent);
        }
    }
    holders
}

async fn reopen(host: &Host, agent: &AgentId, chat: &SessionId) {
    host.acp
        .resume_session(agent, chat.clone(), host.cwd(), Vec::new(), None)
        .await
        .expect("the chat reopens");
}

async fn commands_left(host: &Host, agent: &AgentId) -> usize {
    let activity = host.acp.agent_activity(agent).await.unwrap();
    activity.running_background_commands
}

/// #3501: the old agent sits idle, with a command it left running.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_chat_reopened_on_a_new_agent_leaves_its_idle_one() {
    let Some(host) = Host::start(&[("default", 0.0)], "default").await else {
        return;
    };
    let OpenChat {
        agent_id: old,
        session_id: chat,
    } = host.open_chat().await;
    host.prompt(&old, &chat, "leave-open").await;
    assert_eq!(commands_left(&host, &old).await, 1);

    let new = host.spawn_agent(&[]).await;
    reopen(&host, &new, &chat).await;

    assert_eq!(holders(&host, &chat).await, vec![new.clone()]);
    assert_eq!(commands_left(&host, &old).await, 0);
    assert_eq!(
        host.acp.launch_recipe(&chat).map(|recipe| recipe.agent_id),
        Some(new.clone())
    );
    // The chat works on, and its history still takes records.
    host.prompt(&new, &chat, "ok").await;
    let _ = host
        .log_until(&chat, |records| {
            texts(records, "message_chunk").contains(&"hello")
        })
        .await;
    let _ = host.acp.kill(&old).await;
    let _ = host.acp.kill(&new).await;
}

/// #3502: the old agent started a turn while the chat reopened, so it keeps
/// its copy. The newer agent stops, then the old one reaches its limit.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_chat_still_switches_accounts_after_a_newer_agent_opened_it_and_stopped() {
    let usage = [("default", 90.0), ("Work", 100.0), ("Spare", 10.0)];
    let Some(host) = Host::start(&usage, "Work").await else {
        return;
    };
    let OpenChat {
        agent_id: old,
        session_id: chat,
    } = host.open_chat().await;
    let new = host.spawn_agent(&[("MOCK_RESUME_DELAY", "2")]).await;
    let reopening = tokio::spawn({
        let (acp, new, chat, cwd) = (host.acp.clone(), new.clone(), chat.clone(), host.cwd());
        async move { acp.resume_session(&new, chat, cwd, Vec::new(), None).await }
    });
    eventually("the reopen in flight", || async {
        let activity = host.acp.agent_activity(&new).await.ok()?;
        (activity.reopens_in_flight > 0).then_some(())
    })
    .await;
    host.prompt_and_leave(&old, &chat, "hang");
    reopening.await.unwrap().expect("the chat reopens");
    assert!(
        host.acp.is_turn_active(&old, chat.clone()).await.unwrap(),
        "the reopen left the turn alone"
    );
    assert_eq!(holders(&host, &chat).await.len(), 2);

    host.acp.reap_agent(&new).await.unwrap();
    eventually("the old agent's recipe in use again", || async {
        let recipe = host.acp.launch_recipe(&chat)?;
        (recipe.agent_id == old).then_some(())
    })
    .await;

    host.acp.cancel_prompt(&old, chat.clone()).await.unwrap();
    host.acp.wait_turn_idle(&old, chat.clone()).await.unwrap();
    host.prompt_and_leave(&old, &chat, "limit:4102444800");
    let spare = format!("{}{}", std::path::MAIN_SEPARATOR, host.accounts["Spare"]);
    let records = host.log_until(&chat, has_config_dir_chunk).await;
    assert!(
        texts(&records, "message_chunk")
            .iter()
            .any(|text| text.starts_with("config_dir=") && text.ends_with(&spare)),
        "the chat continues on the account with room"
    );
    for agent in host.acp.list_agents() {
        let _ = host.acp.kill(&agent).await;
    }
}

/// #3502: news about a chat whose agent stopped is there when it is opened.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn what_the_host_records_for_a_chat_with_no_agent_is_in_its_history() {
    let Some(host) = Host::start(&[("default", 0.0)], "default").await else {
        return;
    };
    let OpenChat {
        agent_id,
        session_id: chat,
    } = host.open_chat().await;
    host.prompt(&agent_id, &chat, "ok").await;
    host.acp.reap_agent(&agent_id).await.unwrap();

    for reason in ["first", "second"] {
        let payload = json!({
            "sessionId": chat.0, "projectId": PROJECT, "action": "failed", "reason": reason,
        });
        host.acp
            .record_session_event(&chat.0, "acp:claude_limit_action", &payload);
    }

    let reasons = |records: &[(String, Value)]| -> Vec<String> {
        actions(records)
            .iter()
            .filter_map(|action| Some(action["reason"].as_str()?.to_string()))
            .collect()
    };
    let records = host
        .log_until(&chat, |records| reasons(records).len() == 2)
        .await;
    assert_eq!(reasons(&records), ["first", "second"]);
    eventually("the chat closed again", || async {
        let status = host.persistence.metadata(&chat.0).ok()?.status;
        (status == PersistedSessionStatus::Closed).then_some(())
    })
    .await;
}

/// An old agent that stops answering must not hold the reopen, which has
/// succeeded already, nor the chat's gate.
#[tokio::test(start_paused = true)]
async fn an_old_agent_that_stopped_answering_does_not_hold_the_reopen() {
    let manager = crate::acp::AcpManager::new(vec![]);
    let wedged = AgentId("wedged".to_string());
    let chat = SessionId("chat".to_string());
    manager.install_test_agent_that_stops_answering(wedged.clone());
    let new = AgentId("new".to_string());
    let _sent = manager.install_test_agent_with_resume(new.clone(), ["chat".to_string()].into());

    let reopen = manager.resume_session(&new, chat, "/work".to_string(), Vec::new(), None);
    tokio::time::timeout(std::time::Duration::from_secs(6), reopen)
        .await
        .expect("the reopen answers")
        .expect("and succeeded");
}

/// The close comes back after the reopen stopped waiting for it. The recipe of
/// that agent goes too: it no longer holds the chat.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_copy_that_closes_late_is_not_launched_from_again() {
    let Some(host) = Host::start(&[("default", 0.0)], "default").await else {
        return;
    };
    let OpenChat {
        agent_id: old,
        session_id: chat,
    } = host.open_chat_with(&[("MOCK_CLOSE_DELAY", "8")]).await;
    let new = host.spawn_agent(&[]).await;
    reopen(&host, &new, &chat).await;
    assert_eq!(holders(&host, &chat).await.len(), 2, "still closing");
    let back = host
        .acp
        .resume_session(&old, chat.clone(), host.cwd(), Vec::new(), None)
        .await;
    assert!(back.unwrap_err().contains("ACP_SESSION_CLOSING"));

    eventually("the old agent's copy closed", || async {
        (holders(&host, &chat).await == [new.clone()]).then_some(())
    })
    .await;
    host.acp.reap_agent(&new).await.unwrap();
    eventually("no recipe left", || async {
        host.acp.launch_recipe(&chat).is_none().then_some(())
    })
    .await;
    let _ = host.acp.kill(&old).await;
}

/// The user closes the chat on the old agent while its copy is still closing,
/// and the agent refuses that second close. The copy stays reserved: a prompt
/// let in now would be cut off when the first close succeeds.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_failed_close_by_the_user_does_not_reopen_a_copy_that_is_closing() {
    let Some(host) = Host::start(&[("default", 0.0)], "default").await else {
        return;
    };
    let OpenChat {
        agent_id: old,
        session_id: chat,
    } = host.open_chat_with(&[("MOCK_CLOSE_HOLD", "1")]).await;
    let new = host.spawn_agent(&[]).await;
    reopen(&host, &new, &chat).await;

    let close = || host.acp.close_session_keeping_recipe(&old, chat.clone());
    let refused = close().await.unwrap_err();
    assert!(refused.contains("mock close refused"), "{refused}");
    let content = vec![agent_client_protocol::schema::v1::ContentBlock::Text(
        agent_client_protocol::schema::v1::TextContent::new("hang"),
    )];
    let prompt = host
        .acp
        .start_prompt(&old, chat.clone(), content, None, None)
        .await;
    let refused = prompt.err().expect("no turn starts there");
    assert!(refused.contains("ACP_TURN_IN_PROGRESS"), "{refused}");

    let _ = close().await;
    eventually("the old agent's copy closed", || async {
        (holders(&host, &chat).await == [new.clone()]).then_some(())
    })
    .await;
    let _ = host.acp.kill(&old).await;
    let _ = host.acp.kill(&new).await;
}

/// The newer agent stops while the old one still closes its copy, so the old
/// recipe is the chat's again for a moment and the chat's history has ended.
/// Once the copy closed, nothing may launch from that recipe.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_copy_that_closes_after_the_newer_agent_stopped_leaves_no_recipe() {
    let Some(host) = Host::start(&[("default", 0.0)], "default").await else {
        return;
    };
    let OpenChat {
        agent_id: old,
        session_id: chat,
    } = host.open_chat_with(&[("MOCK_CLOSE_DELAY", "8")]).await;
    let new = host.spawn_agent(&[]).await;
    reopen(&host, &new, &chat).await;
    host.acp.reap_agent(&new).await.unwrap();

    eventually("the old agent's copy closed", || async {
        holders(&host, &chat).await.is_empty().then_some(())
    })
    .await;
    assert!(host.acp.launch_recipe(&chat).is_none());
    let _ = host.acp.kill(&old).await;
}
