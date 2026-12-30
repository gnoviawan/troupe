//! A routine of a group from its slot to the end of its run: the automation
//! engine on the one side, the queue of the group on the other.

use super::*;
use crate::automation::engine::MemberChats;
use crate::automation::model::{Automation, Run, RunId, RunStatus, RunTrigger};
use crate::automation::scope::Owner;
use crate::automation::service::AutomationService;
use crate::automation::test_support::{
    hourly, no_history, run_settled, test_engine_with_chats, FakeChats, TestEngine,
};
use crate::crew::circles::FAILED_STEPS;
use crate::crew::group_routine;

const HOUR: i64 = 3_600_000;

struct Clock {
    te: TestEngine,
    service: AutomationService,
    routine: Automation,
}

impl Clock {
    /// Who leads the group of `host` answers its one routine.
    fn of(host: &Host) -> Self {
        let chats = FakeChats::answering(None);
        let (rooms, crew) = (Arc::clone(&host.engine), Arc::clone(&host.crew));
        *chats.in_groups.lock() = Some(Box::new(move |to, post, started, cancel| {
            let (rooms, crew) = (Arc::clone(&rooms), Arc::clone(&crew));
            Box::pin(
                async move { group_routine::run(&rooms, &crew, to, post, started, cancel).await },
            )
        }));
        let chats: Arc<dyn MemberChats> = chats;
        let te = test_engine_with_chats(Some(chats));
        let service = AutomationService::new(te.engine.clone(), no_history());
        let owner = Owner::Group(GROUP.to_string());
        let draft = hourly("Plan for the week", "Post the plan.");
        let routine = service.save_routine(owner, None, draft, Some(true));
        let routine = routine.unwrap();
        Self {
            te,
            service,
            routine,
        }
    }

    fn slot(&self) -> RunId {
        let engine = &self.te.engine;
        let run = engine.start_run(&self.routine, RunTrigger::Scheduled, HOUR);
        run.unwrap().id
    }

    fn run(&self, id: &RunId) -> Run {
        self.te.store.get_run(id).unwrap().unwrap()
    }

    async fn ended(&self, id: &RunId) -> Run {
        run_settled(&self.te.store, id).await
    }

    /// How a slot ends that the group cannot use.
    async fn refused(&self) -> (RunStatus, Option<String>) {
        let run = self.ended(&self.slot()).await;
        (run.status, run.stop_reason)
    }
}

impl Host {
    fn change_group(&self, change: impl FnOnce(&mut CrewGroup)) {
        let mut group = self.crew.state().group(GROUP).cloned().unwrap();
        change(&mut group);
        self.crew.upsert_group(group).unwrap();
    }

    fn count(&self) -> usize {
        let page = self.engine.store.page(GROUP, None, 100).unwrap();
        page.entries.len()
    }
}

#[tokio::test]
async fn a_run_ends_with_the_answer_and_its_next_slot_waits_for_that() {
    let host = host_with_history(&["ana", "ben"], "ana").await;
    let (turns, mut ends) = holds(1);
    let ana = host.agent("ana", turns);
    let clock = Clock::of(&host);
    let run = clock.slot();
    let turn = host.first(Cause::Message).await;
    host.runs(&turn).await;
    let chat = Some(group_chat_of("ana"));
    host.wait("the chat of the run", || {
        clock.run(&run).conversation_id == chat
    })
    .await;
    assert_eq!(clock.run(&run).status, RunStatus::Running);
    let overlap = Some("overlap".to_string());
    assert_eq!(clock.refused().await, (RunStatus::Skipped, overlap));

    host.say("ana", "\nThe plan is ready.\nMonday: the shop.");
    release(&mut ends);
    let ended = clock.ended(&run).await;
    assert_eq!(
        (ended.status, ended.stop_reason),
        (RunStatus::Succeeded, None)
    );
    assert_eq!(ended.summary.as_deref(), Some("The plan is ready."));
    assert_eq!(host.count(), 2, "one message and one answer");
    assert_eq!(times(&ana, "Group · Launch\n\nPost the plan."), 1);
    let message = host.engine.store.page(GROUP, None, 100).unwrap().entries;
    let message = serde_json::to_value(&message[0]).unwrap();
    assert_eq!(message["routine"]["runId"], run.as_str());
    assert_eq!(message["routine"]["id"], clock.routine.id.as_str());

    // The next slot is another message.
    let next = clock.ended(&clock.slot()).await;
    assert_eq!(next.status, RunStatus::Succeeded);
    assert_eq!(host.count(), 4);
}

#[tokio::test]
async fn a_run_tells_nothing_of_a_group_that_keeps_to_itself() {
    let host = host_with_history(&["ana"], "ana").await;
    host.change_group(|group| group.keeps_to_itself = true);
    let (turns, mut ends) = holds(1);
    host.agent("ana", turns);
    let clock = Clock::of(&host);
    let run = clock.slot();
    let turn = host.first(Cause::Message).await;
    host.runs(&turn).await;
    host.say("ana", "Nobody else may know this.");
    release(&mut ends);
    let ended = clock.ended(&run).await;
    assert_eq!((ended.status, ended.summary), (RunStatus::Succeeded, None));
    let said = host.turn(&turn.id).text;
    assert_eq!(said.as_deref(), Some("Nobody else may know this."));
}

