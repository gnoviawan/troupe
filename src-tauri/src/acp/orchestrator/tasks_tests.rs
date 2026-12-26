#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The pure task-graph state machine, with literal transition order and prompt text.

use super::*;
use crate::acp::config::{AgentId, SessionId};
use crate::acp::orchestrator::run::StartRequest;
use crate::acp::orchestrator::wake::{format_wake_prompt, WakeNotice, WakeRun};
use crate::acp::orchestrator::{OrchestratorEngine, RunState, WaitOutcome};

fn caller() -> CallerRef {
    CallerRef {
        agent: AgentId("agent-parent".to_string()),
        session: SessionId("chat-1".to_string()),
    }
}

fn spec(key: &str, depends_on: &[&str]) -> TaskSpec {
    TaskSpec {
        key: key.to_string(),
        title: format!("Task {key}"),
        task: format!("do {key}"),
        agent: "mock-sub".to_string(),
        workspace: SubagentWorkspaceMode::Shared,
        model: None,
        depends_on: depends_on.iter().map(|dep| dep.to_string()).collect(),
    }
}

fn titles(effects: &[TaskEffect]) -> Vec<String> {
    effects.iter().map(|effect| effect.title.clone()).collect()
}

fn completed(result: &str) -> TaskRunOutcome {
    TaskRunOutcome::Completed {
        result: Some(result.to_string()),
        at_ms: 10,
    }
}

fn diamond() -> (TaskGraph, Vec<TaskId>) {
    let mut graph = TaskGraph::default();
    let ids = graph
        .add_tasks(
            caller(),
            vec![
                spec("a", &[]),
                spec("b", &["a"]),
                spec("c", &["a"]),
                spec("d", &["b", "c"]),
            ],
        )
        .expect("diamond graph");
    (graph, ids)
}

#[test]
fn a_diamond_starts_dependents_only_after_every_dependency_succeeds() {
    let (mut graph, ids) = diamond();
    let ready = graph.ready();
    assert_eq!(titles(&ready), vec!["Task a"]);
    assert_eq!(graph.snapshot(&ids[1]).unwrap().state, TaskState::Waiting);
    assert_eq!(graph.snapshot(&ids[2]).unwrap().state, TaskState::Waiting);
    assert_eq!(graph.snapshot(&ids[3]).unwrap().state, TaskState::Waiting);

    let run_a = RunId("sub-a".to_string());
    assert!(graph.mark_running(&ids[0], run_a.clone()));
    assert!(
        graph.ready().is_empty(),
        "the claimed start is not duplicated"
    );
    let effects = graph.on_run_settled(&run_a, completed("alpha"));
    assert!(effects.changed);
    assert_eq!(titles(&effects.ready), vec!["Task b", "Task c"]);
    assert_eq!(effects.blocked, Vec::new());
    assert_eq!(graph.snapshot(&ids[3]).unwrap().state, TaskState::Waiting);

    let run_b = RunId("sub-b".to_string());
    let run_c = RunId("sub-c".to_string());
    assert!(graph.mark_running(&ids[1], run_b.clone()));
    assert!(graph.mark_running(&ids[2], run_c.clone()));
    let effects = graph.on_run_settled(&run_b, completed("bravo"));
    assert!(effects.ready.is_empty(), "d still waits for c");
    assert_eq!(graph.snapshot(&ids[3]).unwrap().state, TaskState::Waiting);
    let effects = graph.on_run_settled(&run_c, completed("charlie"));
    assert_eq!(titles(&effects.ready), vec!["Task d"]);
    assert_eq!(graph.snapshot(&ids[3]).unwrap().state, TaskState::Queued);
    assert_eq!((effects.succeeded, effects.total), (3, 4));
}

