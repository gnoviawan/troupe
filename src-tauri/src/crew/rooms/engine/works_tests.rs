//! What a person sees of a job that a member goes on with by itself: its
//! rounds, and what stops, holds back and ends them.

use troupe_protocol::ws::{
    CrewWorkAnswer, CrewWorkFound, CrewWorkPhase, CrewWorkState, CrewWorkWhy,
};

use super::*;
use crate::acp::work_turn::WorkTurn;
use crate::crew::rooms::works::tests::{by_words, told};
use crate::crew::rooms::works::{Press, TurnBy, Wish, Work, WorkError};

#[path = "works_after_tests.rs"]
mod works_after_tests;
#[path = "works_stop_tests.rs"]
mod works_stop_tests;

type Ends = VecDeque<oneshot::Sender<()>>;

impl Host {
    /// The newest job of `member`.
    fn job(&self, member: &str) -> Work {
        let mut jobs = self.engine.store.works().unwrap().into_iter();
        jobs.rfind(|job| job.member_id == member).unwrap()
    }

    async fn until_job(&self, member: &str, what: &str, wanted: impl Fn(&Work) -> bool) -> Work {
        self.wait(what, || wanted(&self.job(member))).await;
        self.job(member)
    }

    /// The member calls the first `done` of three parts done, in the turn that
    /// `chat` runs.
    fn reports(&self, chat: &str, by: TurnBy, done: usize, next: Wish) {
        let running = self.engine.sink.running(chat).unwrap();
        let mut told = told(chat, &running.root.unwrap(), by);
        told.began_at = running.began_at;
        for (at, part) in told.parts.iter_mut().enumerate() {
            part.done = at < done;
            part.found = part.done.then_some(CrewWorkFound::Seen);
        }
        told.next = next;
        self.engine.tell_work(told).unwrap();
    }

    /// A person writes to `member` in its own chat, which runs that turn once it
    /// let go of the one before.
    async fn writes(&self, member: &str) -> tokio::task::JoinHandle<bool> {
        let chat = chat_of(member);
        loop {
            let turn = self.own_turn(member);
            self.wait("the answer", || {
                self.engine.sink.is_busy(&chat) || turn.is_finished()
            })
            .await;
            if !turn.is_finished() {
                return turn;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }

    /// A person asks `member` for all three, and the first answer has one.
    async fn begins_job(&self, member: &str, ends: &mut Ends) {
        let first = self.writes(member).await;
        self.reports(&chat_of(member), by_words(), 1, Wish::GoOn);
        release(ends);
        assert!(first.await.unwrap());
    }

    /// The turn of the `count`th round, once the chat runs it.
    async fn in_round(&self, member: &str, count: usize) -> Turn {
        let runs = |job: &Work| {
            let running = self.engine.sink.running_turn(&job.chat_id);
            job.round_turns.len() == count && running.as_ref() == job.round_turns.last()
        };
        let job = self.until_job(member, "the round", runs).await;
        let row = || {
            let row = self.engine.turn_of(&job.chat_id, job.last_turn());
            row.unwrap().unwrap()
        };
        // The chat runs it a moment before the store says so.
        let is_saved = || row().chat_turn_id.is_some();
        self.wait("the row of the round", is_saved).await;
        row()
    }

    fn press(&self, job: &Work, answer: CrewWorkAnswer) -> Work {
        self.engine.answer_work(&press(job, answer)).unwrap()
    }

    /// `turn` is the last that may hand off, and asks ben.
    fn reaches_limit(&self, mut turn: Turn) {
        turn.hop = 3;
        let ask = Ask {
            target: target(&self.crew.state(), "ben").unwrap(),
            title: TITLE,
            message: "Please",
            chat_turn: "crew-1",
            barred: None,
        };
        let refused = self.engine.store.hand_off(&turn, ask, 3, now()).unwrap();
        assert_eq!(refused.refused, Some(Refused::HopCap));
    }

    /// A person stops what the member's own chat runs.
    async fn stops(&self, member: &str, turn: tokio::task::JoinHandle<bool>) {
        let chat = SessionId(chat_of(member));
        self.acp
            .cancel_prompt(&agent_of(member), chat)
            .await
            .unwrap();
        turn.await.unwrap();
        self.wait("the job to hear it", || {
            !self.engine.sink.has_unheard(&chat_of(member))
        })
        .await;
    }
}

fn press(work: &Work, answer: CrewWorkAnswer) -> Press<'_> {
    Press {
        work: work.id.as_str(),
        rev: work.rev,
        answer,
        rounds: None,
        command: None,
    }
}

fn is_in(phase: CrewWorkPhase) -> impl Fn(&Work) -> bool {
    move |job| job.phase == Some(phase)
}

/// A client shows the message of a round as one by the id the job lists, so it
/// has to be listed while the round runs.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_job_goes_on_in_its_chat_until_it_is_done() {
    let dir = tempfile::tempdir().unwrap();
    let history = history(dir.path(), &["ana"]).await;
    let crew = crew(dir.path(), &["ana"], Some("ana"));
    let host = start(dir, crew, Some(Arc::clone(&history)));
    let (turns, mut ends) = holds(4);
    let ana = host.agent("ana", turns);
    host.begins_job("ana", &mut ends).await;
    for done in 1..=3 {
        host.in_round("ana", done).await;
        let next = if done == 3 { Wish::Done } else { Wish::GoOn };
        host.reports(&chat_of("ana"), TurnBy::Round, done, next);
        release(&mut ends);
    }
    let is_over = |job: &Work| job.state == CrewWorkState::Ended;
    let job = host.until_job("ana", "the end", is_over).await;
    assert_eq!((job.why, job.rounds), (Some(CrewWorkWhy::Done), 3));
    host.quiet().await;
    assert_eq!(ana.lock().len(), 4, "nothing follows");
    assert_eq!(times(&ana, "Round 1 of 10. Done 1 of 3."), 1);
    assert_eq!(times(&ana, "Round 3 of 10. Done 2 of 3."), 1);

