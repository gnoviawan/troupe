//! A stop reaches every run below the stopped one (#3312).

use std::time::Duration;

use tokio_util::sync::CancellationToken;

use super::*;
use crate::acp::config::{AgentId, SessionId};
use crate::acp::orchestrator::engine::engine_tests::{
    engine_test, refusal_engine, request, seeded_run, wait_settled, EngineTest, CHAT,
};
use crate::acp::orchestrator::run::{CallerRef, RunBody, RunEnd, RunState, StartError, Starting};
use crate::acp::orchestrator::tasks::{TaskSpec, TaskState};
use crate::acp::subagents::SubagentWorkspaceMode;

/// The agent and session of a seeded run, as the caller of its tools.
fn caller_of(session: &str) -> CallerRef {
    CallerRef {
        agent: AgentId("agent-seeded".to_string()),
        session: SessionId(session.to_string()),
    }
}

/// Seed a live run `session` started by the run `parent`.
fn seeded_below(test: &EngineTest, session: &str, parent: &RunId, depth: u8) -> RunId {
    let run = seeded_run(&test.engine, session, depth);
    let mut ledger = test.engine.ledger.lock();
    let parent_session = ledger.runs[parent].session_id.clone().expect("a session");
    let entry = ledger.runs.get_mut(&run).expect("seeded");
    entry.parent_run = Some(parent.clone());
    entry.parent_session_id = parent_session.0;
    run
}

fn set_body(test: &EngineTest, run: &RunId, body: RunBody) {
    let mut ledger = test.engine.ledger.lock();
    ledger.runs.get_mut(run).expect("seeded").body = body;
}

fn ended(end: RunEnd) -> RunBody {
    RunBody::Settled { end, at_ms: 1 }
}

fn told_to_stop(test: &EngineTest, run: &RunId) -> bool {
    let ledger = test.engine.ledger.lock();
    matches!(ledger.runs[run].body, RunBody::Stopping { .. })
}

/// A start in flight under `parent`, before its run is in the ledger.
fn starting_below(test: &EngineTest, parent: &RunId) -> CancellationToken {
    let cancel = CancellationToken::new();
    test.engine.ledger.lock().starting.insert(
        RunId::mint(),
        Starting {
            root: CHAT.to_string(),
            parent_agent: AgentId("agent-parent".to_string()),
            parent_run: Some(parent.clone()),
            work: Default::default(),
            cancel: cancel.clone(),
        },
    );
    cancel
}

#[tokio::test]
async fn a_stop_reaches_every_depth_and_no_sibling() {
    let test = refusal_engine();
    let top = seeded_run(&test.engine, "top", 1);
    let child = seeded_below(&test, "child", &top, 2);
    let grandchild = seeded_below(&test, "grandchild", &child, 3);
    // Ended on its own, with a child of its own still working.
    let done = seeded_below(&test, "done", &top, 2);
    let left_behind = seeded_below(&test, "left-behind", &done, 3);
    set_body(&test, &done, ended(RunEnd::Completed));
    let sibling = seeded_run(&test.engine, "sibling", 1);
    let nephew = seeded_below(&test, "nephew", &sibling, 2);

    let outcome = test.engine.stop_from_ui(CHAT, top.as_str()).await;

    assert_eq!(outcome, Some(Ok(StopOutcome::Sent)));
    for run in [&top, &child, &grandchild, &left_behind] {
        assert!(told_to_stop(&test, run));
    }
    for run in [&sibling, &nephew] {
        assert!(!told_to_stop(&test, run));
    }
}

#[tokio::test]
async fn a_stop_by_the_parent_agent_reaches_down_too() {
    let test = refusal_engine();
    let top = seeded_run(&test.engine, "top", 1);
    let child = seeded_below(&test, "child", &top, 2);
    let outcome = test.engine.stop(test.caller.clone(), top).await;
    assert_eq!(outcome, Ok(StopOutcome::Sent));
    assert!(told_to_stop(&test, &child));
}

#[tokio::test]
async fn stopping_a_run_that_already_ended_stops_nothing() {
    let test = refusal_engine();
    let top = seeded_run(&test.engine, "top", 1);
    let child = seeded_below(&test, "child", &top, 2);
    set_body(&test, &top, ended(RunEnd::Completed));
    let outcome = test.engine.stop_from_ui(CHAT, top.as_str()).await;
    assert_eq!(outcome, Some(Ok(StopOutcome::AlreadyEnded)));
    assert!(!told_to_stop(&test, &child));
}