#[test]
fn a_failed_dependency_blocks_dependents_but_not_independent_tasks() {
    let (mut graph, ids) = diamond();
    assert_eq!(titles(&graph.ready()), vec!["Task a"]);
    let run_a = RunId("sub-a".to_string());
    assert!(graph.mark_running(&ids[0], run_a.clone()));
    graph.on_run_settled(&run_a, completed("alpha"));
    let run_b = RunId("sub-b".to_string());
    let run_c = RunId("sub-c".to_string());
    assert!(graph.mark_running(&ids[1], run_b.clone()));
    assert!(graph.mark_running(&ids[2], run_c.clone()));

    let effects = graph.on_run_settled(&run_b, TaskRunOutcome::Failed { at_ms: 20 });
    assert_eq!(titles(&effects.blocked), vec!["Task d"]);
    assert_eq!(graph.snapshot(&ids[1]).unwrap().state, TaskState::Failed);
    assert_eq!(graph.snapshot(&ids[2]).unwrap().state, TaskState::Running);
    assert_eq!(graph.snapshot(&ids[3]).unwrap().state, TaskState::Blocked);
    assert!(
        effects.ready.is_empty(),
        "a blocked dependent is never started"
    );

    let late = graph
        .add_tasks(caller(), vec![spec("e", &["b"])])
        .expect("a task on a failed dependency is accepted");
    assert_eq!(graph.snapshot(&late[0]).unwrap().state, TaskState::Blocked);
    assert!(graph.ready().is_empty());
}

#[test]
fn cancelling_a_running_task_cascades_to_transitive_dependents() {
    let mut graph = TaskGraph::default();
    let ids = graph
        .add_tasks(
            caller(),
            vec![
                spec("a", &[]),
                spec("b", &["a"]),
                spec("c", &["b"]),
                spec("d", &["c"]),
            ],
        )
        .expect("chain");
    let run_a = RunId("sub-a".to_string());
    graph.ready();
    graph.mark_running(&ids[0], run_a.clone());

    let cancellation = graph.cancel(&ids[0], 30).expect("cancel");
    assert_eq!(cancellation.outcome, TaskCancelOutcome::StopRequested);
    assert_eq!(cancellation.run, Some(run_a));
    assert_eq!(
        titles(&cancellation.blocked),
        vec!["Task b", "Task c", "Task d"]
    );
    assert_eq!(graph.snapshot(&ids[0]).unwrap().state, TaskState::Cancelled);
    assert_eq!(graph.snapshot(&ids[3]).unwrap().state, TaskState::Blocked);

    let again = graph.cancel(&ids[0], 31).expect("convergent cancel");
    assert_eq!(again.outcome, TaskCancelOutcome::AlreadyEnded);
    assert!(again.blocked.is_empty());
}

#[test]
fn unknown_dependencies_cycles_and_the_unsettled_cap_are_refused() {
    let mut graph = TaskGraph::default();
    assert_eq!(
        graph.add_tasks(caller(), vec![spec("a", &["missing"])]),
        Err(TaskGraphError::UnknownDependency("missing".to_string()))
    );
    assert_eq!(
        graph.add_tasks(caller(), vec![spec("x", &["y"]), spec("y", &["x"])]),
        Err(TaskGraphError::Cycle)
    );
    assert_eq!(
        graph.add_tasks(caller(), vec![spec("x", &["x"])]),
        Err(TaskGraphError::Cycle)
    );

    let many = (0..33)
        .map(|index| {
            let key = format!("t{index}");
            TaskSpec {
                key: key.clone(),
                title: key.clone(),
                task: key,
                agent: "mock-sub".to_string(),
                workspace: SubagentWorkspaceMode::Shared,
                model: None,
                depends_on: Vec::new(),
            }
        })
        .collect::<Vec<_>>();
    assert_eq!(
        graph.add_tasks(caller(), many),
        Err(TaskGraphError::TooMany { max: 32 })
    );
}

#[test]
fn a_parked_queued_task_stays_queued_until_the_next_settle_claims_it() {
    let mut graph = TaskGraph::default();
    let ids = graph
        .add_tasks(caller(), vec![spec("a", &[]), spec("b", &[])])
        .expect("batch");
    let ready = graph.ready();
    assert_eq!(titles(&ready), vec!["Task a", "Task b"]);
    let run_a = RunId("sub-a".to_string());
    assert!(graph.mark_running(&ids[0], run_a.clone()));
    assert_eq!(graph.snapshot(&ids[1]).unwrap().state, TaskState::Queued);
    assert_eq!(graph.snapshot(&ids[1]).unwrap().subagent_id, None);
    assert!(
        graph.ready().is_empty(),
        "already claimed work is not duplicated while a runs"
    );

    let effects = graph.on_run_settled(&run_a, completed("alpha"));
    assert_eq!(titles(&effects.ready), vec!["Task b"]);
}

