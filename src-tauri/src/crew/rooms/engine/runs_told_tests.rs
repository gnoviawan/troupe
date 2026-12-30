//! What a person hears of a routine in a group: one push for each run, with the
//! routine's name before what it brought, and what the list of groups says of the
//! run that ended last.

use super::*;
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
