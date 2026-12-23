//! What a routine's run becomes for each way its turn can end, and what
//! happens to the slots it cannot use.

use std::sync::Arc;
use std::time::Duration;

use super::{
    MemberChats, RoutinePost, RoutinePostError, RoutineTurn, MISSED_REASON, OVERLAP_REASON,
};
use crate::automation::model::{Automation, Run, RunStatus, RunTrigger, Schedule};
use crate::automation::routines::RoutineDraft;
use crate::automation::scope::{Missed, CHAT_DEFAULT_TIMEOUT_MS};
use crate::automation::service::AutomationService;
use crate::automation::test_support::{
    hourly, no_history, run_settled, test_engine_with_chats, FakeChats, TestEngine,
};
use crate::crew::model::MemberId;

const HOUR: i64 = 3_600_000;

fn engine(chats: &Arc<FakeChats>) -> TestEngine {
    let chats: Arc<dyn MemberChats> = chats.clone();
    test_engine_with_chats(Some(chats))
}

fn routine(te: &TestEngine, draft: RoutineDraft) -> Automation {
    AutomationService::new(te.engine.clone(), no_history())
        .save_routine(&MemberId::parse("ana").unwrap(), None, draft, Some(true))
        .unwrap()
}

/// The run of one routine whose turn ends with `reply`.
async fn run_with(reply: Result<RoutineTurn, RoutinePostError>) -> Run {
    let te = engine(&FakeChats::answering(Some(reply)));
    let a = routine(&te, hourly("Digest", "hi"));
    let run = te.engine.start_run(&a, RunTrigger::Manual, 1_000).unwrap();
    run_settled(&te.store, &run.id).await
}