    history.flush_all().await.unwrap();
    let records = history.replay_after_async(chat_of("ana"), 0).await;
    let sent: Vec<String> = records
        .unwrap()
        .into_iter()
        .filter(|record| record.type_ == "user_prompt")
        .map(|record| record.payload["turnId"].as_str().unwrap().to_string())
        .collect();
    let shown = [vec![job.turn_id], job.round_turns].concat();
    assert_eq!(sent, shown, "each message is one of the job's");
}

/// A round is held back while the host is full, and a message in the member's
/// own chat never is.
#[tokio::test]
async fn a_message_goes_before_the_round_that_waits() {
    let host = host_for(1, &["ana", "ben"]);
    let _installed = test_install::install(Arc::clone(&host.engine));
    let (turns, mut ends) = holds(3);
    let ana = host.agent("ana", turns);
    let (turns, mut ben_ends) = holds(1);
    host.agent("ben", turns);
    let full = host.send("Go", &["ben"]).remove(0);
    host.runs(&full).await;

    host.begins_job("ana", &mut ends).await;
    let waits = is_in(CrewWorkPhase::FreePlace);
    let first = host.until_job("ana", "the wait", &waits).await;
    let message = host.writes("ana").await;
    let answers = is_in(CrewWorkPhase::YourMessage);
    host.until_job("ana", "the answer", answers).await;
    let told = "You are in the middle of a job: \"Three suppliers\", 1 of 3 done.";
    assert_eq!(times(&ana, told), 1);
    release(&mut ends);
    message.await.unwrap();

    let is_new = |job: &Work| waits(job) && job.open_round != first.open_round;
    let job = host.until_job("ana", "the round after it", is_new).await;
    assert_eq!((job.rounds, job.round_turns.len()), (1, 1));
    release(&mut ben_ends);
    host.in_round("ana", 1).await;
    let after = "The user wrote in this chat since the last round.";
    assert_eq!(times(&ana, after), 1);
}

#[tokio::test]
async fn rounds_take_no_more_places_than_other_work_of_the_host() {
    const MEMBERS: [&str; 4] = ["ana", "ben", "cleo", "dan"];
    let host = host_for(3, &MEMBERS);
    let mut kept = Vec::new();
    for member in MEMBERS {
        let (turns, mut ends) = holds(2);
        host.agent(member, turns);
        host.begins_job(member, &mut ends).await;
        kept.push(ends);
    }
    let on = |phase| {
        let mut members = MEMBERS.to_vec();
        members.retain(|member| host.job(member).phase == Some(phase));
        members
    };
    host.wait("two rounds, and two that wait", || {
        let (run, wait) = (CrewWorkPhase::Round, CrewWorkPhase::FreePlace);
        on(run).len() == 2 && on(wait).len() == 2
    })
    .await;
    // The last place is a person's.
    let waits = on(CrewWorkPhase::FreePlace)[0];
    let message = host.send("And you?", &[waits]).remove(0);
    host.runs(&message).await;
    assert_eq!(on(CrewWorkPhase::Round).len(), 2);
}

