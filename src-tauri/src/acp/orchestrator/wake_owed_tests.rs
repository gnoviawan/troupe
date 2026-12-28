#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The wake of a run's end is owed in the run ledger until the parent chat
//! took it: a restart sends those a crash dropped in one turn, never twice.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use tokio::runtime::Handle;

use super::wake_tests::{hold_turn, WakeHarness, CHAT};
use super::*;
use crate::acp::orchestrator::ledger::{LedgerEntry, LedgerState, RunLedgerStore, FILE_NAME};
use crate::acp::orchestrator::run::RunEnd;
use crate::acp::orchestrator::work_turn_tests::rooms;
use crate::crew::rooms::{asks_first, chat_turn_of, test_install};
use crate::web::WsRelaySink;

pub(super) const RUN: &str = "sub-0000000000aa";
pub(super) const OTHER_RUN: &str = "sub-0000000000bb";
pub(super) const REASON: &str = "could not resume after the host restart: no such session";

pub(super) fn run() -> RunId {
    RunId(RUN.to_string())
}

fn ledger_file(h: &WakeHarness) -> PathBuf {
    h._data.path().join(FILE_NAME)
}

fn stored_run(h: &WakeHarness, run: &str) -> LedgerEntry {
    RunLedgerStore::open(h._data.path())
        .get(run)
        .expect("the run is in the ledger")
}

fn stored(h: &WakeHarness) -> LedgerEntry {
    stored_run(h, RUN)
}

pub(super) fn is_owed(h: &WakeHarness, run: &str) -> bool {
    stored_run(h, run).owed_wake.is_some()
}

/// A run as an older host wrote it, with no field for an owed wake.
pub(super) fn old_entry(run: &str, title: &str, state: &str) -> serde_json::Value {
    let mut entry = serde_json::json!({
        "runId": run,
        "rootChatId": CHAT,
        "parentSessionId": CHAT,
        "depth": 1,
        "childCwd": "/tmp",
        "agent": { "name": "Codex", "agentId": "agent-gone" },
        "profileId": "mock-sub",
        "title": title,
        "task": "summarize the logs",
        "workspace": { "mode": "shared" },
        "state": state,
        "startedAt": 100,
    });
    if state == "failed" {
        entry["endedAt"] = 200.into();
        entry["error"] = REASON.into();
    }
    entry
}

pub(super) fn write_ledger(h: &WakeHarness, runs: Vec<serde_json::Value>) {
    let file = serde_json::json!({ "schemaVersion": 1, "runs": runs });
    std::fs::write(ledger_file(h), serde_json::to_vec(&file).unwrap()).unwrap();
}

/// The host after a restart: a new engine on the same data dir and chats.
pub(super) fn restarted(
    h: &WakeHarness,
    relay: Option<Arc<WsRelaySink>>,
) -> Arc<OrchestratorEngine> {
    let engine = OrchestratorEngine::new(
        Arc::clone(&h.acp),
        h._data.path().to_path_buf(),
        None,
        Handle::current(),
    );
    let engine = Arc::new(match relay {
        Some(relay) => engine.with_relay(relay),
        None => engine,
    });
    engine.restore_runs();
    engine.resend_owed_wakes();
    engine
}

/// A host whose resume of [`RUN`] failed and that died before the wake: with
/// no relay the notice never leaves its memory.
async fn died_before_the_wake(h: &WakeHarness) {
    write_ledger(h, vec![old_entry(RUN, "Overnight run", "running")]);
    let engine = restarted(h, None);
    engine.fail_interrupted(&run(), None, REASON).await;
    assert_eq!(engine.wake.pending_count(CHAT), 1);
    let entry = stored(h);
    assert_eq!(entry.state, LedgerState::Failed);
    assert!(is_owed(h, RUN), "the end says the parent was not told");
}