#[tokio::test]
async fn a_stop_cancels_the_starts_below_and_refuses_new_ones() {
    let test = refusal_engine();
    let top = seeded_run(&test.engine, "top", 1);
    let child = seeded_below(&test, "child", &top, 2);
    let below_top = starting_below(&test, &top);
    let below_child = starting_below(&test, &child);
    let sibling = seeded_run(&test.engine, "sibling", 1);
    let elsewhere = starting_below(&test, &sibling);

    let _ = test.engine.stop_from_ui(CHAT, top.as_str()).await;

    assert!(below_top.is_cancelled());
    assert!(below_child.is_cancelled());
    assert!(!elsewhere.is_cancelled());
    let mut settings = test.engine.settings_view();
    settings.max_depth = 4;
    settings.max_running = 8;
    test.engine.set_settings(settings).expect("settings");
    for stopped in ["top", "child"] {
        let started = test.engine.start(caller_of(stopped), request("x")).await;
        assert_eq!(started, Err(StartError::CallerStopped), "{stopped}");
    }
}

#[tokio::test]
async fn a_stop_cancels_the_runs_below_that_wait_to_resume() {
    let test = refusal_engine();
    let top = seeded_run(&test.engine, "top", 1);
    let child = seeded_below(&test, "child", &top, 2);
    for run in [&top, &child] {
        set_body(&test, run, ended(RunEnd::Interrupted));
    }
    let outcome = test.engine.stop_from_ui(CHAT, top.as_str()).await;
    assert_eq!(outcome, Some(Ok(StopOutcome::Sent)));
    let ledger = test.engine.ledger.lock();
    for run in [&top, &child] {
        assert_eq!(ledger.runs[run].state(), RunState::Cancelled);
    }
}

#[tokio::test]
async fn a_stop_cancels_the_waiting_tasks_of_the_stopped_runs() {
    let test = refusal_engine();
    let top = seeded_run(&test.engine, "top", 1);
    let _child = seeded_below(&test, "child", &top, 2);
    let spec = |key: &str, depends_on: &[&str]| TaskSpec {
        key: key.to_string(),
        title: key.to_string(),
        task: "work".to_string(),
        agent: "mock-sub".to_string(),
        workspace: SubagentWorkspaceMode::Shared,
        model: None,
        depends_on: depends_on.iter().map(|key| (*key).to_string()).collect(),
    };
    {
        let mut graphs = test.engine.task_graphs.lock();
        let graph = graphs.entry(CHAT.to_string()).or_default();
        let below = vec![spec("queued", &[]), spec("waiting", &["queued"])];
        graph.add_tasks(caller_of("child"), below).expect("tasks");
        graph
            .add_tasks(test.caller.clone(), vec![spec("chat", &[])])
            .expect("tasks");
        graph.ready();
    }

    let _ = test.engine.stop_from_ui(CHAT, top.as_str()).await;

    let states: Vec<TaskState> = test
        .engine
        .list_tasks(&test.caller)
        .iter()
        .map(|task| task.state)
        .collect();
    use TaskState::{Cancelled, Queued};
    assert_eq!(states, [Cancelled, Cancelled, Queued]);
}

/// More ended runs than a chat keeps: the link to a working run stays.
#[tokio::test]
async fn an_ended_run_with_a_working_child_is_kept() {
    let test = refusal_engine();
    let top = seeded_run(&test.engine, "top", 1);
    let done = seeded_below(&test, "done", &top, 2);
    let left_behind = seeded_below(&test, "left-behind", &done, 3);
    set_body(&test, &done, ended(RunEnd::Completed));
    for n in 0..80 {
        let run = seeded_run(&test.engine, &format!("old-{n}"), 1);
        set_body(
            &test,
            &run,
            RunBody::Settled {
                end: RunEnd::Completed,
                at_ms: 100 + n,
            },
        );
    }
    test.engine.ledger.lock().evict_settled(CHAT);
    assert!(test.engine.ledger.lock().runs.len() < 75, "others go");
    let _ = test.engine.stop_from_ui(CHAT, top.as_str()).await;
    assert!(told_to_stop(&test, &left_behind));
}

/// With real child processes: each settles as stopped and frees its slot.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_stopped_run_and_its_child_both_settle_as_stopped() {
    let Some(test) = engine_test("hang") else {
        return;
    };
    let _serial = crate::acp::manager::real_loop_tests::TIMEOUT_TEST_LOCK
        .lock()
        .await;
    let (engine, caller) = (test.engine.clone(), test.caller.clone());
    let start = || engine.start(caller.clone(), request("hang"));
    let top = start().await.expect("starts").run;
    let child = start().await.expect("starts").run;
    let sibling = start().await.expect("starts").run;
    // The mock agent calls no tools, so the test makes one the other's child.
    let entry = |run: &RunId, parent: Option<RunId>| {
        engine.ledger.lock().runs.get_mut(run).unwrap().parent_run = parent;
    };
    entry(&child, Some(top.clone()));

    let outcome = engine.stop(caller.clone(), top.clone()).await;

    assert_eq!(outcome, Ok(StopOutcome::Sent));
    for run in [&top, &child] {
        let settled = wait_settled(&engine, &caller, run).await;
        assert_eq!(settled.state, RunState::Cancelled);
    }
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(
        engine.ledger.lock().live_runs_of_root(CHAT),
        std::slice::from_ref(&sibling)
    );
    let _ = engine.stop(caller.clone(), sibling.clone()).await;
    wait_settled(&engine, &caller, &sibling).await;
}
