//! Durable runs across a host restart: a restarted engine reads finished
//! runs, resumes an interrupted one exactly once with the continue prompt,
//! and fails one it cannot reopen and wakes its parent chat.

use std::sync::Arc;

use parking_lot::Mutex;
use tokio::runtime::Handle;

use super::{continue_prompt, PendingEnd};
use crate::acp::config::{AgentId, SessionId};
use crate::acp::orchestrator::engine::OrchestratorEngine;
use crate::acp::orchestrator::ledger::{LedgerEntry, LedgerState, RunLedgerStore, FILE_NAME};
use crate::acp::orchestrator::lifecycle::StartProgress;
use crate::acp::orchestrator::run::{
    CallerRef, RunBody, RunEnd, RunId, RunState, SendRequest, Starting, WaitOutcome,
};
use crate::acp::orchestrator::send::send_tests::{
    harness, start_req, wait_settled, SendHarness, CHAT,
};
use crate::acp::orchestrator::TaskState;
use crate::acp::subagents::{SubagentAgent, SubagentWorkspace, SubagentWorkspaceMode};

/// A second engine on the first one's data dir and manager: the host after
/// a restart.
fn restarted(test: &SendHarness) -> Arc<OrchestratorEngine> {
    Arc::new(OrchestratorEngine::new(
        test.engine.manager.clone(),
        test._data.path().to_path_buf(),
        None,
        Handle::current(),
    ))
}

/// Rewrite the ledger as if the host died while `run` was working.
fn mark_running(data: &std::path::Path, run: &RunId) {
    let path = data.join(FILE_NAME);
    let mut file: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).expect("ledger written")).unwrap();
    let runs = file["runs"].as_array_mut().unwrap();
    let entry = runs
        .iter_mut()
        .find(|entry| entry["runId"] == run.0.as_str())
        .expect("the run is in the ledger");
    entry["state"] = "running".into();
    let object = entry.as_object_mut().unwrap();
    object.remove("endedAt");
    object.remove("result");
    std::fs::write(&path, serde_json::to_vec(&file).unwrap()).unwrap();
}

