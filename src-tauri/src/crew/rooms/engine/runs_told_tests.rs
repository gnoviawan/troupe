//! What a person hears of a routine in a group: one push for each run, with the
//! routine's name before what it brought, and what the list of groups says of the
//! run that ended last.

use super::*;
use crate::crew::circles::WORKED_STEPS;
use crate::crew::rooms::model::ByRoutine;

const PLAN: &str = "Plan for the week";

impl Room {
    /// Ana gets the message of the run `run`.
    async fn runs(&self, run: &str) -> Turn {
        let by = ByRoutine {
            id: "a-routine".to_string(),
            name: PLAN.to_string(),
            run_id: run.to_string(),
        };
        // After a start the queue opens by itself.
        self.host
            .wait("an open queue", || self.host.engine.is_open())
            .await;
        let posted = self.host.engine.post_routine(GROUP, None, "Post it.", &by);
        posted.unwrap()
    }

    /// The run `run` begins, brings `text` and ends.
    async fn brings(&mut self, run: &str, text: &str) -> Turn {
        let turn = self.runs(run).await;
        self.host.runs(&turn).await;
        self.host.say("ana", text);
        release(&mut self.ends);
        self.host.ended(&turn.id).await
    }

    /// The queue stops waiting for `turn`, and Ana works on.
    async fn outlives(&self, turn: &Turn) {
        self.host.runs(turn).await;
        self.host
            .until(&turn.id, |turn| turn.chat_id.is_some())
            .await;
        tokio::time::pause();
        tokio::time::advance(MAX_RUN + ROUND).await;
        tokio::time::resume();
        let turn = self.host.ended(&turn.id).await;
        assert_eq!(turn.reason.as_deref(), Some("still_working"));
    }

    /// What came in the group after `turn` took too long.
    fn after(&self, turn: &Turn) -> Vec<Turn> {
        let entries = self.host.engine.store.page(GROUP, None, 50);
        let turns = entries.unwrap().entries.into_iter();
        let turns = turns.filter_map(|entry| match entry {
            Entry::Turn(turn) => Some(*turn),
            Entry::Message(_) => None,
        });
        let of_turn = turns.filter(|it| it.follows.as_ref() == Some(&turn.id));
        of_turn.collect()
    }

    /// Waits until `count` runs were told, and for one more that is wrong. The end
    /// of a turn in a group's chat is a push too here: that it is none is known to
    /// the crew that is installed (`is_place_chat`), and a test has none.
    async fn has_told(&self, count: usize) {
        let told = || {
            let heard = self.pushes.heard.lock();
            let runs = heard.iter().filter(|it| it.id.starts_with("routine-"));
            runs.count()
        };
        self.host.wait("the push", || told() >= count).await;
        self.host.quiet().await;
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert_eq!(told(), count);
        self.pushes
            .heard
            .lock()
            .retain(|it| it.id.starts_with("routine-"));
    }

    fn keeps_to_itself(&self, does: bool) {
        let mut group = self.host.crew.state().group(GROUP).cloned().unwrap();
        group.keeps_to_itself = does;
        self.host.crew.upsert_group(group).unwrap();
    }

    /// The group in the list of groups.
    fn listed(&self) -> Value {
        let list = watch::groups_value(&self.host.crew, &self.host.engine.store);
        list["groups"][0].clone()
    }

    fn last_run(&self) -> Value {
        self.listed()["routineEnded"].clone()
    }
}

#[tokio::test]
async fn a_run_is_one_push_that_says_what_it_brought() {
    let (turns, ends) = holds(2);
    let mut room = Room::new(turns, ends).await;
    let typed = room.host.send("Is it open?", &[]).remove(0);
    room.host.runs(&typed).await;
    room.host.say("ana", "Yes.");
    release(&mut room.ends);
    room.host.ended(&typed.id).await;
    room.has_told(0).await;
    assert_eq!(room.last_run(), Value::Null, "nothing ran yet");

    let ended = room.brings("run-1", "**Monday:** the shop window.").await;
    room.has_told(1).await;
    let event = room.pushes.heard.lock()[0].clone();
    assert_eq!(event.id, "routine-run-1");
    assert_eq!(event.kind, Kind::TurnFinished);
    assert_eq!(event.chat_title.as_deref(), Some("Launch"));
    assert_eq!(event.chat, Some(group_chat_of("ana")));
    let hidden = "Member ana answered.".to_string();
    let shown = "Plan for the week: Monday: the shop window.".to_string();
    assert_eq!(room.pushes.says(&room.host, 0), [shown, hidden.clone()]);
    let last = json!({
        "runId": "run-1", "id": "a-routine", "name": PLAN, "at": ended.finished_at, "how": "done"
    });
    assert_eq!(room.last_run(), last);

    room.keeps_to_itself(true);
    let kept = room.pushes.says(&room.host, 0);
    assert_eq!(kept, [hidden.clone(), hidden], "it stays in the group");
    assert_eq!(room.last_run(), Value::Null);
}