#[tokio::test]
async fn a_stop_ends_the_round_that_runs_and_the_one_that_waits() {
    let host = host_for(1, &["ana", "ben"]);
    let (turns, mut ends) = holds(3);
    let ana = host.agent("ana", turns);
    let (turns, mut ben_ends) = holds(1);
    host.agent("ben", turns);
    host.begins_job("ana", &mut ends).await;
    let round = host.in_round("ana", 1).await;
    let stopped = host.press(&host.job("ana"), CrewWorkAnswer::Stop);
    assert_eq!(stopped.why, Some(CrewWorkWhy::Stopped));
    assert_eq!(host.ended(&round.id).await.state, TurnState::Stopped);
    host.wait("the chat", || host.is_free("ana")).await;
    drop(ends.pop_front());

    let full = host.send("Go", &["ben"]).remove(0);
    host.runs(&full).await;
    host.begins_job("ana", &mut ends).await;
    let waits = is_in(CrewWorkPhase::FreePlace);
    let job = host.until_job("ana", "the wait", waits).await;
    host.press(&job, CrewWorkAnswer::Stop);
    release(&mut ben_ends);
    host.quiet().await;
    assert_eq!(ana.lock().len(), 3, "its round never began");
}

/// The user wrote "stop" into it, and reads the answer to that.
#[tokio::test]
async fn a_stop_in_words_lets_the_round_finish_its_reply() {
    let host = host(&["ana", "ben"], None);
    host.let_ask("ana", &["ben"]);
    let (turns, mut ends) = holds(2);
    let ana = host.agent("ana", turns);
    let (work, _release, _) = hold();
    host.agent("ben", vec![work]);
    host.begins_job("ana", &mut ends).await;
    let round = host.in_round("ana", 1).await;
    let asked = host.asked("ana", "ben");
    host.runs(&asked).await;
    host.reports(&chat_of("ana"), by_words(), 1, Wish::UserStopped);
    assert_eq!(host.job("ana").why, Some(CrewWorkWhy::Stopped));
    assert_eq!(host.ended(&asked.id).await.state, TurnState::Stopped);
    assert_eq!(host.turn(&round.id).state, TurnState::Running);
    release(&mut ends);
    assert_eq!(host.ended(&round.id).await.state, TurnState::Done);
    host.quiet().await;
    assert_eq!(ana.lock().len(), 2, "nobody is told of ben's");
}

/// Its report may have begun a turn that goes on with the round. That ends well,
/// or is stopped with the job.
#[tokio::test]
async fn a_stop_in_the_chat_counts_while_a_sub_agent_still_works() {
    let host = host(&["ana"], Some("ana"));
    let (turns, mut ends) = holds(3);
    let ana = host.agent("ana", turns);
    host.begins_job("ana", &mut ends).await;
    let round = host.in_round("ana", 1).await;
    let chat = chat_of("ana");
    let helper = Arc::new(WorkTurn::new(round.chat_turn_id));
    host.engine.sink.helper_works(&chat, &helper);
    let agent = agent_of("ana");
    let stop = host.acp.cancel_prompt(&agent, SessionId(chat.clone()));
    stop.await.unwrap();
    host.wait("the chat", || host.is_free("ana")).await;
    drop(ends.pop_front());

    host.goes_on_in(&chat, "ana", "subagent-wake-1").await;
    drop(helper);
    let _ = ends.pop_front().unwrap().send(());
    let is_over = |job: &Work| job.state == CrewWorkState::Ended;
    let job = host.until_job("ana", "the stop", is_over).await;
    assert_eq!(job.why, Some(CrewWorkWhy::Stopped));
    host.quiet().await;
    assert_eq!(ana.lock().len(), 3, "no round follows");
}

