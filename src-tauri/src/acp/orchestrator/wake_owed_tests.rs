#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The wake of a failed resume is owed in the run ledger until the parent
//! chat took it: a restart sends the one a crash dropped, and never twice.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use tokio::runtime::Handle;

use super::wake_tests::{WakeHarness, CHAT};
use super::*;
use crate::acp::orchestrator::ledger::{LedgerEntry, LedgerState, RunLedgerStore, FILE_NAME};
use crate::web::WsRelaySink;

const RUN: &str = "sub-0000000000aa";
const REASON: &str = "could not resume after the host restart: no such session";

fn run() -> RunId {
    RunId(RUN.to_string())
}

fn ledger_file(h: &WakeHarness) -> PathBuf {
    h._data.path().join(FILE_NAME)
}

fn stored(h: &WakeHarness) -> LedgerEntry {
    RunLedgerStore::open(h._data.path())
        .get(RUN)
        .expect("the run is in the ledger")
}

/// The ledger as an older host wrote it, with no field for an owed wake.
fn write_old_ledger(h: &WakeHarness, state: &str) {
    let mut entry = serde_json::json!({
        "runId": RUN,
        "rootChatId": CHAT,
        "parentSessionId": CHAT,
        "depth": 1,
        "childCwd": "/tmp",
        "agent": { "name": "Codex", "agentId": "agent-gone" },
        "profileId": "mock-sub",
        "title": "Overnight run",
        "task": "summarize the logs",
        "workspace": { "mode": "shared" },
        "state": state,
        "startedAt": 100,
    });
    if state == "failed" {
        entry["endedAt"] = 200.into();
        entry["error"] = REASON.into();
    }
    let file = serde_json::json!({ "schemaVersion": 1, "runs": [entry] });
    std::fs::write(ledger_file(h), serde_json::to_vec(&file).unwrap()).unwrap();
}

/// The host after a restart: a new engine on the same data dir and chats.
fn restarted(h: &WakeHarness, relay: Option<Arc<WsRelaySink>>) -> Arc<OrchestratorEngine> {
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
    write_old_ledger(h, "running");
    let engine = restarted(h, None);
    engine.fail_interrupted(&run(), None, REASON).await;
    assert_eq!(engine.wake.pending_count(CHAT), 1);
    let entry = stored(h);
    assert_eq!(entry.state, LedgerState::Failed);
    assert!(entry.wake_owed, "the end says the parent was not told");
}

/// Flush the chat until the ledger owes nothing more.
async fn until_told(h: &WakeHarness, engine: &Arc<OrchestratorEngine>) {
    for _ in 0..300 {
        if !stored(h).wake_owed {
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
async fn a_crash_after_the_wake_was_accepted_does_not_send_it_twice() {
    let h = WakeHarness::with_turns(vec![]);
    died_before_the_wake(&h).await;
    let still_owed = std::fs::read(ledger_file(&h)).unwrap();
    let engine = restarted(&h, Some(Arc::clone(&h.relay)));
    until_told(&h, &engine).await;
    h.wait_for_wake_completions(1).await;

    // The host died after the chat took the wake and before the ledger said so.
    std::fs::write(ledger_file(&h), still_owed).unwrap();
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
    assert!(!stored(&h).wake_owed);

    std::fs::write(ledger_file(&h), still_owed).unwrap();
    let engine = restarted(&h, None);
    engine.chat_closed(CHAT).await;
    assert!(!stored(&h).wake_owed);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_failed_run_in_an_old_ledger_wakes_nobody() {
    let h = WakeHarness::with_turns(vec![]);
    write_old_ledger(&h, "failed");
    let engine = restarted(&h, Some(Arc::clone(&h.relay)));
    assert_eq!(engine.wake.pending_count(CHAT), 0);
    let runs = engine
        .status(h.caller.clone(), Some(vec![run()]))
        .expect("the old entry loads");
    assert_eq!(runs[0].state, RunState::Failed);
}

#[test]
fn an_owed_notice_goes_out_alone_under_its_own_turn_id() {
    let wake_run = |id: &str| WakeRun {
        run_id: RunId(id.to_string()),
        title: "Run".to_string(),
        agent_name: "Codex".to_string(),
        agent_id: "agent-child".to_string(),
        config_id: None,
    };
    let message = |text: &str| WakeNotice::Message {
        run: wake_run("sub-live"),
        message: text.to_string(),
    };
    let wake = WakeRegistry::new();
    wake.enqueue(CHAT, message("one"));
    wake.enqueue(CHAT, message("two"));
    wake.enqueue(
        CHAT,
        WakeNotice::Settled {
            run: wake_run(RUN),
            state: RunState::Failed,
            result: None,
            error: Some(REASON.to_string()),
            workspace: None,
            graph_line: None,
            owed_turn: Some("subagent-wake-fixed".to_string()),
        },
    );
    wake.enqueue(CHAT, message("three"));

    let mut batches = Vec::new();
    while wake.begin_delivery(CHAT) {
        let taken = wake.take_for_delivery(CHAT).expect("a batch");
        wake.clear_if_in_flight(CHAT, &taken.turn_id);
        batches.push((taken.notices.len(), taken.turn_id));
    }
    let sizes: Vec<usize> = batches.iter().map(|(size, _)| *size).collect();
    assert_eq!(sizes, vec![2, 1, 1]);
    assert_eq!(batches[1].1, "subagent-wake-fixed");
    assert_ne!(batches[0].1, batches[2].1);
}