#[test]
fn fail_queued_marks_task_failed_and_blocks_dependents() {
    let (mut graph, ids) = diamond();
    assert_eq!(titles(&graph.ready()), vec!["Task a"]);
    graph.fail_queued(&ids[0], 42);
    assert_eq!(graph.snapshot(&ids[0]).unwrap().state, TaskState::Failed);
    assert_eq!(graph.snapshot(&ids[0]).unwrap().ended_at, Some(42));
    for dep in &ids[1..] {
        assert_eq!(graph.snapshot(dep).unwrap().state, TaskState::Blocked);
    }
    assert!(graph.ready().is_empty());
}

#[test]
fn a_dependent_prompt_carries_each_dependency_result_tail_capped() {
    let mut graph = TaskGraph::default();
    let ids = graph
        .add_tasks(caller(), vec![spec("a", &[])])
        .expect("dependency");
    graph.ready();
    let run_a = RunId("sub-a".to_string());
    graph.mark_running(&ids[0], run_a.clone());
    graph.on_run_settled(&run_a, completed("alpha result"));
    let ids = graph
        .add_tasks(caller(), vec![spec("b", &["a"])])
        .expect("dependent");
    let ready = graph.ready();
    assert_eq!(ready.len(), 1);
    let plan = graph.plan(&ids[0]).expect("queued dependent plans");
    assert_eq!(
        plan.request.task,
        "do b\n\nResults of the tasks this depends on:\n\n## Task a\nalpha result"
    );

    let long = format!("{}{}", "x".repeat(4_100), "TAIL");
    let mut graph = TaskGraph::default();
    let ids = graph.add_tasks(caller(), vec![spec("a", &[])]).unwrap();
    graph.ready();
    let run_a = RunId("sub-long".to_string());
    graph.mark_running(&ids[0], run_a.clone());
    graph.on_run_settled(
        &run_a,
        TaskRunOutcome::Completed {
            result: Some(long),
            at_ms: 11,
        },
    );
    let ids = graph.add_tasks(caller(), vec![spec("b", &["a"])]).unwrap();
    graph.ready();
    let prompt = graph.plan(&ids[0]).unwrap().request.task;
    assert!(prompt.contains("[Truncated to the last 4000 characters.]"));
    assert!(prompt.ends_with("TAIL"));
    assert!(!prompt.contains(&"x".repeat(4_101)));
}

#[test]
fn the_wake_line_names_progress_starting_and_blocked_tasks() {
    assert_eq!(
        task_graph_line(
            3,
            5,
            &["Task b".to_string(), "Task c".to_string()],
            &["Task d".to_string()],
        ),
        "Task graph: 3 of 5 succeeded; starting: Task b, Task c; blocked: Task d."
    );

    let notice = WakeNotice::Settled {
        run: WakeRun {
            run_id: RunId("sub-a".to_string()),
            title: "Task a".to_string(),
            agent_name: "Mock Sub".to_string(),
            agent_id: "agent-child".to_string(),
            config_id: None,
            work: Default::default(),
        },
        state: RunState::Completed,
        result: Some("alpha".to_string()),
        error: None,
        workspace: None,
        graph_line: Some(
            "Task graph: 3 of 5 succeeded; starting: Task b, Task c; blocked: Task d.".to_string(),
        ),
        owed: None,
    };
    let prompt = format_wake_prompt(&[notice]);
    assert!(
        prompt.contains("Task graph: 3 of 5 succeeded; starting: Task b, Task c; blocked: Task d."),
        "{prompt}"
    );
}

const HANGING_CHILD: &str = r#"
import json, sys