#[tokio::test]
async fn the_time_of_a_sub_agent_after_a_round_does_not_count() {
    let host = host(&["ana"], Some("ana"));
    let (turns, mut ends) = holds(3);
    host.agent("ana", turns);
    host.begins_job("ana", &mut ends).await;
    let round = host.in_round("ana", 1).await;
    host.until_job("ana", "the round", is_in(CrewWorkPhase::Round))
        .await;
    let chat = chat_of("ana");
    let helper = Arc::new(WorkTurn::new(round.chat_turn_id));
    host.engine.sink.helper_works(&chat, &helper);
    release(&mut ends);
    let rests = |job: &Work| job.phase.is_none() && job.working_since.is_none();
    let job = host.until_job("ana", "the end of the reply", rests).await;
    assert_eq!((job.state, job.rounds), (CrewWorkState::Working, 1));
    assert!(job.open_round.is_some(), "the round is not over");
    drop(helper);
    host.engine.wake();
    host.in_round("ana", 2).await;
}

#[tokio::test]
async fn what_a_round_hands_off_comes_back_as_the_next_round() {
    let host = host(&["ana", "ben"], None);
    host.let_ask("ana", &["ben"]);
    let (turns, mut ends) = holds(3);
    let ana = host.agent("ana", turns);
    host.agent("ben", vec![]);
    host.begins_job("ana", &mut ends).await;
    host.in_round("ana", 1).await;
    let asked = host.asked("ana", "ben");
    host.reports(&chat_of("ana"), TurnBy::Round, 1, Wish::GoOn);
    release(&mut ends);
    assert_eq!(host.ended(&asked.id).await.state, TurnState::Done);

    let next = host.in_round("ana", 2).await;
    assert_eq!(host.turn(&asked.id).state, TurnState::Done);
    let told = host.engine.store.reported_by(&next).unwrap();
    assert_eq!(told.len(), 1);
    assert_eq!(times(&ana, "Round 2 of 10."), 1);
    assert_eq!(times(&ana, "Everyone you handed work to is done."), 1);
    assert_eq!(host.job("ana").rounds, 2);
}

#[tokio::test]
async fn a_paused_member_begins_no_round_until_it_is_resumed() {
    let host = host(&["ana"], Some("ana"));
    let (turns, mut ends) = holds(2);
    host.agent("ana", turns);
    host.set_paused("ana", true);
    host.begins_job("ana", &mut ends).await;
    let heard = |job: &Work| job.ended_turn.is_some();
    host.until_job("ana", "the end of the answer", heard).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    let job = host.job("ana");
    assert_eq!((job.state, job.rounds), (CrewWorkState::Working, 0));
    assert_eq!(job.phase, None, "the crew says who is paused");
    host.set_paused("ana", false);
    host.in_round("ana", 1).await;
}

#[tokio::test]
async fn look_now_is_offered_only_while_it_would_begin_a_round() {
    use CrewWorkAnswer::{LookNow, Stop};
    let host = host(&["ana"], Some("ana"));
    let (turns, mut ends) = holds(2);
    let ana = host.agent("ana", turns);
    let first = host.writes("ana").await;
    host.reports(&chat_of("ana"), by_words(), 1, Wish::Wait);
    release(&mut ends);
    first.await.unwrap();
    let takes = |answers: &'static [CrewWorkAnswer]| {
        move |job: &Work| job.state == CrewWorkState::Waiting && job.answers() == answers
    };
    let free = takes(&[LookNow, Stop]);
    host.until_job("ana", "the wait", &free).await;

    host.set_paused("ana", true);
    let held = takes(&[Stop]);
    let job = host.until_job("ana", "the pause", held).await;
    let pressed = host.engine.answer_work(&press(&job, LookNow));
    assert!(matches!(pressed, Err(WorkError::Changed(_))));
    host.set_paused("ana", false);
    let job = host.until_job("ana", "the end of the pause", &free).await;
    assert_eq!(ana.lock().len(), 1, "it still waits");

    host.press(&job, LookNow);
    host.in_round("ana", 1).await;
    assert_eq!(host.job("ana").answers(), [Stop]);
}

