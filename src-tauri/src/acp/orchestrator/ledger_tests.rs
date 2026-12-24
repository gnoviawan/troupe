//! The durable run ledger: file round trip, the boot interrupt, the
//! once-per-boot continue claim, and pruning.

use std::collections::BTreeMap;
use std::path::Path;

use super::*;
use crate::acp::subagents::SubagentWorkspaceMode;

const DAY_MS: u64 = 24 * 60 * 60 * 1000;

pub(crate) fn entry(id: &str, state: LedgerState, started_at: u64) -> LedgerEntry {
    LedgerEntry {
        run_id: id.to_string(),
        root_chat_id: "chat-1".to_string(),
        parent_session_id: "chat-1".to_string(),
        parent_run_id: None,
        depth: 1,
        work_turn: Some("crew-1".to_string()),
        child_session_id: Some(format!("child-{id}")),
        child_cwd: "/tmp/work".to_string(),
        agent: SubagentAgent {
            name: "Mock Sub".to_string(),
            config_id: Some("mock-sub".to_string()),
            agent_id: "agent-child".to_string(),
        },
        profile_id: "mock-sub".to_string(),
        model: Some("fast".to_string()),
        title: format!("Run {id}"),
        task: "do the thing".to_string(),
        workspace: SubagentWorkspace {
            mode: SubagentWorkspaceMode::Worktree,
            path: Some("/tmp/work/.termul/worktrees/sub-1".to_string()),
            branch: Some("troupe/sub/sub-1".to_string()),
            base: Some("main @ 42be01e".to_string()),
            diff_stat: None,
        },
        base_commit: Some("42be01e".to_string()),
        state,
        started_at,
        ended_at: state.is_finished().then_some(started_at + 10),
        result: (state == LedgerState::Completed).then(|| "done".to_string()),
        error: (state == LedgerState::Failed).then(|| "boom".to_string()),
        continued_boot: None,
        resumes: 0,
        owed_wake: None,
    }
}

#[test]
fn entries_round_trip_through_the_file() {
    let dir = tempfile::tempdir().unwrap();
    let store = RunLedgerStore::open(dir.path());
    let running = entry("sub-a", LedgerState::Running, 100);
    let done = entry("sub-b", LedgerState::Completed, 200);
    let failed = entry("sub-c", LedgerState::Failed, 300);
    store.upsert(running.clone(), 1_000);
    store.upsert(done.clone(), 1_000);
    store.upsert(failed.clone(), 1_000);

    let reopened = RunLedgerStore::open(dir.path());
    assert_eq!(reopened.entries(), vec![running, done, failed]);
    assert!(dir.path().join(FILE_NAME).is_file());
}

#[test]
fn a_wake_stays_owed_until_the_chat_was_told_or_the_run_ends_again() {
    let dir = tempfile::tempdir().unwrap();
    let store = RunLedgerStore::open(dir.path());
    let done = entry("sub-a", LedgerState::Completed, 100);
    let ended_at = done.ended_at.unwrap();
    let mut owing = done.clone();
    owing.owed_wake = Some(OwedWake::new(ended_at));
    store.upsert(owing.clone(), 1_000);
    // A later write of the same end, e.g. with its diff stat.
    store.upsert(done.clone(), 1_000);
    assert_eq!(store.get("sub-a"), Some(owing.clone()));

    let sent = store.stage_owed(|_, owed| owed.ended_at == ended_at, Some("turn-1"));
    store.commit(sent.expect("one is owed")).unwrap();
    let owed = RunLedgerStore::open(dir.path())
        .get("sub-a")
        .unwrap()
        .owed_wake;
    assert_eq!(owed.unwrap().turn_id.as_deref(), Some("turn-1"));
    assert!(store
        .stage_owed(|_, owed| owed.ended_at != ended_at, None)
        .is_none());
    assert!(store.stage_owed(|_, _| true, None).is_some());
    store.upsert(done.clone(), 1_000);
    assert_eq!(store.get("sub-a"), Some(done));

    store.upsert(owing, 1_000);
    store.upsert(entry("sub-a", LedgerState::Running, 100), 1_000);
    assert_eq!(store.get("sub-a").unwrap().owed_wake, None);
}

#[test]
fn a_run_round_trips_through_its_entry() {
    for state in [
        LedgerState::Completed,
        LedgerState::Cancelled,
        LedgerState::Failed,
        LedgerState::Interrupted,
    ] {
        let original = entry("sub-a", state, 100);
        let run = original.to_run();
        assert!(!run.is_live());
        assert_eq!(run.is_interrupted(), state == LedgerState::Interrupted);
        assert_eq!(LedgerEntry::from_run(&run), original, "{state:?}");
    }
}

#[test]
fn a_restored_running_entry_is_an_interrupted_run() {
    let run = entry("sub-a", LedgerState::Running, 100).to_run();
    assert!(run.is_interrupted());
    let summary = run.summary(0);
    assert_eq!(
        summary.state,
        crate::acp::orchestrator::run::RunState::Interrupted
    );
    assert!(!summary.state.is_terminal());
    assert_eq!(summary.ended_at, None);
}

