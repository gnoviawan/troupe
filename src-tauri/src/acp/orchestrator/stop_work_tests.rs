#![allow(clippy::unwrap_used, clippy::expect_used)]
//! A stopped job takes its sub-agents with it, and nothing they report wakes
//! the chat ([`OrchestratorEngine::stop_work`]).

use std::collections::HashSet;
use std::time::Duration;

use super::wake_owed_tests::is_owed;
use super::wake_tests::{hold_turn, WakeHarness, CHAT};
use super::*;
use crate::acp::orchestrator::run::{RunBody, RunEnd, RunState, Starting};
use crate::acp::orchestrator::tasks::{TaskSpec, TaskState};
use crate::acp::subagents::SubagentWorkspaceMode;

const ROUND: &str = "crew-turn-round";
const ELSEWHERE: &str = "a-message-of-the-person";

impl WakeHarness {
    /// A run that works for the chat turn `turn`.
    fn runs_for(&self, title: &str, turn: &str) -> RunId {
        let run = self.seed_run(title, "Codex", Some("done"), Self::shared_workspace());
        let ledger = self.engine.ledger.lock();
        ledger.runs[&run].work.becomes(turn.to_string());
        drop(ledger);
        run
    }

    fn stops_the_job(&self) {
        let turns = HashSet::from(["the-first-turn".to_string(), ROUND.to_string()]);
        self.engine.stop_work(CHAT, &turns);
    }

    async fn until_told_to_stop(&self, run: &RunId) {
        let is_told = || {
            let ledger = self.engine.ledger.lock();
            matches!(ledger.runs[run].body, RunBody::Stopping { .. })
        };
        for _ in 0..300 {
            if is_told() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("the run works on");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_stopped_job_takes_its_sub_agents_with_it_and_no_other() {
    let h = WakeHarness::with_turns(vec![]);
    let helper = h.runs_for("Helper of the job", ROUND);
    let other = h.runs_for("Asked for by the person", ELSEWHERE);

    h.stops_the_job();
    h.until_told_to_stop(&helper).await;
    let state = h.engine.ledger.lock().runs[&other].state();
    assert_eq!(state, RunState::Running);

    // It got done before the stop reached it.
    h.engine.finish(&helper, RunEnd::Completed).await;
    h.engine.finish(&other, RunEnd::Completed).await;
    let wakes = h.wait_for_wakes(1).await;
    h.wait_for_wake_completions(1).await;
    tokio::time::sleep(Duration::from_millis(80)).await;
    assert_eq!(h.recorded_wakes().await.len(), 1);
    assert!(wakes[0].1.contains("Asked for by the person"));
    assert!(!wakes[0].1.contains("Helper of the job"));
}

/// The round still answers when its helper is done, so the report waits.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_report_that_waits_for_the_round_is_dropped_with_the_job() {
    let (held, release, entered) = hold_turn();
    let h = WakeHarness::with_turns(vec![held]);
    let round = h.start_user_prompt(ROUND, "go on").await;
    entered.await.expect("the round runs");
    let helper = h.runs_for("Helper of the job", ROUND);
    h.engine.finish(&helper, RunEnd::Completed).await;
    assert_eq!(h.engine.wake.pending_count(CHAT), 1);
    assert!(is_owed(&h, helper.as_str()));

    h.stops_the_job();
    assert_eq!(h.engine.wake.pending_count(CHAT), 0);
    assert!(!is_owed(&h, helper.as_str()), "nor after a restart");
    let _ = release.send(());
    round.await.expect("join").expect("turn ok");
    tokio::time::sleep(Duration::from_millis(80)).await;
    assert!(h.recorded_wakes().await.is_empty());
}

#[tokio::test]
async fn what_a_stopped_job_was_about_to_start_does_not_start() {
    let h = WakeHarness::with_turns(vec![]);
    let start = |turn: &str| {
        let cancel = tokio_util::sync::CancellationToken::new();
        h.engine.ledger.lock().starting.insert(
            RunId::mint(),
            Starting {
                root: CHAT.to_string(),
                parent_agent: h.caller.agent.clone(),
                parent_run: None,
                work: WorkTurn::new(Some(turn.to_string())),
                cancel: cancel.clone(),
            },
        );
        cancel
    };
    let (its, other) = (start(ROUND), start(ELSEWHERE));
    let task = |key: &str| TaskSpec {
        key: key.to_string(),
        title: key.to_string(),
        task: "work".to_string(),
        agent: "mock-sub".to_string(),
        workspace: SubagentWorkspaceMode::Shared,
        model: None,
        depends_on: Vec::new(),
    };
    {
        let mut graphs = h.engine.task_graphs.lock();
        let graph = graphs.entry(CHAT.to_string()).or_default();
        let added = graph.add_tasks(h.caller.clone(), vec![task("its"), task("other")]);
        let added = added.expect("tasks");
        graph.ready();
        for (id, turn) in added.iter().zip([ROUND, ELSEWHERE]) {
            let planned = graph.plan(id).expect("it is queued");
            planned.work.becomes(turn.to_string());
        }
    }

    h.stops_the_job();

    assert!(its.is_cancelled());
    assert!(!other.is_cancelled());
    let tasks = h.engine.list_tasks(&h.caller);
    let states: Vec<TaskState> = tasks.iter().map(|task| task.state).collect();
    assert_eq!(states, [TaskState::Cancelled, TaskState::Queued]);
}