#[tokio::test]
async fn at_the_hand_off_limit_it_stands_still_until_they_may_go_on() {
    let host = host(&["ana", "ben"], None);
    let (mut turns, mut ends) = holds(2);
    // The one that tells of the limit, and the one that may hand off again.
    turns.extend([
        FakeTurn::Stop(StopReason::EndTurn),
        FakeTurn::Stop(StopReason::EndTurn),
    ]);
    let (last, _release, _) = hold();
    turns.push(last);
    host.agent("ana", turns);
    host.begins_job("ana", &mut ends).await;
    host.reaches_limit(host.in_round("ana", 1).await);
    release(&mut ends);
    let halted = |job: &Work| job.why == Some(CrewWorkWhy::HandOffs);
    host.until_job("ana", "the limit", halted).await;

    let store = &host.engine.store;
    let cap = || {
        let asked = store.hand_offs(None, None, 10).unwrap();
        let mut asked = asked.into_iter();
        asked.find(|turn| turn.cause == Cause::Cap && turn.finished_at.is_some())
    };
    host.wait("who tells of it", || cap().is_some()).await;
    assert_eq!(host.job("ana").rounds, 1);
    let more = host.engine.go_on(&cap().unwrap().id, None).unwrap();
    let round = host.in_round("ana", 2).await;
    assert_eq!(host.turn(&more.id).state, TurnState::Done);
    assert!(more.seq < round.seq, "what the person allowed goes first");
}

/// After a stop nobody tells of the limit, so the card is the only place where
/// a person can allow more.
#[tokio::test]
async fn a_job_stopped_at_the_hand_off_limit_can_go_on() {
    let host = host(&["ana", "ben"], None);
    let (turns, mut ends) = holds(3);
    host.agent("ana", turns);
    host.begins_job("ana", &mut ends).await;
    let round = host.in_round("ana", 1).await;
    let id = round.id.clone();
    host.reaches_limit(round);
    host.press(&host.job("ana"), CrewWorkAnswer::Stop);
    host.ended(&id).await;
    host.wait("the chat", || host.is_free("ana")).await;
    drop(ends.pop_front());

    host.press(&host.job("ana"), CrewWorkAnswer::GoOn);
    host.in_round("ana", 2).await;
    assert_eq!(host.job("ana").why, None);
}

/// The transcript stops to wait for a turn after two hours. A round that asked
/// something in the evening is still the same one in the morning.
#[tokio::test]
async fn a_round_waits_as_long_as_the_person_needs() {
    let host = host(&["ana"], Some("ana"));
    let _installed = test_install::install(Arc::clone(&host.engine));
    host.answers_questions();
    let (turns, mut ends) = holds(3);
    host.agent("ana", turns);
    host.begins_job("ana", &mut ends).await;
    let round = host.in_round("ana", 1).await;
    let chat = chat_of("ana");
    host.raise_question_in(&chat, "may-i");
    let asks = is_in(CrewWorkPhase::NeedsYou);
    host.until_job("ana", "the question", &asks).await;
    let gave_up = End::Failed("still_working");
    let store = &host.engine.store;
    store
        .finish(&round.id, TurnState::Running, gave_up, now())
        .unwrap();
    host.engine.wake();
    tokio::time::sleep(Duration::from_millis(100)).await;
    let job = host.job("ana");
    assert!(asks(&job));
    assert_eq!(job.rounds, 1);

    host.withdraw(&chat, "may-i");
    host.until_job("ana", "the round", is_in(CrewWorkPhase::Round))
        .await;
    release(&mut ends);
    host.in_round("ana", 2).await;
}

#[tokio::test]
async fn the_answers_to_a_round_of_many_hours_are_its_next_round() {
    let host = host(&["ana", "ben"], None);
    host.let_ask("ana", &["ben"]);
    let (turns, mut ends) = holds(3);
    host.agent("ana", turns);
    host.agent("ben", vec![]);
    host.begins_job("ana", &mut ends).await;
    let round = host.in_round("ana", 1).await;
    let asked = host.asked("ana", "ben");
    let gave_up = End::Failed("still_working");
    let store = &host.engine.store;
    store
        .finish(&round.id, TurnState::Running, gave_up, now())
        .unwrap();
    host.ended(&asked.id).await;
    host.engine.wake();
    tokio::time::sleep(Duration::from_millis(100)).await;
    release(&mut ends);
    let next = host.in_round("ana", 2).await;
    let told = host.engine.store.reported_by(&next).unwrap();
    assert_eq!(told.len(), 1);
}

#[tokio::test]
async fn a_job_that_begins_in_a_routines_turn_goes_on() {
    let host = host(&["ana"], Some("ana"));
    let (turns, mut ends) = holds(2);
    host.agent("ana", turns);
    let chat = chat_of("ana");
    host.goes_on_in(&chat, "ana", "routine-1").await;
    // The user wrote into it.
    host.reports(&chat, by_words(), 1, Wish::GoOn);
    release(&mut ends);
    host.in_round("ana", 1).await;
}

