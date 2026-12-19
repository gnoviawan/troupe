//! Thread control against the managed mock agent (it answers prompts that
//! start with "Troupe "): a chat started from
//! outside any chat answers with no client connected, takes follow-ups, and
//! reads back through status and transcript pages.

use std::sync::Arc;
use std::time::Duration;

use serde_json::Value;

use super::{install, StartThread, ThreadControl, ThreadControlError, ThreadStatus};
use crate::acp::claude_limit::real_loop_tests::{texts, Host, PROJECT};
use crate::acp::config::SessionId;
use crate::web::project_registry::{ProjectRegistry, ProjectSummary};

/// The mock runs under the managed Claude config id, so its chats record it.
const AGENT: &str = crate::acp::claude_limit::CLAUDE_CONFIG_ID;

async fn start_host() -> Option<(Host, Arc<ThreadControl>)> {
    let host = Host::start(&[("default", 10.0)], "default").await?;
    let control = install(&host.acp, &host.relay, &tokio::runtime::Handle::current());
    let registry = Arc::new(ProjectRegistry::new());
    registry.set(
        vec![ProjectSummary {
            id: PROJECT.to_string(),
            name: "Work".to_string(),
            color: "blue".to_string(),
            path: Some(host.cwd()),
            is_archived: false,
            is_default: true,
        }],
        Some(PROJECT.to_string()),
    );
    control.set_registry_for_test(registry);
    let config = host.mock_agent_config(&[("MOCK_SESSION_IDS", "unique")]);
    control.set_agent_configs_for_test(Arc::new(move |agent| {
        (agent == AGENT).then(|| config.clone())
    }));
    Some((host, control))
}

fn start(prompt: &str) -> StartThread {
    StartThread {
        project_id: PROJECT.to_string(),
        agent_id: Some(AGENT.to_string()),
        prompt: prompt.to_string(),
        title: None,
    }
}

async fn turns_ended(host: &Host, chat: &SessionId, prompts: usize) -> Vec<(String, Value)> {
    host.log_until(chat, |records| {
        records
            .iter()
            .filter(|(kind, _)| kind == "prompt_complete")
            .count()
            >= prompts
    })
    .await
}