#[test]
fn a_long_result_is_tail_capped_on_disk() {
    let mut run = entry("sub-a", LedgerState::Completed, 100).to_run();
    let long = format!("{}END", "x".repeat(MAX_LEDGER_RESULT_CHARS + 50));
    run.result = Some(long);
    let stored = LedgerEntry::from_run(&run).result.unwrap();
    assert_eq!(stored.chars().count(), MAX_LEDGER_RESULT_CHARS);
    assert!(stored.ends_with("END"));
}

#[test]
fn boot_interrupts_only_running_entries_and_saves_them() {
    let dir = tempfile::tempdir().unwrap();
    let store = RunLedgerStore::open(dir.path());
    store.upsert(entry("sub-a", LedgerState::Running, 100), 1_000);
    store.upsert(entry("sub-b", LedgerState::Completed, 200), 1_000);
    store.upsert(entry("sub-c", LedgerState::Interrupted, 50), 1_000);

    let interrupted = store.interrupt_running(2_000);
    let ids: Vec<&str> = interrupted.iter().map(|e| e.run_id.as_str()).collect();
    assert_eq!(ids, vec!["sub-c", "sub-a"], "oldest start first");

    let reopened = RunLedgerStore::open(dir.path());
    assert_eq!(
        reopened.get("sub-a").unwrap().state,
        LedgerState::Interrupted
    );
    assert_eq!(reopened.get("sub-b").unwrap().state, LedgerState::Completed);
}

#[test]
fn the_continue_prompt_is_claimed_once_per_boot_on_disk() {
    let dir = tempfile::tempdir().unwrap();
    let store = RunLedgerStore::open(dir.path());
    store.upsert(entry("sub-a", LedgerState::Interrupted, 100), 1_000);

    assert_eq!(store.claim_continue("sub-a", "boot-1"), ContinueClaim::Send);
    assert_eq!(store.claim_continue("sub-a", "boot-1"), ContinueClaim::Skip);
    // The claim is on disk: the same boot replaying from the file skips too.
    let reopened = RunLedgerStore::open(dir.path());
    assert_eq!(
        reopened.claim_continue("sub-a", "boot-1"),
        ContinueClaim::Skip
    );
    // A later boot may continue again, up to the restart cap.
    assert_eq!(
        reopened.claim_continue("sub-a", "boot-2"),
        ContinueClaim::Send
    );
    assert_eq!(
        reopened.claim_continue("sub-a", "boot-3"),
        ContinueClaim::Send
    );
    assert_eq!(
        reopened.claim_continue("sub-a", "boot-4"),
        ContinueClaim::Exhausted(MAX_RESUMES)
    );
    // Not interrupted, or unknown: nothing to claim.
    store.upsert(entry("sub-b", LedgerState::Completed, 100), 1_000);
    assert_eq!(store.claim_continue("sub-b", "boot-9"), ContinueClaim::Skip);
    assert_eq!(store.claim_continue("sub-x", "boot-9"), ContinueClaim::Skip);
}

#[test]
fn a_snapshot_keeps_the_store_owned_resume_fields() {
    let store = RunLedgerStore::in_memory();
    store.upsert(entry("sub-a", LedgerState::Interrupted, 100), 1_000);
    assert_eq!(store.claim_continue("sub-a", "boot-1"), ContinueClaim::Send);
    store.upsert(entry("sub-a", LedgerState::Running, 100), 1_000);
    let stored = store.get("sub-a").unwrap();
    assert_eq!(stored.state, LedgerState::Running);
    assert_eq!(stored.continued_boot.as_deref(), Some("boot-1"));
    assert_eq!(stored.resumes, 1);
}

#[test]
fn a_deleted_chat_is_not_written_again() {
    let store = RunLedgerStore::in_memory();
    store.upsert(entry("sub-a", LedgerState::Running, 100), 1_000);
    let mut other = entry("sub-b", LedgerState::Running, 100);
    other.root_chat_id = "chat-2".to_string();
    store.upsert(other, 1_000);
    let write = store
        .stage_remove_root("chat-1")
        .expect("the chat had a run");
    store.commit_logged(write);
    assert!(store.get("sub-a").is_none());

    // A run still live at the delete settles later: nothing of it comes back.
    store.upsert(entry("sub-a", LedgerState::Completed, 100), 2_000);
    assert!(store.get("sub-a").is_none());
    assert_eq!(store.get("sub-b").unwrap().state, LedgerState::Running);
}

#[test]
fn a_removed_run_leaves_the_file() {
    let dir = tempfile::tempdir().unwrap();
    let store = RunLedgerStore::open(dir.path());
    store.upsert(entry("sub-a", LedgerState::Running, 100), 1_000);
    let write = store.stage_remove("sub-a").expect("the run was there");
    store.commit(write).expect("the removal is saved");
    assert!(store.stage_remove("sub-a").is_none());
    assert!(RunLedgerStore::open(dir.path()).entries().is_empty());
}

#[test]
fn a_corrupt_file_is_set_aside_and_the_ledger_starts_empty() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join(FILE_NAME), b"{not json").unwrap();
    let store = RunLedgerStore::open(dir.path());
    assert!(store.entries().is_empty());
    store.upsert(entry("sub-a", LedgerState::Completed, 100), 1_000);
    assert_eq!(RunLedgerStore::open(dir.path()).entries().len(), 1);
}

