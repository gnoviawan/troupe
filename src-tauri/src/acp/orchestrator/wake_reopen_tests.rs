#![allow(clippy::unwrap_used, clippy::expect_used)]
//! A wake for a root chat whose agent stopped reopens the chat from its saved
//! session and delivers the update there, against the managed mock agent.

use std::sync::Arc;

use tokio::runtime::Handle;

use super::*;
use crate::acp::claude_limit::real_loop_tests::{texts, Host};
use crate::acp::orchestrator::run::RunId;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_wake_reopens_a_stopped_parent_and_delivers_the_update() {
    let Some(host) = Host::start(&[("default", 10.0)], "default").await else {
        return;
    };
    let parent = host.open_chat_with(&[]).await;
    crate::acp::chat_turn::start_text_turn(
        &host.acp,
        &host.relay,
        &parent.agent_id,
        &parent.session_id,
        "Troupe hello".to_string(),
        "test",
        "wake-test",
    )
    .await
    .unwrap();
    host.log_until(&parent.session_id, |records| {
        records.iter().any(|(kind, _)| kind == "prompt_complete")
    })
    .await;
    // The registry entry the shared spawn path saves; this fixture has no
    // installed automation service.
    crate::automation::agents::AgentRegistry::open(
        host.state().join(crate::automation::agents::FILE_NAME),
    )
    .record(
        &host
            .acp
            .launch_recipe(&parent.session_id)
            .unwrap()
            .launch
            .config,
    );
    host.acp.reap_agent(&parent.agent_id).await.unwrap();
    assert!(host.acp.list_agents().is_empty());

    let data = tempfile::tempdir().unwrap();
    let engine = Arc::new(
        OrchestratorEngine::new(
            Arc::clone(&host.acp),
            data.path().to_path_buf(),
            None,
            Handle::current(),
        )
        .with_relay(Arc::clone(&host.relay)),
    );
    let notice = WakeNotice::Message {
        run: WakeRun {
            run_id: RunId::mint(),
            title: "Test Runner".to_string(),
            agent_name: "Codex".to_string(),
            agent_id: "agent-child".to_string(),
            config_id: None,
            work: Default::default(),
        },
        message: "all 42 tests passed".to_string(),
    };
    assert!(engine.enqueue_and_deliver(parent.session_id.0.clone(), notice));

    let records = host
        .log_until(&parent.session_id, |records| {
            texts(records, "user_prompt")
                .iter()
                .any(|text| text.contains("all 42 tests passed"))
        })
        .await;
    assert!(texts(&records, "user_prompt")
        .iter()
        .any(|text| text.starts_with(WAKE_PROMPT_HEADER)));
    let owners = host.acp.list_agents();
    assert_eq!(owners.len(), 1, "the parent runs again");
    assert_ne!(owners[0], parent.agent_id);
    for agent in owners {
        let _ = host.acp.kill(&agent).await;
    }
}