async fn posted(chats: &FakeChats) {
    for _ in 0..500 {
        if !chats.posts.lock().is_empty() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("no turn was posted");
}

#[tokio::test]
async fn a_delivered_turn_keeps_its_chat_and_summary_on_the_run() {
    let chats = FakeChats::delivering();
    let te = engine(&chats);
    let a = routine(&te, hourly("Digest", "Today is {{trigger.scheduled_for}}."));
    let run = te.engine.start_run(&a, RunTrigger::Manual, 1_000).unwrap();
    let run = run_settled(&te.store, &run.id).await;

    assert_eq!((run.status, run.stop_reason), (RunStatus::Succeeded, None));
    assert_eq!(run.conversation_id.as_deref(), Some("chat-ana"));
    assert_eq!(run.summary.as_deref(), Some("Sent the digest."));
    let posts = chats.posts.lock();
    let [(member, post)] = posts.as_slice() else {
        panic!("one turn per run, got {}", posts.len());
    };
    let RoutinePost {
        run_id,
        routine_name,
        text,
        timeout,
    } = post;
    assert_eq!((member.as_str(), routine_name.as_str()), ("ana", "Digest"));
    assert_eq!(run_id, &run.id);
    assert!(
        text.starts_with("Today is ") && !text.contains("{{"),
        "{text}"
    );
    assert_eq!(*timeout, Duration::from_millis(CHAT_DEFAULT_TIMEOUT_MS));
}

#[tokio::test]
async fn a_turn_that_cannot_start_now_is_skipped_and_counts_no_error() {
    for (error, reason) in [
        (RoutinePostError::Paused, "paused"),
        (RoutinePostError::Busy, "member_busy"),
    ] {
        let te = engine(&FakeChats::answering(Some(Err(error))));
        let a = routine(&te, hourly("Digest", "hi"));
        let run = te.engine.start_run(&a, RunTrigger::Manual, 1_000).unwrap();
        let run = run_settled(&te.store, &run.id).await;
        assert_eq!(
            (run.status, run.stop_reason.as_deref()),
            (RunStatus::Skipped, Some(reason))
        );
        let after = te.store.get(&a.id).unwrap().unwrap();
        assert_eq!((after.consecutive_errors, after.unseen_failures), (0, 0));
    }
}

#[tokio::test]
async fn a_turn_that_fails_gives_its_bare_reason() {
    let gone = run_with(Err(RoutinePostError::MemberGone)).await;
    let refused = run_with(Err(RoutinePostError::Unavailable("chat_unavailable"))).await;
    let late = run_with(Err(RoutinePostError::TimedOut)).await;
    let broken = run_with(Err(RoutinePostError::Unavailable("turn_failed"))).await;
    for (run, reason) in [
        (&gone, "member_gone"),
        (&refused, "chat_unavailable"),
        (&late, "still_working"),
        (&broken, "turn_failed"),
    ] {
        assert_eq!(
            (run.status, run.stop_reason.as_deref()),
            (RunStatus::Failed, Some(reason))
        );
    }
    // A turn that started keeps its chat, however it ended.
    assert_eq!(late.conversation_id.as_deref(), Some("chat-ana"));
    assert_eq!(broken.conversation_id.as_deref(), Some("chat-ana"));
    assert_eq!(gone.conversation_id, None);
    assert_eq!(refused.conversation_id, None);
}

#[tokio::test]
async fn a_run_links_to_its_chat_while_it_works_and_after_a_crash() {
    let chats = FakeChats::answering(None);
    let te = engine(&chats);
    let a = routine(&te, hourly("Digest", "hi"));
    let run = te.engine.start_run(&a, RunTrigger::Manual, 1_000).unwrap();
    assert_eq!(run.conversation_id, None);
    let mut changes = te.engine.subscribe();
    posted(&chats).await;
    let working = te.store.get_run(&run.id).unwrap().unwrap();
    assert_eq!(working.status, RunStatus::Running);
    assert_eq!(working.conversation_id.as_deref(), Some("chat-ana"));
    let told = changes.try_recv().unwrap();
    assert_eq!(told.automation_id, Some(a.id), "watchers hear of the chat");

    // What the next boot does with the run of a host that died now.
    te.store.reconcile_stranded(2_000).unwrap();
    let stranded = te.store.get_run(&run.id).unwrap().unwrap();
    assert_eq!(
        (stranded.status, stranded.stop_reason.as_deref()),
        (RunStatus::Failed, Some("stranded"))
    );
    assert_eq!(stranded.conversation_id.as_deref(), Some("chat-ana"));
}

/// A routine whose only slot is `HOUR`.
fn once() -> RoutineDraft {
    RoutineDraft {
        when: Schedule::At { at: HOUR }.into(),
        ..hourly("Digest", "hi")
    }
}

#[tokio::test]
async fn a_one_time_routine_that_cannot_run_at_its_time_fails_visibly() {
    for (error, reason) in [
        (RoutinePostError::Paused, "paused"),
        (RoutinePostError::Busy, "member_busy"),
    ] {
        let te = engine(&FakeChats::answering(Some(Err(error))));
        let a = routine(&te, once());
        te.clock.set(HOUR);
        te.engine.tick();
        let runs = te.store.list_runs(&a.id, 10).unwrap();
        assert_eq!(runs.len(), 1);
        let run = run_settled(&te.store, &runs[0].id).await;
        assert_eq!(
            (run.status, run.stop_reason.as_deref()),
            (RunStatus::Failed, Some(reason))
        );
        let after = te.store.get(&a.id).unwrap().unwrap();
        assert_eq!(after.unseen_failures, 1);
        assert_eq!(after.last_run.unwrap().status, RunStatus::Failed);
        assert_eq!((after.enabled, after.next_run_at), (false, None));

        // Trying it by hand while the member is busy is no lost slot.
        let tried = te.engine.start_run(&a, RunTrigger::Manual, HOUR).unwrap();
        let tried = run_settled(&te.store, &tried.id).await;
        assert_eq!(tried.status, RunStatus::Skipped);
    }
}

#[tokio::test]
async fn a_one_time_slot_during_a_run_of_the_same_routine_fails_visibly() {
    let chats = FakeChats::answering(None);
    let te = engine(&chats);
    let a = routine(&te, once());
    let first = te.engine.start_run(&a, RunTrigger::Manual, 1_000).unwrap();
    posted(&chats).await;
    let slot = te
        .engine
        .start_run(&a, RunTrigger::Scheduled, HOUR)
        .unwrap();
    assert_eq!(
        (slot.status, slot.stop_reason.as_deref()),
        (RunStatus::Failed, Some(OVERLAP_REASON))
    );
    assert_eq!(te.store.get(&a.id).unwrap().unwrap().unseen_failures, 1);
    assert!(te.engine.cancel_run(&first.id));
    run_settled(&te.store, &first.id).await;
    assert_eq!(chats.posts.lock().len(), 1);
}

#[tokio::test]
async fn a_cancelled_run_cancels_the_turn() {
    let chats = FakeChats::answering(None);
    let te = engine(&chats);
    let a = routine(&te, hourly("Digest", "hi"));
    let run = te.engine.start_run(&a, RunTrigger::Manual, 1_000).unwrap();
    posted(&chats).await;
    assert!(te.engine.cancel_run(&run.id));
    let run = run_settled(&te.store, &run.id).await;
    assert_eq!(run.status, RunStatus::Cancelled);
    assert_eq!(run.conversation_id.as_deref(), Some("chat-ana"));
}

#[tokio::test]
async fn a_run_without_a_home_or_a_host_reaches_no_chat() {
    let homeless = Arc::new(FakeChats {
        home: None,
        reply: parking_lot::Mutex::new(None),
        posts: parking_lot::Mutex::default(),
    });
    for (te, reason) in [
        (engine(&homeless), "member_gone"),
        (test_engine_with_chats(None), "routines_unavailable"),
    ] {
        let a = routine(&te, hourly("Digest", "hi"));
        let run = te.engine.start_run(&a, RunTrigger::Manual, 1_000).unwrap();
        let run = run_settled(&te.store, &run.id).await;
        assert_eq!(
            (run.status, run.stop_reason.as_deref()),
            (RunStatus::Failed, Some(reason))
        );
    }
    assert!(homeless.posts.lock().is_empty());
}

#[tokio::test]
async fn a_slot_during_the_members_turn_is_skipped() {
    let chats = FakeChats::answering(None);
    let te = engine(&chats);
    let a = routine(&te, hourly("Digest", "hi"));
    let first = te.engine.start_run(&a, RunTrigger::Manual, 1_000).unwrap();
    posted(&chats).await;
    let second = te
        .engine
        .start_run(&a, RunTrigger::Scheduled, HOUR)
        .unwrap();
    assert_eq!(
        (second.status, second.stop_reason.as_deref()),
        (RunStatus::Skipped, Some(OVERLAP_REASON))
    );
    assert!(te.engine.cancel_run(&first.id));
    run_settled(&te.store, &first.id).await;
    assert_eq!(chats.posts.lock().len(), 1);
}

/// The runs of an hourly routine whose host is back at `now`.
async fn after_sleep(missed: Missed, now: i64) -> (Vec<Run>, Automation, usize) {
    let chats = FakeChats::delivering();
    let te = engine(&chats);
    let draft = RoutineDraft {
        missed,
        ..hourly("Digest", "hi")
    };
    let a = routine(&te, draft);
    te.clock.set(now);
    te.engine.tick();
    let mut runs = Vec::new();
    for run in te.store.list_runs(&a.id, 10).unwrap() {
        runs.push(run_settled(&te.store, &run.id).await);
    }
    let after = te.store.get(&a.id).unwrap().unwrap();
    let posts = chats.posts.lock().len();
    (runs, after, posts)
}

#[tokio::test]
async fn missed_slots_run_once_unless_the_routine_skips_them() {
    let back = 5 * HOUR + 20 * 60_000;
    let (runs, after, posts) = after_sleep(Missed::RunOnce, back).await;
    assert_eq!((runs.len(), posts), (1, 1));
    assert_eq!(runs[0].status, RunStatus::Succeeded);
    assert_eq!(after.next_run_at, Some(6 * HOUR));

    let (runs, after, posts) = after_sleep(Missed::Skip, back).await;
    assert_eq!((runs.len(), posts), (1, 0));
    assert_eq!(
        (runs[0].status, runs[0].stop_reason.as_deref()),
        (RunStatus::Skipped, Some(MISSED_REASON))
    );
    assert_eq!(after.next_run_at, Some(6 * HOUR));

    // A few minutes late is on time.
    let (runs, _, posts) = after_sleep(Missed::Skip, HOUR + 14 * 60_000).await;
    assert_eq!((runs.len(), posts), (1, 1));
    assert_eq!(runs[0].status, RunStatus::Succeeded);
}

#[tokio::test]
async fn a_missed_one_time_routine_that_skips_is_over() {
    let te = engine(&FakeChats::delivering());
    let a = routine(
        &te,
        RoutineDraft {
            when: Schedule::At { at: HOUR }.into(),
            missed: Missed::Skip,
            ..hourly("Digest", "hi")
        },
    );
    te.clock.set(2 * HOUR);
    te.engine.tick();
    let after = te.store.get(&a.id).unwrap().unwrap();
    assert_eq!((after.enabled, after.next_run_at), (false, None));
    let runs = te.store.list_runs(&a.id, 10).unwrap();
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].stop_reason.as_deref(), Some(MISSED_REASON));
}