def send(obj):
    sys.stdout.write(json.dumps(obj) + "\n")
    sys.stdout.flush()

hung = None
for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    msg = json.loads(line)
    method, rid = msg.get("method"), msg.get("id")
    if method == "initialize":
        send({"jsonrpc": "2.0", "id": rid, "result": {
            "protocolVersion": 1, "agentCapabilities": {}, "authMethods": []}})
    elif method == "session/new":
        send({"jsonrpc": "2.0", "id": rid, "result": {"sessionId": "child-1"}})
    elif method == "session/prompt":
        hung = rid
    elif method == "session/cancel" and hung is not None:
        send({"jsonrpc": "2.0", "id": hung, "result": {"stopReason": "cancelled"}})
        hung = None
"#;

struct CapacityHarness {
    engine: std::sync::Arc<OrchestratorEngine>,
    caller: CallerRef,
    _data: tempfile::TempDir,
    _cwd: tempfile::TempDir,
}

fn capacity_harness() -> Option<CapacityHarness> {
    let python = match crate::acp::manager::real_loop_tests::find_python() {
        Some(python) => python,
        None if std::env::var(crate::acp::manager::real_loop_tests::SKIP_ENV).as_deref()
            == Ok("1") =>
        {
            return None;
        }
        None => panic!("this test needs `python3` (or `python`) on PATH"),
    };
    let data = tempfile::tempdir().expect("data dir");
    let cwd = tempfile::tempdir().expect("cwd dir");
    let script = cwd.path().join("child.py");
    std::fs::write(&script, HANGING_CHILD).expect("script");
    let agent = crate::acp::config::AgentConfig {
        config_id: Some("mock-sub".to_string()),
        name: "Mock Sub".to_string(),
        command: python.to_string(),
        args: vec!["-u".to_string(), script.to_string_lossy().into_owned()],
        env: std::collections::HashMap::new(),
        allow_terminal: false,
    };
    std::fs::write(
        data.path().join(crate::automation::agents::FILE_NAME),
        serde_json::json!({"schema_version": 1, "agents": {"mock-sub": agent}}).to_string(),
    )
    .expect("registry");
    let manager = std::sync::Arc::new(crate::acp::manager::AcpManager::new(Vec::new()));
    let parent = AgentId("agent-parent".to_string());
    manager.install_test_agent_with_session_roots(
        parent.clone(),
        vec![("chat-1".to_string(), cwd.path().to_path_buf(), false)],
    );
    let engine = std::sync::Arc::new(OrchestratorEngine::new(
        manager,
        data.path().to_path_buf(),
        None,
        tokio::runtime::Handle::current(),
    ));
    Some(CapacityHarness {
        engine,
        caller: CallerRef {
            agent: parent,
            session: SessionId("chat-1".to_string()),
        },
        _data: data,
        _cwd: cwd,
    })
}

fn hanging_start() -> StartRequest {
    StartRequest {
        agent: "mock-sub".to_string(),
        task: "hang".to_string(),
        workspace: SubagentWorkspaceMode::Shared,
        title: Some("blocker".to_string()),
        model: None,
    }
}

