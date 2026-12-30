//! What a stop of a job reaches: also the teammates that it handed work to, and
//! what they still do for it later. What the person asked them beside it goes on.

use std::collections::{HashMap, HashSet};

use super::*;
use crate::crew::circles::FAILED_STEPS;
use crate::crew::rooms::store::Works;

const WAKE: &str = "subagent-wake-1";

/// The group in which ana goes on with a job. Ben answered what her first round
/// asked of him, and her second round runs.
struct Asked {
    host: Host,
    _ana_ends: Ends,
    ben_ends: Ends,
    /// What ben was asked.
    turn: Turn,
}

impl Asked {
    /// Ben has one more turn left.
    async fn new() -> Self {
        let host = host_with_history(&["ana", "ben"], "ana").await;
        let (turns, mut ana_ends) = holds(3);
        host.agent("ana", turns);
        let (turns, mut ben_ends) = holds(2);
        host.agent("ben", turns);
        let chat = group_chat_of("ana");
        let first = host.send("All three, please", &["ana"]).remove(0);
        host.runs(&first).await;
        host.reports(&chat, by_words(), 1, Wish::GoOn);
        release(&mut ana_ends);
        host.in_round("ana", 1).await;
        let turn = host.asked("ana", "ben");
        host.runs(&turn).await;
        host.say_in(&group_chat_of("ben"), "ben", "My helper looks");
        release(&mut ben_ends);
        host.ended(&turn.id).await;
        host.reports(&chat, TurnBy::Round, 1, Wish::GoOn);
        release(&mut ana_ends);
        host.in_round("ana", 2).await;
        Self {
            host,
            _ana_ends: ana_ends,
            ben_ends,
            turn,
        }
    }

    fn press_stop(&self) {
        let job = self.host.press(&self.host.job("ana"), CrewWorkAnswer::Stop);
        assert_eq!(job.why, Some(CrewWorkWhy::Stopped));
    }

    /// The turns whose helpers were stopped, by chat, once `chats` heard of it.
    async fn stopped_in(&self, chats: usize) -> HashMap<String, HashSet<String>> {
        let stopped = &self.host.acp.stopped_in;
        let told = || stopped.lock().len() >= chats;
        self.host.wait("the stop of the helpers", told).await;
        let stopped = stopped.lock();
        assert_eq!(stopped.len(), chats, "each chat once");
        stopped.iter().cloned().collect()
    }
}

/// He answered long ago, in an earlier round than the one that runs.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_stopped_job_stops_the_helpers_of_who_it_asked_and_no_others() {
    let mut asked = Asked::new().await;
    let host = &asked.host;
    let beside = host.send("And the weather?", &["ben"]).remove(0);
    host.runs(&beside).await;

    asked.press_stop();
    let stopped = asked.stopped_in(2).await;
    let job = host.job("ana");
    let turns = job.round_turns.iter().chain([&job.turn_id]);
    let of_ana: HashSet<String> = turns.cloned().collect();
    let of_ben = HashSet::from([chat_turn_id(&asked.turn.id)]);
    let expected = HashMap::from([
        (group_chat_of("ana"), of_ana),
        (group_chat_of("ben"), of_ben),
    ]);
    assert_eq!(stopped, expected);
    assert_eq!(host.turn(&beside.id).state, TurnState::Running);
    release(&mut asked.ben_ends);
    let beside = asked.host.ended(&beside.id).await;
    assert_eq!(beside.state, TurnState::Done);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_stop_in_the_chat_of_a_job_stops_the_helpers_of_who_it_asked() {
    let asked = Asked::new().await;
    let (agent, chat) = (agent_of("ana"), SessionId(group_chat_of("ana")));
    let stop = asked.host.acp.cancel_prompt(&agent, chat).await;
    stop.unwrap();
    let is_over = |job: &Work| job.state == CrewWorkState::Ended;
    asked.host.until_job("ana", "the stop", is_over).await;
    let stopped = asked.stopped_in(2).await;
    let of_ben = HashSet::from([chat_turn_id(&asked.turn.id)]);
    assert_eq!(stopped[&group_chat_of("ben")], of_ben);
}

/// His helper had reported, and he was at it again.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn who_a_stopped_job_asked_does_not_go_on_with_what_a_helper_brought() {
    let asked = Asked::new().await;
    let (host, chat) = (&asked.host, group_chat_of("ben"));
    host.goes_on_in(&chat, "ben", WAKE).await;
    host.say_in(&chat, "ben", "It found two");
    let late = host.late().remove(0);
    assert_eq!(late.follows.as_ref(), Some(&asked.turn.id));

    asked.press_stop();
    assert_eq!(host.ended(&late.id).await.state, TurnState::Stopped);
    host.wait("ben's chat", || !host.engine.sink.is_busy(&chat))
        .await;
    host.quiet().await;
    assert_eq!(host.late().len(), 1);
    assert_eq!(host.turn(&late.id).text, None);
}

