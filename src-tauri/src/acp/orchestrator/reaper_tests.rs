#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Issue #2222: the idle reaper keeps a parent agent while orchestrated
//! sub-agent runs it parents have not settled, and its idle window restarts
//! when the last run settles. Driven through the real engine, the real
//! manager probe merge and the real reaper sweep, over the reaper's fake
//! parent driver.

use std::collections::HashSet;
use std::sync::Arc;
use std::time::{Duration, Instant};

use tokio::runtime::Handle;

use crate::acp::config::{AgentId, SessionId};
use crate::acp::manager::AcpManager;
use crate::acp::orchestrator::engine::OrchestratorEngine;
use crate::acp::orchestrator::run::{ChildRun, RunBody, RunCapture, RunEnd, RunId};
use crate::acp::subagents::{SubagentAgent, SubagentWorkspace, SubagentWorkspaceMode};
use crate::web::agent_reaper::reap_idle_agents;

const PARENT: &str = "agent-parent-2222";
const CHAT: &str = "chat-2222";
const WINDOW: Duration = Duration::from_secs(30);

struct Harness {
    manager: Arc<AcpManager>,
    engine: Arc<OrchestratorEngine>,
    record: Arc<crate::acp::manager::ReapRecord>,
    _data: tempfile::TempDir,
}

/// A parent whose own last activity is an hour old, under an engine that
/// reports to the manager the way `orchestrator::install` wires it.
fn harness() -> Harness {
    let data = tempfile::tempdir().expect("tempdir");
    let manager = Arc::new(AcpManager::new(vec![]));
    let record = manager.install_test_agent_with_reap_state(
        AgentId(PARENT.to_string()),
        HashSet::from([CHAT.to_string()]),
        false,
        false,
    );
    record.activity.lock().last_active_at = Instant::now()
        .checked_sub(Duration::from_secs(3600))
        .expect("monotonic clock far enough from its origin");
    let engine = Arc::new(OrchestratorEngine::new(
        Arc::clone(&manager),
        data.path().to_path_buf(),
        None,
        Handle::current(),
    ));
    engine.attach_activity_source();
    Harness {
        manager,
        engine,
        record,
        _data: data,
    }
}

fn seed_run(engine: &OrchestratorEngine, body: impl FnOnce(&RunId) -> RunBody) -> RunId {
    let run = RunId::mint();
    let child = format!("agent-child-{}", run.as_str());
    let entry = ChildRun {
        run: run.clone(),
        root: CHAT.to_string(),
        parent_agent: AgentId(PARENT.to_string()),
        parent_session_id: CHAT.to_string(),
        parent_run: None,
        depth: 1,
        identity: SubagentAgent {
            name: "worker".to_string(),
            config_id: None,
            agent_id: child,
        },
        profile_id: "mock-sub".to_string(),
        execution_policy: None,
        child_cwd: "/tmp".to_string(),
        session_id: Some(SessionId(format!("child-sess-{}", run.as_str()))),
        title: "long build".to_string(),
        task: "do the work".to_string(),
        model: None,
        created_ms: 1,
        workspace: SubagentWorkspace {
            mode: SubagentWorkspaceMode::Shared,
            path: None,
            branch: None,
            base: None,
            diff_stat: None,
        },
        base_commit: None,
        work: Default::default(),
        body: body(&run),
        stop_origin: None,
        result: None,
        waiters: Vec::new(),
        capture: Arc::new(RunCapture::default()),
        queued_prompts: std::collections::VecDeque::new(),
        durability: Default::default(),
    };
    engine.ledger.lock().insert(entry);
    run
}

fn live(run: &RunId, awaiting_permission: bool) -> RunBody {
    RunBody::Live {
        child_agent: AgentId(format!("agent-child-{}", run.as_str())),
        session: SessionId(format!("child-sess-{}", run.as_str())),
        awaiting_permission,
    }
}