/// Flush the chat until the ledger owes nothing more.
pub(super) async fn until_told(h: &WakeHarness, engine: &Arc<OrchestratorEngine>) {
    for _ in 0..300 {
        if !is_owed(h, RUN) {
            return;
        }
        engine.on_prompt_resolved(CHAT);
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("the wake is still owed");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_crash_before_the_wake_leaves_it_to_the_next_boot() {
    let h = WakeHarness::with_turns(vec![]);
    died_before_the_wake(&h).await;

    let engine = restarted(&h, Some(Arc::clone(&h.relay)));
    until_told(&h, &engine).await;
    let wakes = h.wait_for_wakes(1).await;
    assert_eq!(wakes.len(), 1);
    assert!(wakes[0].1.contains("Overnight run"), "{}", wakes[0].1);
    assert!(wakes[0].1.contains(REASON), "{}", wakes[0].1);

    let next = restarted(&h, Some(Arc::clone(&h.relay)));
    assert_eq!(
        next.wake.pending_count(CHAT),
        0,
        "a told parent is not told again"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_owed_wake_goes_out_past_many_newer_runs() {
    let h = WakeHarness::with_turns(vec![]);
    died_before_the_wake(&h).await;
    let mut file: serde_json::Value =
        serde_json::from_slice(&std::fs::read(ledger_file(&h)).unwrap()).unwrap();
    let runs = file["runs"].as_array_mut().unwrap();
    let newer = runs[0]["endedAt"].as_u64().unwrap() + 1;
    for at in 0..70 {
        let mut entry = old_entry(&format!("sub-0000000001{at:02}"), "Newer run", "failed");
        entry["endedAt"] = newer.into();
        runs.push(entry);
    }
    std::fs::write(ledger_file(&h), file.to_string()).unwrap();

    let engine = restarted(&h, None);
    assert!(!engine.ledger.lock().runs.contains_key(&run()));
    assert_eq!(engine.wake.pending_count(CHAT), 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_crash_after_the_wake_was_accepted_does_not_send_it_twice() {
    let h = WakeHarness::with_turns(vec![]);
    died_before_the_wake(&h).await;
    let mut still_owed: serde_json::Value =
        serde_json::from_slice(&std::fs::read(ledger_file(&h)).unwrap()).unwrap();
    let engine = restarted(&h, Some(Arc::clone(&h.relay)));
    until_told(&h, &engine).await;
    h.wait_for_wake_completions(1).await;

    // The host died after the chat took the wake and before the ledger said
    // so: it holds the turn the wake was sent in.
    let (turn_id, _) = h.recorded_wakes().await.remove(0);
    still_owed["runs"][0]["owedWake"]["turnId"] = turn_id.into();
    std::fs::write(ledger_file(&h), still_owed.to_string()).unwrap();
    let next = restarted(&h, Some(Arc::clone(&h.relay)));
    assert_eq!(next.wake.pending_count(CHAT), 1);
    until_told(&h, &next).await;
    assert_eq!(
        h.recorded_wakes().await.len(),
        1,
        "the chat took this turn once"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_outcome_the_parent_read_or_a_closed_chat_owes_no_wake() {
    let h = WakeHarness::with_turns(vec![]);
    died_before_the_wake(&h).await;
    let still_owed = std::fs::read(ledger_file(&h)).unwrap();
    let engine = restarted(&h, None);
    engine
        .status(h.caller.clone(), Some(vec![run()]))
        .expect("the parent reads the outcome");
    assert!(!is_owed(&h, RUN));

    std::fs::write(ledger_file(&h), still_owed).unwrap();
    let engine = restarted(&h, None);
    engine.chat_closed(CHAT).await;
    assert!(!is_owed(&h, RUN));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_late_read_of_an_earlier_end_leaves_the_newer_one_owed() {
    let h = WakeHarness::with_turns(vec![]);
    died_before_the_wake(&h).await;
    let engine = restarted(&h, None);
    let newest = engine.ledger.lock().runs[&run()].summary(0);
    let mut earlier = newest.clone();
    earlier.ended_at = newest.ended_at.map(|at| at - 1);

    engine.outcome_read(CHAT, &earlier);
    assert!(is_owed(&h, RUN));
    assert_eq!(engine.wake.pending_count(CHAT), 1);
    engine.outcome_read(CHAT, &newest);
    assert!(!is_owed(&h, RUN));
    assert_eq!(engine.wake.pending_count(CHAT), 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_chat_that_closes_while_a_failed_end_is_saved_is_owed_no_wake() {
    let h = WakeHarness::with_turns(vec![]);
    write_ledger(&h, vec![old_entry(RUN, "Overnight run", "running")]);
    let engine = restarted(&h, None);
    let saving = engine.durable.save_gate.write().await;
    let failing = {
        let engine = Arc::clone(&engine);
        tokio::spawn(async move { engine.fail_interrupted(&run(), None, REASON).await })
    };
    let is_ending = |entry: &ChildRun| entry.durability.ending.is_some();
    while !engine.ledger.lock().runs.get(&run()).is_some_and(is_ending) {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    engine.chat_closed(CHAT).await;
    drop(saving);
    failing.await.unwrap();
    assert_eq!(stored(&h).state, LedgerState::Failed);
    assert!(!is_owed(&h, RUN));
    assert_eq!(engine.wake.pending_count(CHAT), 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_wake_whose_turn_cannot_be_saved_waits() {
    let h = WakeHarness::with_turns(vec![]);
    died_before_the_wake(&h).await;
    let saved = std::fs::read(ledger_file(&h)).unwrap();
    let engine = restarted(&h, Some(Arc::clone(&h.relay)));
    // No write lands on a folder in the ledger's place.
    std::fs::remove_file(ledger_file(&h)).unwrap();
    std::fs::create_dir_all(ledger_file(&h).join("blocker")).unwrap();
    for _ in 0..20 {
        engine.on_prompt_resolved(CHAT);
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(h.recorded_wakes().await.is_empty());

    std::fs::remove_dir_all(ledger_file(&h)).unwrap();
    std::fs::write(ledger_file(&h), saved).unwrap();
    until_told(&h, &engine).await;
    assert_eq!(h.wait_for_wakes(1).await.len(), 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_failed_run_in_an_old_ledger_wakes_nobody() {
    let h = WakeHarness::with_turns(vec![]);
    write_ledger(&h, vec![old_entry(RUN, "Overnight run", "failed")]);
    let engine = restarted(&h, Some(Arc::clone(&h.relay)));
    assert_eq!(engine.wake.pending_count(CHAT), 0);
    let runs = engine
        .status(h.caller.clone(), Some(vec![run()]))
        .expect("the old entry loads");
    assert_eq!(runs[0].state, RunState::Failed);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_owed_wakes_of_a_chat_go_out_in_one_turn() {
    let h = WakeHarness::with_turns(vec![]);
    let runs = vec![
        old_entry(RUN, "Overnight run", "running"),
        old_entry(OTHER_RUN, "Morning run", "running"),
    ];
    write_ledger(&h, runs);
    let engine = restarted(&h, None);
    let other = RunId(OTHER_RUN.to_string());
    engine.fail_interrupted(&run(), None, REASON).await;
    engine.fail_interrupted(&other, None, REASON).await;
    assert!(is_owed(&h, RUN) && is_owed(&h, OTHER_RUN));

    let engine = restarted(&h, Some(Arc::clone(&h.relay)));
    until_told(&h, &engine).await;
    h.wait_for_wake_completions(1).await;
    assert!(!is_owed(&h, OTHER_RUN));
    let wakes = h.recorded_wakes().await;
    assert_eq!(wakes.len(), 1, "one turn for both");
    assert!(wakes[0].1.contains("Overnight run") && wakes[0].1.contains("Morning run"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_result_the_chat_was_too_busy_to_take_survives_a_crash() {
    let (held, release, entered) = hold_turn();
    let h = WakeHarness::with_turns(vec![held]);
    let user_turn = h.start_user_prompt("user-turn", "fan out").await;
    entered.await.expect("parent turn active");
    let workspace = WakeHarness::shared_workspace();
    let done = h.seed_run("Builder", "Codex", Some("the build is green"), workspace);
    h.engine.finish(&done, RunEnd::Completed).await;
    assert!(is_owed(&h, done.as_str()));

    // The crash takes the queued notice with it.
    h.engine.wake.dispose_root(CHAT);
    let _ = release.send(());
    user_turn.await.expect("join").expect("turn ok");
    let engine = restarted(&h, Some(Arc::clone(&h.relay)));
    for _ in 0..300 {
        engine.on_prompt_resolved(CHAT);
        if !is_owed(&h, done.as_str()) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let wakes = h.wait_for_wakes(1).await;
    assert!(wakes[0].1.contains("the build is green"), "{}", wakes[0].1);
    assert!(!is_owed(&h, done.as_str()));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_stop_the_user_asked_for_owes_no_wake() {
    let h = WakeHarness::with_turns(vec![]);
    let workspace = WakeHarness::shared_workspace();
    let stopped = h.seed_run("Builder", "Codex", None, workspace);
    if let Some(entry) = h.engine.ledger.lock().runs.get_mut(&stopped) {
        entry.stop_origin = Some(StopOrigin::User);
    }
    h.engine.finish(&stopped, RunEnd::Cancelled).await;
    assert!(!is_owed(&h, stopped.as_str()));
}

/// On one thread, where the rooms are installed.
#[tokio::test]
async fn an_owed_wake_for_a_groups_run_asks_after_a_restart() {
    let h = WakeHarness::with_turns(vec![]);
    let mut entry = old_entry(RUN, "Overnight run", "running");
    entry["workTurn"] = "crew-1".into();
    write_ledger(&h, vec![entry]);
    let engine = restarted(&h, None);
    engine.fail_interrupted(&run(), None, REASON).await;
    assert!(is_owed(&h, RUN));

    // The user writes to the member before the wake goes out.
    let dir = tempfile::tempdir().unwrap();
    let (installed, sink) = rooms(dir.path(), CHAT);
    let _installed = test_install::install(installed);
    sink.note_prompt_accepted(CHAT, Some("own-1"), TurnOrigin::User);
    assert_eq!(chat_turn_of(CHAT).as_deref(), Some("own-1"));
    let engine = restarted(&h, Some(Arc::clone(&h.relay)));
    until_told(&h, &engine).await;
    let (wake, _) = h.wait_for_wakes(1).await.remove(0);
    sink.note_prompt_accepted(CHAT, Some(&wake), TurnOrigin::Host);
    assert_eq!(chat_turn_of(CHAT).as_deref(), Some("crew-1"));
    assert!(asks_first("crew-1"));
}

#[test]
fn notices_an_earlier_host_sent_go_out_together_under_their_turn_id() {
    let wake_run = |id: &str| WakeRun {
        run_id: RunId(id.to_string()),
        title: "Run".to_string(),
        agent_name: "Codex".to_string(),
        agent_id: "agent-child".to_string(),
        config_id: None,
        work: Default::default(),
    };
    let message = |text: &str| WakeNotice::Message {
        run: wake_run("sub-live"),
        message: text.to_string(),
    };
    let owed = |id: &str, turn_id: Option<&str>| WakeNotice::Settled {
        run: wake_run(id),
        state: RunState::Failed,
        result: None,
        error: Some(REASON.to_string()),
        workspace: None,
        graph_line: None,
        owed: Some(OwedWake {
            ended_at: 200,
            turn_id: turn_id.map(str::to_string),
        }),
    };
    let wake = WakeRegistry::new();
    wake.enqueue(CHAT, message("one"));
    wake.enqueue_all(
        CHAT,
        vec![
            owed("sub-1", Some("subagent-wake-sent")),
            owed("sub-2", None),
            owed("sub-3", Some("subagent-wake-sent")),
        ],
    );
    wake.enqueue(CHAT, message("two"));

    let mut batches = Vec::new();
    while wake.begin_delivery(CHAT) {
        let taken = wake
            .take_for_delivery(CHAT, &ForWhom::new())
            .expect("a batch");
        wake.clear_if_in_flight(CHAT, &taken.turn_id);
        batches.push((taken.notices.len(), taken.turn_id));
    }
    assert_eq!(batches.len(), 2);
    assert_eq!(batches[0].0, 3, "never sent: both messages and sub-2");
    assert_ne!(batches[0].1, "subagent-wake-sent");
    assert_eq!(batches[1], (2, "subagent-wake-sent".to_string()));
}