fn stored(data: &std::path::Path, run: &RunId) -> LedgerEntry {
    RunLedgerStore::open(data).get(run.as_str()).unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_running_entry_resumes_once_with_one_continue_prompt() {
    let Some(test) = harness(true, false) else {
        return;
    };
    let _serial = crate::acp::manager::real_loop_tests::TIMEOUT_TEST_LOCK
        .lock()
        .await;
    let run = test
        .engine
        .start(test.caller.clone(), start_req("finish"))
        .await
        .expect("run starts")
        .run;
    let first = wait_settled(&test.engine, &test.caller, &run).await;
    assert_eq!(first.state, RunState::Completed);
    assert_eq!(
        stored(test._data.path(), &run).state,
        LedgerState::Completed,
        "the settle is on disk"
    );
    mark_running(test._data.path(), &run);

    let engine = restarted(&test);
    assert_eq!(engine.restore_runs(), vec![run.clone()]);
    let status = engine
        .status(test.caller.clone(), Some(vec![run.clone()]))
        .expect("status reads the restored run");
    assert_eq!(status[0].state, RunState::Interrupted);
    assert_eq!(
        stored(test._data.path(), &run).state,
        LedgerState::Interrupted
    );

    let owner = test.caller.agent.clone();
    let (a, b) = tokio::join!(
        engine.resume_interrupted(&run, owner.clone()),
        engine.resume_interrupted(&run, owner.clone()),
    );
    assert!(a ^ b, "exactly one resume sends the continue prompt");
    assert!(
        !engine.resume_interrupted(&run, owner).await,
        "a resumed run is not resumed again"
    );

    let second = wait_settled(&engine, &test.caller, &run).await;
    assert_eq!(second.state, RunState::Completed);
    // `turns=2`: the original task, then exactly one continue prompt, on
    // the reloaded child session; the prompt repeats the task.
    let expected = format!("reply:{} loaded=true turns=2", continue_prompt("finish"));
    assert_eq!(second.result.as_deref(), Some(expected.as_str()));
    let on_disk = stored(test._data.path(), &run);
    assert_eq!(on_disk.state, LedgerState::Completed);
    assert_eq!(on_disk.resumes, 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_failed_reopen_marks_the_run_failed_and_wakes_the_parent() {
    let Some(test) = harness(true, true) else {
        return;
    };
    let _serial = crate::acp::manager::real_loop_tests::TIMEOUT_TEST_LOCK
        .lock()
        .await;
    let run = test
        .engine
        .start(test.caller.clone(), start_req("finish"))
        .await
        .expect("run starts")
        .run;
    wait_settled(&test.engine, &test.caller, &run).await;
    mark_running(test._data.path(), &run);

    let engine = restarted(&test);
    assert_eq!(engine.restore_runs(), vec![run.clone()]);
    assert_eq!(engine.wake.pending_count(CHAT), 0);
    assert!(
        !engine
            .resume_interrupted(&run, test.caller.agent.clone())
            .await
    );
    // Before `status` reads (and so acknowledges) the outcome.
    assert_eq!(
        engine.wake.pending_count(CHAT),
        1,
        "the parent is woken with the failure"
    );

    let status = engine
        .status(test.caller.clone(), Some(vec![run.clone()]))
        .unwrap();
    assert_eq!(status[0].state, RunState::Failed);
    let error = status[0].error.clone().unwrap_or_default();
    assert!(
        error.contains("could not resume after the host restart"),
        "{error}"
    );
    let on_disk = stored(test._data.path(), &run);
    assert_eq!(on_disk.state, LedgerState::Failed);
    assert!(on_disk.ended_at.is_some());
}

fn completed_entry(run: &str) -> LedgerEntry {
    LedgerEntry {
        run_id: run.to_string(),
        root_chat_id: "chat-restored".to_string(),
        parent_session_id: "chat-restored".to_string(),
        parent_run_id: None,
        depth: 1,
        work_turn: None,
        child_session_id: Some("child-1".to_string()),
        child_cwd: "/tmp".to_string(),
        agent: SubagentAgent {
            name: "Mock Sub".to_string(),
            config_id: Some("mock-sub".to_string()),
            agent_id: "agent-gone".to_string(),
        },
        profile_id: "mock-sub".to_string(),
        model: None,
        title: "Overnight run".to_string(),
        task: "summarize the logs".to_string(),
        workspace: SubagentWorkspace {
            mode: SubagentWorkspaceMode::Shared,
            path: None,
            branch: None,
            base: None,
            diff_stat: None,
        },
        base_commit: None,
        state: LedgerState::Completed,
        started_at: crate::acp::session_persistence::now_millis() - 1_000,
        ended_at: Some(crate::acp::session_persistence::now_millis()),
        result: Some("all quiet".to_string()),
        error: None,
        continued_boot: None,
        resumes: 0,
        owed_wake: None,
    }
}

#[tokio::test]
async fn status_reads_a_run_that_finished_before_the_restart() {
    let data = tempfile::tempdir().unwrap();
    RunLedgerStore::open(data.path()).upsert(
        completed_entry("sub-000000000001"),
        crate::acp::session_persistence::now_millis(),
    );
    let engine = Arc::new(OrchestratorEngine::new(
        Arc::new(crate::acp::manager::AcpManager::new(Vec::new())),
        data.path().to_path_buf(),
        None,
        Handle::current(),
    ));
    assert!(engine.restore_runs().is_empty(), "nothing to resume");

    let caller = CallerRef {
        agent: AgentId("agent-after-restart".to_string()),
        session: SessionId("chat-restored".to_string()),
    };
    let runs = engine.status(caller.clone(), None).unwrap();
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].run, RunId("sub-000000000001".to_string()));
    assert_eq!(runs[0].state, RunState::Completed);
    assert_eq!(runs[0].title, "Overnight run");
    assert_eq!(runs[0].result.as_deref(), Some("all quiet"));

    let waited = engine
        .wait(
            caller,
            RunId("sub-000000000001".to_string()),
            std::time::Duration::from_millis(10),
        )
        .await
        .unwrap();
    let WaitOutcome::Settled(summary) = waited else {
        panic!("a finished run answers at once");
    };
    assert_eq!(summary.result.as_deref(), Some("all quiet"));

    // Another chat cannot read it.
    let stranger = CallerRef {
        agent: AgentId("agent-other".to_string()),
        session: SessionId("chat-other".to_string()),
    };
    assert!(engine
        .status(stranger, Some(vec![RunId("sub-000000000001".to_string())]))
        .is_err());
}

#[tokio::test]
async fn restoring_twice_in_one_boot_adds_nothing() {
    let data = tempfile::tempdir().unwrap();
    let mut interrupted = completed_entry("sub-000000000002");
    interrupted.state = LedgerState::Running;
    interrupted.ended_at = None;
    interrupted.result = None;
    RunLedgerStore::open(data.path()).upsert(interrupted, 0);
    let engine = Arc::new(OrchestratorEngine::new(
        Arc::new(crate::acp::manager::AcpManager::new(Vec::new())),
        data.path().to_path_buf(),
        None,
        Handle::current(),
    ));
    let first = engine.restore_runs();
    assert_eq!(first, vec![RunId("sub-000000000002".to_string())]);
    assert_eq!(engine.restore_runs(), first);
    assert_eq!(engine.ledger.lock().runs.len(), 1);
}

/// A restarted engine (no live agents) holding `entry`, restored.
fn restored_engine(data: &std::path::Path, entry: LedgerEntry) -> Arc<OrchestratorEngine> {
    RunLedgerStore::open(data).upsert(entry, crate::acp::session_persistence::now_millis());
    let engine = Arc::new(OrchestratorEngine::new(
        Arc::new(crate::acp::manager::AcpManager::new(Vec::new())),
        data.to_path_buf(),
        None,
        Handle::current(),
    ));
    engine.restore_runs();
    engine
}

fn running_entry(run: &str, root: &str) -> LedgerEntry {
    let mut entry = completed_entry(run);
    entry.root_chat_id = root.to_string();
    entry.parent_session_id = root.to_string();
    entry.state = LedgerState::Running;
    entry.ended_at = None;
    entry.result = None;
    entry
}

fn restored_caller() -> CallerRef {
    CallerRef {
        agent: AgentId("agent-after-restart".to_string()),
        session: SessionId("chat-restored".to_string()),
    }
}

#[test]
fn the_continue_prompt_repeats_the_task() {
    let prompt = continue_prompt("summarize the logs");
    assert!(
        prompt.contains("Your task was: summarize the logs."),
        "{prompt}"
    );
    assert!(
        prompt.contains("if you had not started, start now"),
        "{prompt}"
    );
}

#[tokio::test]
async fn a_stop_cancels_an_interrupted_run_for_good() {
    let data = tempfile::tempdir().unwrap();
    let run = RunId("sub-000000000003".to_string());
    let engine = restored_engine(data.path(), running_entry(run.as_str(), "chat-restored"));

    let stopped = engine.stop_from_ui("chat-restored", run.as_str()).await;
    assert!(
        matches!(
            stopped,
            Some(Ok(crate::acp::orchestrator::StopOutcome::Sent))
        ),
        "{stopped:?}"
    );
    let status = engine
        .status(restored_caller(), Some(vec![run.clone()]))
        .unwrap();
    assert_eq!(status[0].state, RunState::Cancelled);
    assert_eq!(stored(data.path(), &run).state, LedgerState::Cancelled);
    assert!(
        !engine
            .resume_interrupted(&run, AgentId("agent-after-restart".to_string()))
            .await,
        "a stopped run is never resumed"
    );
    assert_eq!(stored(data.path(), &run).resumes, 0);
}

#[tokio::test]
async fn deleting_the_parent_chat_forgets_its_runs() {
    let data = tempfile::tempdir().unwrap();
    let mine = RunId("sub-000000000004".to_string());
    let other = RunId("sub-000000000005".to_string());
    RunLedgerStore::open(data.path()).upsert(
        running_entry(other.as_str(), "chat-other"),
        crate::acp::session_persistence::now_millis(),
    );
    let engine = restored_engine(data.path(), running_entry(mine.as_str(), "chat-restored"));

    engine.chat_deleted("chat-restored").await;
    assert!(
        RunLedgerStore::open(data.path())
            .get(mine.as_str())
            .is_none(),
        "no task or result of a deleted chat stays in the ledger"
    );
    assert!(!engine.ledger.lock().runs.contains_key(&mine));
    assert_eq!(
        stored(data.path(), &other).state,
        LedgerState::Interrupted,
        "another chat's run is untouched"
    );
    assert!(
        !engine
            .resume_interrupted(&mine, AgentId("agent-after-restart".to_string()))
            .await
    );
}

#[tokio::test]
async fn an_unsaved_continue_claim_fails_the_run_without_sending() {
    let data = tempfile::tempdir().unwrap();
    let run = RunId("sub-000000000006".to_string());
    let engine = restored_engine(data.path(), running_entry(run.as_str(), "chat-restored"));
    // The disk refuses the claim: the ledger path is now a directory.
    let path = data.path().join(FILE_NAME);
    std::fs::remove_file(&path).unwrap();
    std::fs::create_dir_all(path.join("blocker")).unwrap();

    assert!(
        !engine
            .resume_interrupted(&run, AgentId("agent-after-restart".to_string()))
            .await,
        "nothing is sent"
    );
    let status = engine
        .status(restored_caller(), Some(vec![run.clone()]))
        .unwrap();
    assert_eq!(status[0].state, RunState::Failed);
    // The failure and the failed save, both.
    let error = status[0].error.clone().unwrap_or_default();
    assert!(
        error.contains("could not resume after the host restart"),
        "{error}"
    );
    assert!(error.contains("this outcome could not be saved"), "{error}");
}

#[tokio::test]
async fn the_sweep_spares_only_worktrees_of_resumable_runs() {
    let data = tempfile::tempdir().unwrap();
    let mut done = completed_entry("sub-000000000007");
    done.workspace.path = Some("/tmp/repo/.termul/worktrees/sub-done".to_string());
    RunLedgerStore::open(data.path()).upsert(done, crate::acp::session_persistence::now_millis());
    let mut resumable = running_entry("sub-000000000008", "chat-restored");
    resumable.workspace.mode = SubagentWorkspaceMode::Worktree;
    resumable.workspace.path = Some("/tmp/repo/.termul/worktrees/sub-live".to_string());
    let engine = restored_engine(data.path(), resumable);
    assert_eq!(
        engine.resumable_worktrees(),
        vec![std::path::PathBuf::from(
            "/tmp/repo/.termul/worktrees/sub-live"
        )]
    );
}

/// Replace the ledger file with a directory, so every write fails.
fn break_ledger(data: &std::path::Path) {
    let path = data.join(FILE_NAME);
    std::fs::remove_file(&path).unwrap();
    std::fs::create_dir_all(path.join("blocker")).unwrap();
}

#[tokio::test]
async fn an_end_the_disk_refuses_reaches_waiters_marked_not_saved() {
    let data = tempfile::tempdir().unwrap();
    let run = RunId("sub-000000000010".to_string());
    let engine = restored_engine(data.path(), running_entry(run.as_str(), "chat-restored"));
    break_ledger(data.path());

    // The stop's Cancelled write fails, is retried, and still fails: the
    // stop answers, and the run says its outcome was not saved.
    let stopped = engine.stop_from_ui("chat-restored", run.as_str()).await;
    assert!(
        matches!(
            stopped,
            Some(Ok(crate::acp::orchestrator::StopOutcome::Sent))
        ),
        "{stopped:?}"
    );
    let status = engine
        .status(restored_caller(), Some(vec![run.clone()]))
        .unwrap();
    assert_eq!(status[0].state, RunState::Cancelled);
    let error = status[0].error.clone().unwrap_or_default();
    assert!(error.contains("could not be saved"), "{error}");

    // The disk recovers: the next write carries the cancel, and the run
    // no longer says it was not saved.
    std::fs::remove_dir_all(data.path().join(FILE_NAME)).unwrap();
    engine
        .durable
        .commit(engine.durable.snapshot_now())
        .expect("the retry lands");
    assert_eq!(stored(data.path(), &run).state, LedgerState::Cancelled);
    let status = engine
        .status(restored_caller(), Some(vec![run.clone()]))
        .unwrap();
    assert_eq!(status[0].state, RunState::Cancelled);
    assert_eq!(status[0].error, None);
}

#[tokio::test]
async fn a_claimed_recovery_cannot_resume_a_run_cancelled_after_the_claim() {
    let data = tempfile::tempdir().unwrap();
    let run = RunId("sub-000000000011".to_string());
    let engine = restored_engine(data.path(), running_entry(run.as_str(), "chat-restored"));
    let owner = AgentId("agent-after-restart".to_string());

    // 1. The recovery claims its continue and reads its epoch.
    assert_eq!(
        engine.durable.claim_continue(run.as_str(), &engine.boot_id),
        crate::acp::orchestrator::ledger::ContinueClaim::Send
    );
    let epoch = engine.ledger.lock().runs[&run].durability.recovery_epoch;
    // 2. A stop cancels the run before the recovery sends.
    engine.stop_from_ui("chat-restored", run.as_str()).await;
    // 3. The recovery's send is refused: the run never restarts.
    let sent = engine
        .send_with(
            restored_caller(),
            crate::acp::orchestrator::run::SendRequest {
                subagent_id: run.0.clone(),
                message: continue_prompt("summarize the logs"),
                interrupt: false,
            },
            tokio_util::sync::CancellationToken::new(),
            Some(crate::acp::orchestrator::send::HostResume {
                sender: "Troupe",
                epoch,
            }),
        )
        .await;
    assert!(
        matches!(
            sent,
            Err(crate::acp::orchestrator::run::SendError::NotResumable(_))
        ),
        "{sent:?}"
    );
    assert!(!engine.ledger.lock().runs[&run].is_live());
    assert_eq!(stored(data.path(), &run).state, LedgerState::Cancelled);
    assert!(!engine.resume_interrupted(&run, owner).await);
}

#[tokio::test]
async fn closing_the_parent_chat_cancels_its_interrupted_runs() {
    let data = tempfile::tempdir().unwrap();
    let run = RunId("sub-000000000012".to_string());
    let engine = restored_engine(data.path(), running_entry(run.as_str(), "chat-restored"));

    engine.chat_closed("chat-restored").await;
    assert_eq!(stored(data.path(), &run).state, LedgerState::Cancelled);
    assert!(
        !engine
            .resume_interrupted(&run, AgentId("agent-after-restart".to_string()))
            .await,
        "a reopened chat does not resume it"
    );
}

/// Poll until `run` has an end whose write is out (held by the save gate).
async fn until_ending(engine: &OrchestratorEngine, run: &RunId) {
    for _ in 0..400 {
        if engine
            .ledger
            .lock()
            .runs
            .get(run)
            .is_some_and(|entry| entry.durability.ending.is_some())
        {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    panic!("the run never reached its end");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_graph_task_does_not_succeed_before_its_end_is_saved() {
    let Some(test) = harness(true, false) else {
        return;
    };
    let _serial = crate::acp::manager::real_loop_tests::TIMEOUT_TEST_LOCK
        .lock()
        .await;
    let paused = test.engine.durable.save_gate.write().await;
    let created = test
        .engine
        .create_tasks(
            test.caller.clone(),
            vec![crate::acp::orchestrator::TaskSpec {
                key: "a".to_string(),
                title: "Task a".to_string(),
                task: "finish".to_string(),
                agent: "mock-sub".to_string(),
                workspace: SubagentWorkspaceMode::Shared,
                model: None,
                depends_on: Vec::new(),
            }],
        )
        .await
        .expect("the graph is valid");
    let run = created[0].subagent_id.clone().expect("the task started");
    until_ending(&test.engine, &run).await;

    // The child finished; its end is not on disk. Neither read shows it.
    let tasks = test.engine.list_tasks(&test.caller);
    let status = test
        .engine
        .status(test.caller.clone(), Some(vec![run.clone()]))
        .unwrap();
    assert_eq!(tasks[0].state, TaskState::Running);
    assert_eq!(tasks[0].ended_at, None);
    assert_eq!(status[0].state, RunState::Running);
    assert_eq!(status[0].result, None);
    assert_eq!(stored(test._data.path(), &run).state, LedgerState::Running);

    drop(paused);
    let done = wait_settled(&test.engine, &test.caller, &run).await;
    assert_eq!(done.state, RunState::Completed);
    assert_eq!(
        stored(test._data.path(), &run).state,
        LedgerState::Completed
    );
    assert_eq!(
        test.engine.list_tasks(&test.caller)[0].state,
        TaskState::Succeeded
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_follow_up_during_a_delayed_save_waits_and_each_waiter_gets_its_own_turn() {
    let Some(test) = harness(true, false) else {
        return;
    };
    let _serial = crate::acp::manager::real_loop_tests::TIMEOUT_TEST_LOCK
        .lock()
        .await;
    let paused = test.engine.durable.save_gate.write().await;
    let run = test
        .engine
        .start(test.caller.clone(), start_req("finish"))
        .await
        .expect("run starts")
        .run;
    until_ending(&test.engine, &run).await;

    let first_wait = {
        let engine = Arc::clone(&test.engine);
        let (caller, run) = (test.caller.clone(), run.clone());
        tokio::spawn(async move {
            engine
                .wait(caller, run, std::time::Duration::from_secs(30))
                .await
        })
    };
    let follow_up = {
        let engine = Arc::clone(&test.engine);
        let caller = test.caller.clone();
        let request = SendRequest {
            subagent_id: run.0.clone(),
            message: "second".to_string(),
            interrupt: false,
        };
        tokio::spawn(async move { engine.send(caller, request).await })
    };
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    assert!(
        !follow_up.is_finished(),
        "no new turn starts on an unsaved end"
    );
    assert!(!first_wait.is_finished(), "the end is not out yet");
    assert_eq!(stored(test._data.path(), &run).state, LedgerState::Running);

    drop(paused);
    let WaitOutcome::Settled(first) = first_wait.await.unwrap().unwrap() else {
        panic!("the saved end resolves the first wait");
    };
    assert_eq!(first.state, RunState::Completed);
    assert_eq!(first.result.as_deref(), Some("turn1-done"));
    let sent = follow_up
        .await
        .unwrap()
        .expect("the follow-up resumes the saved run");
    assert!(!sent.queued);

    let second = wait_settled(&test.engine, &test.caller, &run).await;
    assert_eq!(second.state, RunState::Completed);
    assert_eq!(
        second.result.as_deref(),
        Some("reply:second loaded=true turns=2")
    );
    assert_eq!(
        stored(test._data.path(), &run).state,
        LedgerState::Completed
    );
}

#[tokio::test]
async fn an_end_for_a_transition_that_moved_on_changes_nothing() {
    let data = tempfile::tempdir().unwrap();
    let run = RunId("sub-000000000013".to_string());
    let engine = restored_engine(data.path(), running_entry(run.as_str(), "chat-restored"));
    let (pending, _) = {
        let mut ledger = engine.ledger.lock();
        let entry = ledger.runs.get_mut(&run).unwrap();
        let begun = PendingEnd::begin(entry, RunEnd::Cancelled, 1, None).unwrap();
        assert!(
            PendingEnd::begin(entry, RunEnd::Completed, 2, None).is_none(),
            "one end at a time"
        );
        // A later transition owns the run now.
        entry.durability.ending = entry.durability.ending.map(|ending| ending + 1);
        begun
    };
    let applied = engine.apply_end(&mut engine.ledger.lock(), &pending, None);
    assert!(applied.is_none(), "the stale end is dropped");
    assert!(engine.ledger.lock().runs[&run].is_interrupted());
}

/// Leave `run` as `start_inner` does while its child's session is being
/// created: `Spawning` under `parent`, with its start reservation held.
fn spawning_child(
    engine: &OrchestratorEngine,
    run: &RunId,
    parent: &AgentId,
) -> tokio_util::sync::CancellationToken {
    let cancel = tokio_util::sync::CancellationToken::new();
    let mut ledger = engine.ledger.lock();
    let entry = ledger.runs.get_mut(run).expect("restored");
    entry.parent_agent = parent.clone();
    entry.body = RunBody::Spawning {
        child_agent: AgentId("agent-child".to_string()),
    };
    ledger.starting.insert(
        run.clone(),
        Starting {
            root: "chat-restored".to_string(),
            parent_agent: parent.clone(),
            parent_run: None,
            work: Default::default(),
            cancel: cancel.clone(),
        },
    );
    cancel
}

/// The session finished after the teardown: the start is refused and
/// cleaned up as `start_with_id_until` does, the run settles `cancelled`,
/// and the host after a restart does not resume it.
async fn session_created_after_teardown(
    engine: &Arc<OrchestratorEngine>,
    data: &std::path::Path,
    run: &RunId,
) {
    assert!(
        !engine.promote_started(run, &SessionId("child-late".to_string())),
        "a cancelled start is not made live"
    );
    assert!(
        !matches!(engine.ledger.lock().runs[run].body, RunBody::Live { .. }),
        "the run never went live"
    );
    engine
        .abort_start(
            run,
            &Mutex::new(StartProgress::default()),
            RunEnd::Cancelled,
        )
        .await;
    for _ in 0..400 {
        if !engine.ledger.lock().runs[run].is_live() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }
    assert_eq!(engine.ledger.lock().runs[run].state(), RunState::Cancelled);
    assert_eq!(stored(data, run).state, LedgerState::Cancelled);

    let rebooted = Arc::new(OrchestratorEngine::new(
        Arc::new(crate::acp::manager::AcpManager::new(Vec::new())),
        data.to_path_buf(),
        None,
        Handle::current(),
    ));
    assert!(rebooted.restore_runs().is_empty(), "nothing to resume");
    assert!(
        !rebooted
            .resume_interrupted(run, AgentId("agent-after-restart".to_string()))
            .await
    );
    assert_eq!(stored(data, run).state, LedgerState::Cancelled);
}

#[tokio::test]
async fn a_session_created_while_a_teardown_saves_its_cancel_does_not_start_the_run() {
    let data = tempfile::tempdir().unwrap();
    let run = RunId("sub-000000000014".to_string());
    let engine = restored_engine(data.path(), running_entry(run.as_str(), "chat-restored"));
    let parent = AgentId("agent-parent".to_string());
    let cancel = spawning_child(&engine, &run, &parent);
    break_ledger(data.path());

    // The parent agent dies: the teardown cancels the start and claims the
    // run's `cancelled` end, and its write is still being retried.
    assert!(engine.on_agent_gone(&parent).is_empty());
    assert!(cancel.is_cancelled());
    assert!(engine.ledger.lock().runs[&run].durability.ending.is_some());
    std::fs::remove_dir_all(data.path().join(FILE_NAME)).unwrap();

    session_created_after_teardown(&engine, data.path(), &run).await;
}

#[tokio::test]
async fn a_session_created_after_a_teardown_cancelled_the_run_does_not_start_it() {
    let data = tempfile::tempdir().unwrap();
    let run = RunId("sub-000000000015".to_string());
    let engine = restored_engine(data.path(), running_entry(run.as_str(), "chat-restored"));
    let parent = AgentId("agent-parent".to_string());
    spawning_child(&engine, &run, &parent);

    assert_eq!(
        engine.on_agent_gone(&parent).len(),
        1,
        "the cancel is saved"
    );
    assert_eq!(stored(data.path(), &run).state, LedgerState::Cancelled);

    session_created_after_teardown(&engine, data.path(), &run).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_wait_that_found_its_run_settled_answers_with_that_turn_despite_a_resume() {
    use std::future::Future;

    let Some(test) = harness(true, false) else {
        return;
    };
    let _serial = crate::acp::manager::real_loop_tests::TIMEOUT_TEST_LOCK
        .lock()
        .await;
    let run = test
        .engine
        .start(test.caller.clone(), start_req("finish"))
        .await
        .expect("run starts")
        .run;
    let first = wait_settled(&test.engine, &test.caller, &run).await;
    assert_eq!(first.result.as_deref(), Some("turn1-done"));

    // The wait reads turn A settled, then pauses before it answers.
    let paused = test.engine.wait_gate.write().await;
    let wait = test.engine.wait(
        test.caller.clone(),
        run.clone(),
        std::time::Duration::from_secs(30),
    );
    tokio::pin!(wait);
    let pending =
        std::future::poll_fn(|cx| std::task::Poll::Ready(wait.as_mut().poll(cx).is_pending()))
            .await;
    assert!(pending, "the wait is paused after its read");

    // Turn B resumes the run before the wait answers.
    let sent = test
        .engine
        .send(
            test.caller.clone(),
            SendRequest {
                subagent_id: run.0.clone(),
                message: "second".to_string(),
                interrupt: false,
            },
        )
        .await
        .expect("the follow-up resumes the run");
    assert!(!sent.queued);

    drop(paused);
    let WaitOutcome::Settled(answer) = wait.await.expect("the run exists") else {
        panic!("a settled run answers at once");
    };
    assert_eq!(answer.state, RunState::Completed);
    assert_eq!(
        answer.result.as_deref(),
        Some("turn1-done"),
        "turn A's outcome"
    );

    let second = wait_settled(&test.engine, &test.caller, &run).await;
    assert_eq!(
        second.result.as_deref(),
        Some("reply:second loaded=true turns=2")
    );
}