async fn assert_kept(h: &Harness, now: Instant, why: &str) {
    let reaped = reap_idle_agents(&h.manager, now, WINDOW).await;
    assert!(reaped.is_empty(), "{why}: the parent must be kept");
    assert_eq!(h.manager.list_agents(), vec![AgentId(PARENT.to_string())]);
    tokio::time::sleep(Duration::from_millis(10)).await;
    assert!(!*h.record.shut_down.lock(), "{why}: no Shutdown sent");
}

/// Every unsettled run state keeps the parent however stale its own stamp:
/// running, awaiting an approval, spawning, stopping and settling.
#[tokio::test]
async fn reaper_keeps_a_parent_with_an_unsettled_orchestrated_run() {
    type Body = fn(&RunId) -> RunBody;
    let cases: [(&str, Body); 5] = [
        ("running", |run| live(run, false)),
        ("requires action", |run| live(run, true)),
        ("spawning", |run| RunBody::Spawning {
            child_agent: AgentId(format!("agent-child-{}", run.as_str())),
        }),
        ("stopping", |run| RunBody::Stopping {
            child_agent: AgentId(format!("agent-child-{}", run.as_str())),
            session: SessionId("child-sess".to_string()),
            since_ms: 1,
        }),
        ("settling", |run| RunBody::Settling {
            child_agent: AgentId(format!("agent-child-{}", run.as_str())),
            session: SessionId("child-sess".to_string()),
        }),
    ];
    for (name, body) in cases {
        let h = harness();
        seed_run(&h.engine, body);
        let activity = h
            .manager
            .agent_activity(&AgentId(PARENT.to_string()))
            .await
            .expect("probe");
        assert_eq!(activity.running_orchestrated_runs, 1, "{name}");
        assert_kept(&h, Instant::now() + Duration::from_secs(3600), name).await;
    }
}

/// A start still in flight (no run yet) holds the parent too.
#[tokio::test]
async fn reaper_keeps_a_parent_with_a_start_in_flight() {
    let h = harness();
    h.engine.ledger.lock().starting.insert(
        RunId::mint(),
        crate::acp::orchestrator::run::Starting {
            root: CHAT.to_string(),
            parent_agent: AgentId(PARENT.to_string()),
            parent_run: None,
            work: Default::default(),
            cancel: tokio_util::sync::CancellationToken::new(),
        },
    );
    assert_kept(&h, Instant::now() + Duration::from_secs(3600), "starting").await;
}

/// Once the last run settles the parent gets a whole fresh window (the
/// settle refreshes its stamp), and is reaped only after that window.
#[tokio::test]
async fn reaper_reaps_the_parent_a_full_window_after_its_runs_settle() {
    let h = harness();
    let run = seed_run(&h.engine, |run| live(run, false));
    assert_kept(&h, Instant::now(), "while the run is live").await;

    // A child event is the parent's sign of life.
    let before_event = Instant::now();
    h.engine.note_permission(&run, false);
    let activity = h
        .manager
        .agent_activity(&AgentId(PARENT.to_string()))
        .await
        .expect("probe");
    assert!(
        activity.last_active_at >= before_event,
        "a child event refreshes the parent's last_active_at"
    );

    h.engine.finish(&run, RunEnd::Completed).await;
    let settled_at = Instant::now();
    let activity = h
        .manager
        .agent_activity(&AgentId(PARENT.to_string()))
        .await
        .expect("probe");
    assert_eq!(activity.running_orchestrated_runs, 0, "the run settled");

    // Right after the settle the parent's own stamp is an hour old, but the
    // settle restarted its window.
    assert_kept(&h, settled_at, "just after the settle").await;
    assert_kept(
        &h,
        settled_at + WINDOW - Duration::from_secs(5),
        "inside the window after the settle",
    )
    .await;

    let reaped = reap_idle_agents(&h.manager, settled_at + WINDOW, WINDOW).await;
    assert_eq!(reaped, vec![AgentId(PARENT.to_string())]);
    assert!(h.manager.list_agents().is_empty());
}