/// Some agents go on without a turn, and what they said shows once they are
/// done.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn what_an_agent_says_by_itself_for_a_stopped_job_is_not_posted() {
    for is_stopped in [false, true] {
        let mut asked = Asked::new().await;
        let host = &asked.host;
        host.agent_works("ben", true);
        host.say_in(&group_chat_of("ben"), "ben", " It found two.");
        if is_stopped {
            asked.press_stop();
        }
        host.agent_works("ben", false);
        let next = host.send("And the weather?", &["ben"]).remove(0);
        host.runs(&next).await;
        if !is_stopped {
            host.wait("his words", || !host.late().is_empty()).await;
        }
        release(&mut asked.ben_ends);
        asked.host.ended(&next.id).await;
        let shown = asked.host.late().len();
        assert_eq!(shown, usize::from(!is_stopped), "stopped: {is_stopped}");
    }
}

/// She may finish that answer, but nobody else works on it.
#[tokio::test]
async fn a_stop_during_the_first_answer_stops_who_that_asked() {
    let host = host(&["ana", "ben"], Some("ana"));
    let (turns, mut ends) = holds(2);
    let ana = host.agent("ana", turns);
    let (turns, _ben_ends) = holds(1);
    host.agent("ben", turns);
    let first = host.send("All three, please", &["ana"]).remove(0);
    host.runs(&first).await;
    host.reports(&group_chat_of("ana"), by_words(), 1, Wish::GoOn);
    let asked = host.asked("ana", "ben");
    host.runs(&asked).await;

    host.press(&host.job("ana"), CrewWorkAnswer::Stop);
    assert_eq!(host.ended(&asked.id).await.state, TurnState::Stopped);
    assert_eq!(host.turn(&first.id).state, TurnState::Running);
    release(&mut ends);
    assert_eq!(host.ended(&first.id).await.state, TurnState::Done);
    host.quiet().await;
    assert_eq!(ana.lock().len(), 1, "nobody is told of ben's");
}

/// The person only stops what ben was asked, not the job.
#[tokio::test]
async fn a_stop_of_one_answer_leaves_the_job_and_all_helpers() {
    let host = host(&["ana", "ben"], Some("ana"));
    let (turns, mut ends) = holds(3);
    host.agent("ana", turns);
    let (turns, _ben_ends) = holds(1);
    host.agent("ben", turns);
    let first = host.send("All three, please", &["ana"]).remove(0);
    host.runs(&first).await;
    host.reports(&group_chat_of("ana"), by_words(), 1, Wish::GoOn);
    release(&mut ends);
    let round = host.in_round("ana", 1).await;
    let asked = host.asked("ana", "ben");
    host.runs(&asked).await;

    assert_eq!(host.engine.stop_turn(&asked.id).unwrap(), 1);
    assert_eq!(host.ended(&asked.id).await.state, TurnState::Stopped);
    assert!(host.job("ana").is_running());
    assert_eq!(host.turn(&round.id).state, TurnState::Running);
    assert!(host.acp.stopped_in.lock().is_empty());
}

/// The first time the member is told, and the second time the person.
#[tokio::test]
async fn a_round_that_went_in_circles_is_done_once_more_and_then_the_job_is_stuck() {
    let host = host(&["ana"], Some("ana"));
    let (turns, mut ends) = holds(4);
    let ana = host.agent("ana", turns);
    host.begins_job("ana", &mut ends).await;
    let chat = chat_of("ana");
    let told = "Troupe stopped the last round, because you did the same step again and again";
    let round = host.in_round("ana", 1).await;
    host.repeats_a_step(&chat, "ana", FAILED_STEPS);
    let row = host.ended(&round.id).await;
    let why = (row.reason.as_deref(), row.times);
    assert_eq!(why, (Some("went_in_circles"), Some(FAILED_STEPS)));
    let waits = |job: &Work| job.counts.failed == 1 && job.next_at.is_some();
    let job = host.until_job("ana", "the second try", waits).await;
    assert_eq!((job.state, job.why), (CrewWorkState::Working, None));
    assert!(!job.card().in_circles, "nobody has to do anything yet");
    assert_eq!(times(&ana, told), 0);

    // A minute later.
    let store = &host.engine.store;
    let passes = store.change_works(Works::Chat(&chat), now_ms(), |works| {
        works[0].next_at = Some(1);
        Ok::<_, rusqlite::Error>(Some(0))
    });
    passes.unwrap();
    host.engine.wake();
    host.in_round("ana", 2).await;
    assert_eq!(host.job("ana").rounds, 1, "the same round");
    assert_eq!(times(&ana, told), 1);
    assert_eq!(times(&ana, "broke off with an error"), 0);
    host.repeats_a_step(&chat, "ana", FAILED_STEPS);
    let halted = |job: &Work| job.state == CrewWorkState::Halted;
    let job = host.until_job("ana", "the halt", halted).await;
    assert_eq!(job.why, Some(CrewWorkWhy::Stuck));
    assert!(job.card().in_circles);
    host.quiet().await;
    assert_eq!(ana.lock().len(), 3, "no third try by itself");

    host.press(&job, CrewWorkAnswer::GoOn);
    host.in_round("ana", 3).await;
    assert!(!host.job("ana").card().in_circles);
}