#[tokio::test]
async fn the_list_says_which_last_message_a_routine_posted() {
    let (turns, ends) = holds(2);
    let mut room = Room::new(turns, ends).await;
    let turn = room.runs("run-1").await;
    room.host.runs(&turn).await;
    let by_routine = json!({ "memberId": null, "line": "Post it.", "routine": true });
    assert_eq!(room.listed()["last"], by_routine);

    room.host.say("ana", "Monday: the shop window.");
    release(&mut room.ends);
    room.host.ended(&turn.id).await;
    let answer = json!({ "memberId": "ana", "line": "Monday: the shop window." });
    assert_eq!(room.listed()["last"], answer);

    let typed = room.host.send("Is it open?", &[]).remove(0);
    let by_person = json!({ "memberId": null, "line": "Is it open?" });
    assert_eq!(room.listed()["last"], by_person);
    room.host.runs(&typed).await;
    room.host.say("ana", "Yes.");
    release(&mut room.ends);
    room.host.ended(&typed.id).await;
}

#[tokio::test]
async fn a_run_that_fails_is_told_and_its_second_try_is_the_persons() {
    let turns = vec![FakeTurn::Fail("no".to_string())];
    let room = Room::new(turns, VecDeque::new()).await;
    let turn = room.runs("run-1").await;
    let failed = room.host.ended(&turn.id).await;
    assert_eq!(failed.state, TurnState::Failed);
    room.has_told(1).await;
    let wrong = [
        "Plan for the week: Something went wrong while Member ana was working.",
        "Member ana couldn't answer.",
    ];
    assert_eq!(room.pushes.says(&room.host, 0), wrong);
    assert_eq!(room.last_run()["how"], "failed");

    let again = room.host.engine.retry(&turn.id, None).unwrap();
    assert_eq!(room.host.ended(&again.id).await.state, TurnState::Done);
    room.has_told(1).await;
    assert_eq!(room.last_run()["how"], "failed", "the run is over");
}

/// She is not done when the queue stops waiting, so nobody hears that it failed.
#[tokio::test]
async fn a_run_that_takes_too_long_is_told_once_when_it_is_really_over() {
    let (turns, ends) = holds(2);
    let mut room = Room::new(turns, ends).await;
    let turn = room.runs("run-1").await;
    room.outlives(&turn).await;
    room.has_told(0).await;
    assert_eq!(room.last_run(), Value::Null, "it goes on");

    room.host.say("ana", "Four are missing.");
    release(&mut room.ends);
    room.has_told(1).await;
    assert_eq!(room.pushes.heard.lock()[0].id, "routine-run-1");
    let says = room.pushes.says(&room.host, 0);
    assert_eq!(
        says,
        [
            "Plan for the week: Four are missing.",
            "Member ana answered."
        ]
    );
    let end = room.after(&turn).remove(0);
    let last = json!({
        "runId": "run-1", "id": "a-routine", "name": PLAN, "at": end.finished_at, "how": "done"
    });
    assert_eq!(room.last_run(), last);
    let (chat, in_chat) = (group_chat_of("ana"), chat_turn_id(&end.id));
    let engine = &room.host.engine;
    let said = engine.routine_said(&chat, &in_chat, &in_chat).await;
    assert_eq!(said.unwrap().text.as_deref(), Some("Four are missing."));
    let made_in = engine.routine_made_in(&chat, &in_chat);
    assert_eq!(made_in.turns, [chat_turn_id(&turn.id)]);

    // What a helper of hers brings later is no other end of the run.
    let wake = "subagent-wake-1";
    room.host.goes_on_in(&chat, "ana", wake).await;
    room.host.say("ana", "And a fifth.");
    release(&mut room.ends);
    let is_there = || room.after(&turn).len() == 2;
    room.host.wait("what came later", is_there).await;
    room.has_told(1).await;
    assert_eq!(room.last_run(), last);
}

#[tokio::test]
async fn a_long_run_that_ends_without_a_word_is_over_too() {
    let (turns, ends) = holds(1);
    let mut room = Room::new(turns, ends).await;
    let turn = room.runs("run-1").await;
    room.outlives(&turn).await;
    release(&mut room.ends);
    room.has_told(1).await;
    assert_eq!(room.last_run()["how"], "done");
    assert_eq!(room.after(&turn).remove(0).text, None);
}