#[tokio::test]
async fn a_slot_in_a_group_at_work_waits_its_turn() {
    let host = host(&["ana"], Some("ana"));
    let (turns, mut ends) = holds(1);
    let ana = host.agent("ana", turns);
    let typed = host.send("First this", &[]).remove(0);
    host.runs(&typed).await;
    let clock = Clock::of(&host);
    let run = clock.slot();
    host.wait("the message", || host.count() == 4).await;
    let turn = host.because(Cause::Message).remove(1);
    assert_eq!(turn.state, TurnState::Queued);
    assert_eq!(clock.run(&run).status, RunStatus::Running);
    assert_eq!(times(&ana, "Post the plan."), 0);
    release(&mut ends);
    assert_eq!(clock.ended(&run).await.status, RunStatus::Succeeded);
    assert_eq!(host.turn(&turn.id).state, TurnState::Done);
}

#[tokio::test]
async fn a_slot_nobody_can_answer_says_why_and_posts_nothing() {
    let host = host(&["ana", "ben"], Some("ana"));
    host.agent("ana", vec![]);
    let clock = Clock::of(&host);
    let skipped = |reason: &str| (RunStatus::Skipped, Some(reason.to_string()));
    host.set_paused("ana", true);
    assert_eq!(clock.refused().await, skipped("paused"));
    host.set_paused("ana", false);
    host.crew.set_paused_until(Some(u64::MAX)).unwrap();
    assert_eq!(clock.refused().await, skipped("paused"));
    host.crew.set_paused_until(None).unwrap();
    host.change_group(|group| group.archived = true);
    assert_eq!(clock.refused().await, skipped("archived"));
    let stored = |clock: &Clock| clock.service.routine(&clock.routine.id).unwrap();
    assert_eq!(stored(&clock).unseen_failures, 0, "it was in nobody's way");

    host.change_group(|group| {
        group.archived = false;
        group.lead = None;
    });
    let nobody = Some("nobody_answers".to_string());
    assert_eq!(clock.refused().await, (RunStatus::Failed, nobody));
    assert_eq!(stored(&clock).unseen_failures, 1);
    assert_eq!(host.count(), 0);

    host.change_group(|group| group.lead = Some("ana".to_string()));
    let run = clock.ended(&clock.slot()).await;
    assert_eq!(run.status, RunStatus::Succeeded);
}

#[tokio::test]
async fn a_stop_on_either_side_ends_both() {
    let host = host(&["ana"], Some("ana"));
    let (mut turns, _ends) = holds(2);
    turns.push(FakeTurn::Fail("no".to_string()));
    host.agent("ana", turns);
    let clock = Clock::of(&host);

    let in_group = clock.slot();
    let turn = host.first(Cause::Message).await;
    host.runs(&turn).await;
    host.engine.stop_turn(&turn.id).unwrap();
    assert_eq!(clock.ended(&in_group).await.status, RunStatus::Cancelled);

    let on_run = clock.slot();
    host.wait("the second turn", || {
        host.because(Cause::Message).len() == 2
    })
    .await;
    let turn = host.because(Cause::Message).remove(1);
    host.runs(&turn).await;
    assert!(clock.service.cancel_routine_run(&on_run).unwrap());
    assert_eq!(clock.ended(&on_run).await.status, RunStatus::Cancelled);
    assert_eq!(host.ended(&turn.id).await.state, TurnState::Stopped);

    let fails = clock.ended(&clock.slot()).await;
    let reason = Some("turn_failed".to_string());
    assert_eq!(
        (fails.status, fails.stop_reason),
        (RunStatus::Failed, reason)
    );
}

/// The next start of the group's queue ends the turn that was left, and says
/// the same.
#[tokio::test]
async fn a_host_that_goes_down_leaves_the_turn_to_its_next_start() {
    let host = host(&["ana"], Some("ana"));
    let (turns, mut ends) = holds(1);
    host.agent("ana", turns);
    let clock = Clock::of(&host);
    let ticks = clock.te.engine.start(&tokio::runtime::Handle::current());
    // Its first step ends what an earlier host left, so it comes before the run.
    tokio::task::yield_now().await;
    let run = clock.slot();
    let turn = host.first(Cause::Message).await;
    host.runs(&turn).await;
    ticks.stop().await;
    let ended = clock.run(&run);
    let reason = Some("host_stopped".to_string());
    assert_eq!(
        (ended.status, ended.stop_reason),
        (RunStatus::Failed, reason)
    );
    assert_eq!(host.turn(&turn.id).state, TurnState::Running);
    release(&mut ends);
}

/// Its next slot comes at its time, and no other before it.
#[tokio::test]
async fn a_run_that_went_in_circles_fails_with_that_and_is_not_tried_again() {
    let host = host(&["ana"], Some("ana"));
    let (turns, _ends) = holds(1);
    let ana = host.agent("ana", turns);
    let clock = Clock::of(&host);
    let run = clock.slot();
    let turn = host.first(Cause::Message).await;
    host.runs(&turn).await;
    host.repeats_a_step(&group_chat_of("ana"), "ana", FAILED_STEPS);
    let ended = clock.ended(&run).await;
    let reason = Some("went_in_circles".to_string());
    assert_eq!(
        (ended.status, ended.stop_reason),
        (RunStatus::Failed, reason)
    );
    host.quiet().await;
    assert_eq!(ana.lock().len(), 1);
}