/// With another AI a member gets a new chat for each group.
#[tokio::test]
async fn a_job_in_a_group_goes_on_in_the_new_chat_of_its_member() {
    let host = host(&["ana"], Some("ana"));
    let (turns, mut ends) = holds(3);
    let (old, new) = (group_chat_of("ana"), "ana-on-another-ai");
    let chats = vec![chat_of("ana"), old.clone(), new.to_string()];
    let acp = &host.acp;
    let ana = acp.install_scripted_agent_with_chats(agent_of("ana"), chats, turns);
    let first = host.send("All three, please", &[]).remove(0);
    host.runs(&first).await;
    host.reports(&old, by_words(), 1, Wish::GoOn);
    release(&mut ends);
    host.in_round("ana", 1).await;
    host.set_paused("ana", true);
    host.reports(&old, TurnBy::Round, 2, Wish::GoOn);
    release(&mut ends);

    host.crew.chat_in_group("ana", GROUP, new);
    host.set_paused("ana", false);
    let round = host.in_round("ana", 2).await;
    host.reports(new, TurnBy::Round, 2, Wish::GoOn);
    let job = host.job("ana");
    assert_eq!((job.state, job.why), (CrewWorkState::Working, None));
    assert_eq!(job.chat_id, new);
    assert_eq!(times(&ana, "Round 2 of 10. Done 2 of 3."), 1);
    host.press(&host.job("ana"), CrewWorkAnswer::Stop);
    assert_eq!(host.ended(&round.id).await.state, TurnState::Stopped);
}

/// The member began it alone, so it asks for everything. That a person lets it
/// go on allows no more.
#[tokio::test]
async fn a_round_asks_as_the_turn_before_it_does() {
    let host = host(&["ana"], Some("ana"));
    let _installed = test_install::install(Arc::clone(&host.engine));
    let (turns, mut ends) = holds(2);
    host.agent("ana", turns);
    let chat = ideas_chat_of("ana");
    host.goes_on_in(&chat, "ana", "idea-1-self").await;
    host.reports(&chat, TurnBy::Host, 1, Wish::GoOn);
    release(&mut ends);
    host.wait("the idea", || host.is_free("ana")).await;
    let offer = host.job("ana");
    assert_eq!(offer.state, CrewWorkState::Offered);
    host.press(&offer, CrewWorkAnswer::GoOn);
    let round = host.in_round("ana", 1).await;
    assert_eq!(round.chat_id, Some(chat));
    let whom = installed_work_for(&chat_turn_id(&round.id));
    assert_eq!(whom, WorkFor::Alone);
}

#[tokio::test]
async fn who_stops_an_answer_in_between_does_not_stop_the_job() {
    let host = host(&["ana"], Some("ana"));
    let (mut turns, mut ends) = holds(4);
    turns.push(FakeTurn::Stop(StopReason::EndTurn));
    let (last, _release, _) = hold();
    turns.push(last);
    host.agent("ana", turns);
    host.set_paused("ana", true);
    host.begins_job("ana", &mut ends).await;
    let message = host.writes("ana").await;
    host.stops("ana", message).await;
    drop(ends.pop_front());
    assert_eq!(host.job("ana").state, CrewWorkState::Working);

    host.set_paused("ana", false);
    host.in_round("ana", 1).await;
    host.reports(&chat_of("ana"), TurnBy::Round, 1, Wish::AskUser);
    release(&mut ends);
    host.until_job("ana", "the question", Work::is_asking).await;
    let answer = host.writes("ana").await;
    host.stops("ana", answer).await;
    assert!(host.job("ana").is_asking(), "nobody answered it");
    assert!(host.own_turn("ana").await.unwrap());
    host.in_round("ana", 2).await;
}

