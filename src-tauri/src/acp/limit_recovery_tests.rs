use std::time::Duration;

use super::*;
use crate::acp::claude_limit::real_loop_tests::{
    actions, eventually, has_config_dir_chunk, texts, Host, OpenChat, PROJECT,
};
use crate::acp::claude_limit::schedule::Schedule;
use crate::acp::claude_limit::supervisor::Supervisor;
use crate::acp::claude_limit::{ClaudeLimitHandle, CLAUDE_CONFIG_ID};
use crate::automation::agents::EnvSplit;

/// A chat whose agent stopped and whose recipe is gone, as after a restart.
async fn stopped_chat(host: &Host) -> SessionId {
    let OpenChat {
        agent_id,
        session_id,
    } = host.open_chat().await;
    host.prompt(&agent_id, &session_id, "pid").await;
    host.log_until(&session_id, |records| {
        records.iter().any(|(kind, _)| kind == "prompt_complete")
    })
    .await;
    host.acp.reap_agent(&agent_id).await.unwrap();
    eventually("the recipe is forgotten", || async {
        host.acp.forget_recipes_without_agent();
        host.acp.launch_recipe(&session_id).is_none().then_some(())
    })
    .await;
    session_id
}

fn registry(host: &Host) -> AgentRegistry {
    AgentRegistry::open(host.state().join(FILE_NAME))
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_resume_due_after_a_host_restart_reopens_the_chat_and_continues() {
    let Some(host) = Host::start(&[("default", 100.0), ("Work", 100.0)], "Work").await else {
        return;
    };
    let session_id = stopped_chat(&host).await;
    // The mock resumes only with this project's env. Another project's spawn
    // came last, without it.
    let registry = registry(&host);
    let mine = host.mock_agent_config(&[]);
    registry.record_spawn(
        &mine,
        Some(PROJECT),
        EnvSplit {
            agent: Some(Default::default()),
            project: Some(mine.env.clone().into_iter().collect()),
        },
    );
    let mut other = host.mock_agent_config(&[]);
    other.env.clear();
    registry.record_spawn(
        &other,
        Some("proj-other"),
        EnvSplit {
            agent: Some(Default::default()),
            project: Some(Default::default()),
        },
    );

    let path = host.state().join("restarted-resumes.json");
    let body = serde_json::json!({"version": 1, "resumes": [{
        "sessionId": session_id.0, "projectId": PROJECT, "at": 1,
        "accountId": host.accounts["Work"], "window": "five_hour"}]});
    std::fs::write(&path, body.to_string()).unwrap();
    let (_handle, inbox) = ClaudeLimitHandle::channel();
    tokio::spawn(
        Supervisor::new(
            host.acp.clone(),
            host.relay.clone(),
            Schedule::load(Some(path.clone())),
            Duration::ZERO,
            inbox.clock,
            inbox.limited,
        )
        .run(inbox.rx),
    );

    let records = host
        .log_until(&session_id, |records| {
            has_config_dir_chunk(records)
                || actions(records).iter().any(|a| a["action"] == "failed")
        })
        .await;
    let seen = actions(&records);
    assert_eq!(seen.len(), 1, "{seen:?}");
    assert_eq!(seen[0]["action"], "resumed", "{seen:?}");
    let work_dir = host
        .state()
        .join("claude-accounts")
        .join(&host.accounts["Work"]);
    assert!(texts(&records, "message_chunk")
        .contains(&format!("config_dir={}", work_dir.display()).as_str()));
    assert_eq!(Schedule::load(Some(path)).next_at(), None);
    host.acp.kill_all().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn only_a_saved_chat_of_the_same_known_agent_can_resume() {
    let Some(host) = Host::start(&[("default", 10.0)], "default").await else {
        return;
    };
    let session_id = stopped_chat(&host).await;
    assert!(!can_resume(&host.acp, &session_id, CLAUDE_CONFIG_ID).await);
    registry(&host).record(&host.mock_agent_config(&[]));
    assert!(can_resume(&host.acp, &session_id, CLAUDE_CONFIG_ID).await);
    assert!(!can_resume(&host.acp, &session_id, "acp-registry:codex-acp").await);
    let unknown = SessionId("never-saved".to_string());
    assert!(!can_resume(&host.acp, &unknown, CLAUDE_CONFIG_ID).await);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_failed_reopen_tells_the_user_to_send_a_message() {
    let Some(host) = Host::start(&[("default", 10.0)], "default").await else {
        return;
    };
    let session_id = stopped_chat(&host).await;
    let mut broken = host.mock_agent_config(&[]);
    broken.command = "/nonexistent/troupe-agent".to_string();
    registry(&host).record(&broken);
    let moving = host.acp.begin_host_move(&session_id).await;
    let Err(reason) =
        crate::acp::limit_runtime::relaunch(&host.acp, &moving, &session_id, None, "claude-limit")
            .await
    else {
        panic!("the reopen should fail");
    };
    assert!(reason.ends_with("Send a message to continue."), "{reason}");
    assert!(host.acp.list_agents().is_empty());
}