/// One that never ends is over with the host at the latest, and said nothing.
#[tokio::test]
async fn a_long_run_ends_with_the_host_and_only_once() {
    let (turns, ends) = holds(1);
    let room = Room::new(turns, ends).await;
    let turn = room.runs("run-1").await;
    room.outlives(&turn).await;
    // Killed, so nothing of it is saved.
    let mut room = Room::again(room.killed().await, 0).await;
    for _ in 0..2 {
        let is_over = || room.last_run()["how"] == "failed";
        room.host.wait("the end of the run", is_over).await;
        room.has_told(0).await;
        let after = room.after(&turn);
        assert_eq!(after.len(), 1);
        assert_eq!(after[0].reason.as_deref(), Some("host_stopped"));
        room = room.restarted(0).await;
    }
}

#[tokio::test]
async fn a_run_at_the_limit_of_the_ai_says_that() {
    let room = Room::new(vec![FakeTurn::AtLimit], VecDeque::new()).await;
    let turn = room.runs("run-1").await;
    room.host.ended(&turn.id).await;
    room.has_told(1).await;
    let limit = [
        "Plan for the week: The AI's limit is reached.",
        "Member ana couldn't answer.",
    ];
    assert_eq!(room.pushes.says(&room.host, 0), limit);
}

#[tokio::test]
async fn a_run_that_went_in_circles_says_that() {
    let (turns, ends) = holds(1);
    let room = Room::new(turns, ends).await;
    let turn = room.runs("run-1").await;
    room.host.runs(&turn).await;
    room.host
        .looks_again(&group_chat_of("ana"), "ana", WORKED_STEPS);
    room.host.ended(&turn.id).await;
    room.has_told(1).await;
    let stopped = [
        "Plan for the week: Member ana stopped. The same step gave the same answer 10 times.",
        "Member ana couldn't answer.",
    ];
    assert_eq!(room.pushes.says(&room.host, 0), stopped);
    let last = room.last_run();
    assert_eq!(
        (&last["how"], &last["reason"], &last["times"]),
        (&json!("failed"), &json!("went_in_circles"), &json!(10))
    );
}

/// Also long after the queue stopped waiting for it, and only then.
#[tokio::test]
async fn a_long_run_that_went_in_circles_says_that_once() {
    let (turns, ends) = holds(1);
    let room = Room::new(turns, ends).await;
    let turn = room.runs("run-1").await;
    room.outlives(&turn).await;
    let chat = group_chat_of("ana");
    room.host.looks_again(&chat, "ana", WORKED_STEPS - 1);
    room.has_told(0).await;
    room.host.looks_again(&chat, "ana", 1);
    room.has_told(1).await;
    assert_eq!(room.pushes.heard.lock()[0].id, "routine-run-1");
    let stopped = [
        "Plan for the week: Member ana stopped. The same step gave the same answer 10 times.",
        "Member ana couldn't answer.",
    ];
    assert_eq!(room.pushes.says(&room.host, 0), stopped);
    let last = room.last_run();
    assert_eq!(
        (&last["how"], &last["reason"], &last["times"]),
        (&json!("failed"), &json!("went_in_circles"), &json!(10))
    );
    let after = room.after(&turn);
    assert_eq!(after.len(), 1);
    assert_eq!(after[0].reason.as_deref(), Some("went_in_circles"));
}

#[tokio::test]
async fn a_private_group_and_a_run_that_was_stopped_send_nothing() {
    let (turns, ends) = holds(2);
    let mut room = Room::new(turns, ends).await;
    room.keeps_to_itself(true);
    let ended = room.brings("run-1", "Nobody else may know this.").await;
    assert_eq!(ended.state, TurnState::Done);
    room.has_told(0).await;
    assert_eq!(room.last_run(), Value::Null);

    room.keeps_to_itself(false);
    let turn = room.runs("run-2").await;
    room.host.runs(&turn).await;
    room.host.engine.stop_turn(&turn.id).unwrap();
    room.host.ended(&turn.id).await;
    room.has_told(0).await;
    let last = room.last_run();
    assert_eq!(
        (&last["runId"], &last["how"]),
        (&json!("run-2"), &json!("stopped"))
    );
}

/// As for a routine in a teammate's own chat.
#[tokio::test]
async fn a_run_that_went_with_the_host_sends_nothing() {
    let (turns, ends) = holds(1);
    let room = Room::new(turns, ends).await;
    let turn = room.runs("run-1").await;
    room.host.runs(&turn).await;
    let room = room.restarted(0).await;
    let is_over = || room.last_run()["how"] == "failed";
    room.host.wait("the end of the run", is_over).await;
    room.has_told(0).await;
}