/// Ben's job waits for an answer. He hears the group meanwhile, and has nothing to
/// say to it or cannot be reached.
#[tokio::test]
async fn a_member_that_passes_leaves_what_its_job_asks_open() {
    let dir = tempfile::tempdir().unwrap();
    let history = history(dir.path(), &["ana", "ben"]).await;
    let crew = crew_for(dir.path(), 8, &["ana", "ben"]);
    let mut talk = crew.state().group(GROUP).cloned().unwrap();
    talk.answers = Answers::Everyone;
    crew.upsert_group(talk).unwrap();
    let host = start(dir, crew, Some(history));
    host.agent("ana", vec![]);
    let (mut turns, mut ends) = holds(3);
    turns.insert(2, FakeTurn::Fail("no".to_string()));
    host.agent("ben", turns);
    let chat = group_chat_of("ben");
    let heard = || {
        host.wait("the job to hear it", || {
            !host.engine.sink.has_unheard(&chat)
        })
    };

    let first = host.send("Find a printer", &["ben"]).remove(0);
    host.runs(&first).await;
    host.reports(&chat, by_words(), 1, Wish::AskUser);
    release(&mut ends);
    host.ended(&first.id).await;
    let asks = host.until_job("ben", "the question", Work::is_asking).await;

    for says in [Some("<pass/>"), None] {
        let turn = host.send("Good morning", &[]).remove(1);
        if let Some(says) = says {
            host.runs(&turn).await;
            host.say_in(&chat, "ben", says);
            release(&mut ends);
        }
        assert!(host.ended(&turn.id).await.quiet);
        heard().await;
        let job = host.job("ben");
        assert!(job.is_asking(), "{says:?} answered it: {job:?}");
        assert_eq!((job.said, job.rounds), (asks.said.clone(), asks.rounds));
    }

    let answer = host.send("The second one", &["ben"]).remove(0);
    host.runs(&answer).await;
    release(&mut ends);
    let goes_on = |job: &Work| job.state == CrewWorkState::Working;
    host.until_job("ben", "the answer", goes_on).await;
}

#[tokio::test]
async fn a_round_the_chat_goes_on_with_is_the_same_round() {
    let host = host(&["ana"], Some("ana"));
    let (mut turns, mut ends) = holds(1);
    turns.push(FakeTurn::Fail("limit".to_string()));
    let (again, release_again, _) = hold();
    turns.push(again);
    host.agent("ana", turns);
    host.begins_job("ana", &mut ends).await;
    let failed = |job: &Work| job.counts.failed == 1;
    host.until_job("ana", "the error", failed).await;

    let chat = chat_of("ana");
    host.goes_on_in(&chat, "ana", "claude-limit-1").await;
    host.until_job("ana", "the same round", is_in(CrewWorkPhase::Round))
        .await;
    host.reports(&chat, TurnBy::Round, 3, Wish::Done);
    release_again.send(()).unwrap();
    let is_over = |job: &Work| job.state == CrewWorkState::Ended;
    let job = host.until_job("ana", "the end", is_over).await;
    assert_eq!((job.why, job.rounds), (Some(CrewWorkWhy::Done), 1));
    assert_eq!(job.round_turns.len(), 1);
}

#[tokio::test]
async fn a_round_the_host_stopped_in_is_not_sent_again_by_itself() {
    let host = host(&["ana"], Some("ana"));
    let (turns, mut ends) = holds(2);
    let ana = host.agent("ana", turns);
    // The queue leaves the round to this test.
    host.set_paused("ana", true);
    host.begins_job("ana", &mut ends).await;
    let heard = |job: &Work| job.ended_turn.is_some();
    let job = host.until_job("ana", "the answer", heard).await;
    let store = &host.engine.store;
    let ana_now = || target(&host.crew.state(), "ana").unwrap();
    let first = store.open_own_turn(ana_now(), &job.chat_id, &job.turn_id, 3, now());
    let first = first.unwrap().id;
    let first = store.finish(&first, TurnState::Running, End::Done(None), now());
    let round = store.queue_round(&job.id, &first.unwrap().unwrap(), ana_now(), now());
    let round = round.unwrap().unwrap();
    store.claim(&round.id, now()).unwrap().unwrap();
    let cut_off = End::Failed("host_stopped");
    store
        .finish(&round.id, TurnState::Running, cut_off, now())
        .unwrap();
    host.engine.wake();
    let halted = |job: &Work| job.why == Some(CrewWorkWhy::Restarted);
    let job = host.until_job("ana", "the restart", halted).await;

    host.set_paused("ana", false);
    host.press(&job, CrewWorkAnswer::GoOn);
    host.in_round("ana", 2).await;
    let told = "Troupe stopped in the middle of the last round.";
    assert_eq!(times(&ana, told), 1);
    assert_eq!(ana.lock().len(), 2);
}