#[test]
fn pruning_keeps_seven_days_or_the_newest_five_hundred() {
    let now = 30 * DAY_MS;
    let old = now - 8 * DAY_MS;
    let recent = now - DAY_MS;

    // 600 old finished runs: only the newest 500 stay.
    let mut runs = BTreeMap::new();
    for index in 0..600u64 {
        let id = format!("old-{index:04}");
        runs.insert(id.clone(), entry(&id, LedgerState::Completed, old + index));
    }
    // Running and interrupted runs are never pruned, however old.
    runs.insert("live".to_string(), entry("live", LedgerState::Running, 0));
    runs.insert(
        "paused".to_string(),
        entry("paused", LedgerState::Interrupted, 0),
    );
    prune(&mut runs, now);
    assert_eq!(runs.len(), KEEP_FINISHED_MIN + 2);
    assert!(runs.contains_key("live") && runs.contains_key("paused"));
    assert!(!runs.contains_key("old-0099"), "the oldest went");
    assert!(runs.contains_key("old-0100"), "the newest 500 stayed");

    // An old run whose parent chat was not told yet stays until it was.
    let mut owed = entry("owed", LedgerState::Failed, 0);
    owed.owed_wake = Some(OwedWake::new(0));
    runs.insert("owed".to_string(), owed);
    prune(&mut runs, now);
    assert!(runs.contains_key("owed"));
    runs.get_mut("owed").unwrap().owed_wake = None;
    prune(&mut runs, now);
    assert!(!runs.contains_key("owed"));

    // 600 finished runs within seven days: all stay.
    let mut runs = BTreeMap::new();
    for index in 0..600u64 {
        let id = format!("new-{index:04}");
        runs.insert(id.clone(), entry(&id, LedgerState::Failed, recent + index));
    }
    prune(&mut runs, now);
    assert_eq!(runs.len(), 600);
}

#[test]
fn upsert_prunes_as_it_writes() {
    let store = RunLedgerStore::in_memory();
    let now = 30 * DAY_MS;
    for index in 0..(KEEP_FINISHED_MIN as u64 + 3) {
        let id = format!("old-{index:04}");
        store.upsert(entry(&id, LedgerState::Cancelled, index), now);
    }
    assert_eq!(store.entries().len(), KEEP_FINISHED_MIN);
}

#[test]
fn a_result_within_the_live_cap_survives_whole() {
    let mut run = entry("sub-a", LedgerState::Completed, 100).to_run();
    let long = format!("START{}END", "x".repeat(12_000));
    run.result = Some(long.clone());
    assert_eq!(
        LedgerEntry::from_run(&run).result.as_deref(),
        Some(long.as_str())
    );
}

/// Replace the ledger file with a directory, so every later write fails.
fn break_the_file(dir: &Path) {
    let path = dir.join(FILE_NAME);
    std::fs::remove_file(&path).unwrap();
    std::fs::create_dir_all(path.join("blocker")).unwrap();
}

#[test]
fn an_unsaved_continue_claim_is_not_a_send() {
    let dir = tempfile::tempdir().unwrap();
    let store = RunLedgerStore::open(dir.path());
    store.upsert(entry("sub-a", LedgerState::Interrupted, 100), 1_000);
    break_the_file(dir.path());
    let claim = store.claim_continue("sub-a", "boot-1");
    assert!(
        matches!(&claim, ContinueClaim::Unsaved(error) if error.contains("could not be saved")),
        "{claim:?}"
    );
}

#[test]
fn a_corrupt_file_that_cannot_be_set_aside_is_never_overwritten() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(FILE_NAME);
    std::fs::write(&path, b"{\"runs\": [ truncated").unwrap();
    let store =
        RunLedgerStore::open_with(dir.path(), |_, _| Err(std::io::Error::other("disk full")));
    assert!(store.entries().is_empty());
    store.upsert(entry("sub-a", LedgerState::Completed, 100), 1_000);
    let write = store.stage_upsert(entry("sub-b", LedgerState::Running, 200), 1_000);
    assert!(
        store.commit(write).is_err(),
        "a read-only store refuses writes"
    );
    assert_eq!(
        std::fs::read(&path).unwrap(),
        b"{\"runs\": [ truncated",
        "the original bytes survive"
    );
    // In memory the store still works.
    assert_eq!(store.entries().len(), 2);
}

#[test]
fn an_older_snapshot_never_overwrites_a_newer_one() {
    let dir = tempfile::tempdir().unwrap();
    let store = RunLedgerStore::open(dir.path());
    let older = store.stage_upsert(entry("sub-a", LedgerState::Running, 100), 1_000);
    let newer = store.stage_upsert(entry("sub-a", LedgerState::Completed, 100), 1_000);
    store.commit(newer).unwrap();
    store.commit(older).unwrap();
    let reopened = RunLedgerStore::open(dir.path());
    assert_eq!(reopened.get("sub-a").unwrap().state, LedgerState::Completed);
}