async fn kill_all(host: &Host) {
    for agent in host.acp.list_agents() {
        let _ = host.acp.kill(&agent).await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_chat_started_from_outside_answers_and_reads_back_with_no_client() {
    let Some((host, control)) = start_host().await else {
        return;
    };

    let started = control
        .start(StartThread {
            title: Some("Fix flaky login test".to_string()),
            ..start("Troupe worker: fix the flaky login test")
        })
        .await
        .expect("the chat starts");
    assert_eq!(started.agent_id, AGENT);
    let chat = SessionId(started.thread_id.clone());
    let records = turns_ended(&host, &chat, 1).await;
    assert_eq!(
        texts(&records, "user_prompt"),
        vec!["Troupe worker: fix the flaky login test"]
    );

    let metadata = host.persistence.metadata(&chat.0).unwrap();
    assert_eq!(metadata.project_id.as_deref(), Some(PROJECT));
    assert_eq!(
        metadata.started_by, None,
        "an ordinary chat, not a worker chat"
    );
    assert_eq!(metadata.title.as_deref(), Some("Fix flaky login test"));

    let report = control
        .status(started.thread_id.clone(), Some(Duration::from_secs(10)))
        .await
        .expect("the status reads");
    assert_eq!(report.status, ThreadStatus::Idle);
    assert_eq!(report.title.as_deref(), Some("Fix flaky login test"));
    assert!(
        report
            .last_reply
            .as_deref()
            .is_some_and(|reply| reply.contains("config_dir=")),
        "the status carries the newest reply: {report:?}"
    );

    control
        .send(
            started.thread_id.clone(),
            "Troupe worker: also run the e2e suite".to_string(),
        )
        .await
        .expect("a follow-up reaches the idle chat");
    let records = turns_ended(&host, &chat, 2).await;
    assert_eq!(
        texts(&records, "user_prompt"),
        vec![
            "Troupe worker: fix the flaky login test",
            "Troupe worker: also run the e2e suite"
        ]
    );

    let listed = control
        .list_threads(Some(PROJECT.to_string()), None)
        .await
        .expect("the chats list");
    let row = listed
        .iter()
        .find(|thread| thread.thread_id == started.thread_id)
        .expect("the new chat is listed");
    assert_eq!(row.project_id.as_deref(), Some(PROJECT));

    let page = control
        .read(started.thread_id.clone(), None, None)
        .await
        .expect("the transcript reads");
    assert!(
        page.text.contains("Troupe worker: also run the e2e suite"),
        "{}",
        page.text
    );
    assert!(page.total >= 2);

    // The next chat in the project needs no agent: it reuses the newest one's.
    let second = control
        .start(StartThread {
            agent_id: None,
            ..start("Troupe worker: draft release notes")
        })
        .await
        .expect("the default agent is the saved config of the newest chat");
    assert_eq!(second.agent_id, AGENT);
    kill_all(&host).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_start_names_what_was_wrong_before_any_agent_starts() {
    let Some((host, control)) = start_host().await else {
        return;
    };
    let agents_before = host.acp.list_agents().len();

    let unknown_project = control
        .start(StartThread {
            project_id: "nope".to_string(),
            ..start("hello")
        })
        .await;
    assert_eq!(
        unknown_project,
        Err(ThreadControlError::UnknownProject("nope".to_string()))
    );

    let unknown_agent = control
        .start(StartThread {
            agent_id: Some("ghost".to_string()),
            ..start("hello")
        })
        .await;
    assert_eq!(
        unknown_agent,
        Err(ThreadControlError::UnknownAgent("ghost".to_string()))
    );

    let empty = control.start(start("   ")).await;
    assert_eq!(empty, Err(ThreadControlError::EmptyPrompt));

    let no_chat_yet = control
        .start(StartThread {
            agent_id: None,
            ..start("hello")
        })
        .await;
    assert_eq!(
        no_chat_yet,
        Err(ThreadControlError::NoAgent(PROJECT.to_string()))
    );

    let missing = control.send("missing".to_string(), "hi".to_string()).await;
    assert_eq!(
        missing,
        Err(ThreadControlError::UnknownThread("missing".to_string()))
    );
    assert_eq!(
        host.acp.list_agents().len(),
        agents_before,
        "no agent was started"
    );
    kill_all(&host).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn reopening_a_stopped_chat_started_here_takes_a_running_place_first() {
    let Some((host, control)) = start_host().await else {
        return;
    };
    let started = control
        .start(start("Troupe worker: first"))
        .await
        .expect("the chat starts");
    let chat = SessionId(started.thread_id.clone());
    turns_ended(&host, &chat, 1).await;
    // The registry entry the shared spawn path saves; this fixture has no
    // installed automation service.
    crate::automation::agents::AgentRegistry::open(
        host.state().join(crate::automation::agents::FILE_NAME),
    )
    .record(&host.acp.launch_recipe(&chat).unwrap().launch.config);
    let agent = host.acp.launch_recipe(&chat).unwrap().agent_id;
    host.acp.kill(&agent).await.unwrap();
    assert!(host.acp.list_agents().is_empty());

    // A host restart forgets which chats were started here; the reopen
    // still counts.
    control.origin.lock().clear();
    // Every running place is taken: the stopped chat is not reopened.
    let mut held = Vec::new();
    for _ in 0..super::MAX_RUNNING_THREADS {
        held.push(control.reserve_running(&host.acp).await.unwrap());
    }
    assert_eq!(
        control
            .send(
                started.thread_id.clone(),
                "Troupe worker: again".to_string()
            )
            .await,
        Err(ThreadControlError::TooManyRunning)
    );
    assert!(
        host.acp.list_agents().is_empty(),
        "no agent starts past the cap"
    );

    held.clear();
    control
        .send(
            started.thread_id.clone(),
            "Troupe worker: again".to_string(),
        )
        .await
        .expect("a free place reopens the chat");
    assert!(
        control.started.lock().contains(&chat),
        "the reopened chat counts while it runs"
    );
    let records = turns_ended(&host, &chat, 2).await;
    assert_eq!(
        texts(&records, "user_prompt"),
        vec!["Troupe worker: first", "Troupe worker: again"]
    );
    kill_all(&host).await;
}