fn hanging_spec(key: &str) -> TaskSpec {
    TaskSpec {
        task: "hang".to_string(),
        ..spec(key, &[])
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn engine_capacity_queues_graph_tasks_and_starts_one_when_a_run_settles() {
    let Some(harness) = capacity_harness() else {
        return;
    };
    let _serial = crate::acp::manager::real_loop_tests::TIMEOUT_TEST_LOCK
        .lock()
        .await;
    let engine = harness.engine.clone();
    engine
        .update_settings(|settings| {
            settings.max_running = 1;
        })
        .expect("settings");
    let blocker = engine
        .start(harness.caller.clone(), hanging_start())
        .await
        .expect("blocker starts");

    let created = engine
        .create_tasks(
            harness.caller.clone(),
            vec![hanging_spec("a"), hanging_spec("b")],
        )
        .await
        .expect("graph batch is valid even at capacity");
    assert_eq!(created.len(), 2);
    assert!(
        created
            .iter()
            .all(|task| task.state == TaskState::Queued && task.subagent_id.is_none()),
        "capacity leaves both tasks queued: {created:?}"
    );

    engine
        .stop(harness.caller.clone(), blocker.run.clone())
        .await
        .expect("blocker stop");
    let outcome = engine
        .wait(
            harness.caller.clone(),
            blocker.run,
            std::time::Duration::from_secs(30),
        )
        .await
        .expect("blocker wait");
    assert!(matches!(outcome, WaitOutcome::Settled(_)));

    let mut states = Vec::new();
    for _ in 0..200 {
        states = engine
            .list_tasks(&harness.caller)
            .into_iter()
            .map(|task| task.state)
            .collect::<Vec<_>>();
        if states.contains(&TaskState::Running) {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    assert_eq!(
        states,
        vec![TaskState::Running, TaskState::Queued],
        "one slot starts one graph task and keeps the other queued"
    );
    engine.chat_closed("chat-1").await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn engine_capacity_never_marks_excess_queued_tasks_running() {
    let Some(harness) = capacity_harness() else {
        return;
    };
    let _serial = crate::acp::manager::real_loop_tests::TIMEOUT_TEST_LOCK
        .lock()
        .await;
    let engine = harness.engine.clone();
    engine
        .update_settings(|settings| {
            settings.max_running = 1;
        })
        .expect("settings");

    let stop_observer = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let max_running = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let missing_run_id = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let observer = {
        let engine = engine.clone();
        let caller = harness.caller.clone();
        let stop = stop_observer.clone();
        let max_seen = max_running.clone();
        let missing = missing_run_id.clone();
        std::thread::spawn(move || {
            while !stop.load(std::sync::atomic::Ordering::Relaxed) {
                let snapshot = engine.list_tasks(&caller);
                let running = snapshot
                    .iter()
                    .filter(|task| task.state == TaskState::Running)
                    .collect::<Vec<_>>();
                max_seen.fetch_max(running.len(), std::sync::atomic::Ordering::Relaxed);
                if running.iter().any(|task| task.subagent_id.is_none()) {
                    missing.store(true, std::sync::atomic::Ordering::Relaxed);
                }
                std::hint::spin_loop();
            }
        })
    };

    let blocker = engine
        .start(harness.caller.clone(), hanging_start())
        .await
        .expect("blocker starts");

    let created = engine
        .create_tasks(
            harness.caller.clone(),
            vec![
                hanging_spec("a"),
                hanging_spec("b"),
                hanging_spec("c"),
                hanging_spec("d"),
            ],
        )
        .await
        .expect("graph batch is valid even at capacity");
    assert_eq!(created.len(), 4);

    engine
        .stop(harness.caller.clone(), blocker.run.clone())
        .await
        .expect("blocker stop");
    let outcome = engine
        .wait(
            harness.caller.clone(),
            blocker.run,
            std::time::Duration::from_secs(30),
        )
        .await
        .expect("blocker wait");
    assert!(matches!(outcome, WaitOutcome::Settled(_)));

    let mut states = Vec::new();
    for _ in 0..200 {
        states = engine
            .list_tasks(&harness.caller)
            .into_iter()
            .map(|task| task.state)
            .collect::<Vec<_>>();
        if states.contains(&TaskState::Running) {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }

    stop_observer.store(true, std::sync::atomic::Ordering::Relaxed);
    observer.join().expect("observer join");

    assert!(
        !missing_run_id.load(std::sync::atomic::Ordering::Relaxed),
        "every running graph task must hold a reserved subagent run id"
    );
    let max_seen = max_running.load(std::sync::atomic::Ordering::Relaxed);
    assert!(
        max_seen <= 1,
        "observed {max_seen} simultaneous Running graph tasks while max_running is 1"
    );
    assert_eq!(
        states,
        vec![
            TaskState::Running,
            TaskState::Queued,
            TaskState::Queued,
            TaskState::Queued
        ],
        "one slot starts one graph task and keeps the remaining tasks queued"
    );
    engine.chat_closed("chat-1").await;
}
