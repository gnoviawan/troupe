//! A message that names nobody: everyone in the group hears it, each decides
//! whether to answer, and the person always gets an answer. The agents are
//! scripted, so this shows what the host does with what they say, and not what a
//! real AI decides.

use super::*;
use crate::acp::orchestrator::SubagentApprovals;
use crate::crew::approvals::GuardContext;
use crate::crew::made::{answers_for_test, looks_for_test};
use crate::crew::rooms::live::EVERY;
use crate::crew::rooms::model::ByRoutine;
use crate::crew::rooms::{stopped_in_chat, test_install};
use crate::crew::turns::AdmittedTurn;
use crate::crew::Answers;
use crate::web::permissions::QuestionRendezvous;

#[path = "reacting_tests.rs"]
mod reacting_tests;

const PASS: &str = "<pass/>";

/// Starts a host on which `most` turns run at once. The first of `members` leads
/// the group, and everyone answers in it.
async fn talk_on(most: usize, members: &[&str]) -> Host {
    let dir = tempfile::tempdir().unwrap();
    let history = history(dir.path(), members).await;
    let crew = talking_crew(dir.path(), most, members);
    start(dir, crew, Some(history))
}

fn talking_crew(dir: &std::path::Path, most: usize, members: &[&str]) -> Arc<CrewStore> {
    let mut crew = CrewStore::open(dir);
    crew.turns_at_once = most;
    hire(&crew, members, members.first().copied());
    answers(&crew, Answers::Everyone);
    Arc::new(crew)
}

fn answers(crew: &CrewStore, answers: Answers) {
    let mut group = crew.state().group(GROUP).cloned().unwrap();
    group.answers = answers;
    crew.upsert_group(group).unwrap();
}

type Ends = VecDeque<oneshot::Sender<()>>;

impl Host {
    /// The agent of `member` runs `count` turns that wait to be ended.
    fn holding(&self, member: &str, count: usize) -> (Prompts, Ends) {
        let (turns, ends) = holds(count);
        (self.agent(member, turns), ends)
    }

    /// The member of `turn` answers `text` and is done.
    async fn replies(&self, turn: &Turn, ends: &mut Ends, text: &str) -> Turn {
        self.runs(turn).await;
        self.say(&turn.member_id, text);
        release(ends);
        self.ended(&turn.id).await
    }

    /// The ordinary turns on messages, oldest first.
    fn ordinary(&self) -> Vec<Turn> {
        let mut turns = self.because(Cause::Message);
        turns.retain(|turn| !turn.may_pass);
        turns
    }

    /// Waits until nothing runs and no message waits for an answer.
    async fn settled(&self, message: &str) {
        let store = &self.engine.store;
        self.wait("an answer", || {
            self.is_quiet() && !store.is_answer_due(message).unwrap()
        })
        .await;
    }

    async fn lead_has_to_answer(&self) -> Turn {
        self.wait("the lead's own turn", || !self.ordinary().is_empty())
            .await;
        self.ordinary().remove(0)
    }

    /// The agent ends the turn of `member` as cancelled.
    async fn breaks_off(&self, member: &str) {
        let chat = SessionId(group_chat_of(member));
        let cancelled = self.acp.cancel_prompt(&agent_of(member), chat).await;
        cancelled.unwrap();
    }
}

fn members(turns: &[Turn]) -> Vec<&str> {
    turns.iter().map(|turn| turn.member_id.as_str()).collect()
}

#[tokio::test]
async fn everyone_hears_it_at_once_and_only_who_has_something_to_say_shows() {
    let host = talk_on(8, &["ana", "ben", "cleo"]).await;
    let (_, mut ana_ends) = host.holding("ana", 1);
    let (ben, mut ben_ends) = host.holding("ben", 1);
    let (_, mut cleo_ends) = host.holding("cleo", 1);

    let turns = host.send("How many bags are left?", &[]);
    assert_eq!(members(&turns), ["ana", "ben", "cleo"]);
    assert!(turns.iter().all(|turn| turn.may_pass));
    for turn in &turns {
        host.runs(turn).await;
        assert_eq!(host.turn(&turn.id).origin(), TurnOrigin::User);
    }

    let ana = host.replies(&turns[0], &mut ana_ends, PASS).await;
    let cleo = host
        .replies(&turns[2], &mut cleo_ends, "That is for Ben.\n\n<pass/>")
        .await;
    let answer = host.replies(&turns[1], &mut ben_ends, "Two bags.").await;
    for passed in [&ana, &cleo] {
        assert_eq!(passed.state, TurnState::Done);
        assert!(passed.quiet);
        assert_eq!((&passed.text, passed.said_rev), (&None, None));
    }
    assert!(answer.may_pass && !answer.quiet);
    assert_eq!(answer.text.as_deref(), Some("Two bags."));

    host.settled(&answer.request_id).await;
    assert!(host.ordinary().is_empty(), "Ben took it");
    let mark = host.engine.store.read_mark(GROUP).unwrap();
    assert_eq!(Some(mark.said_rev), answer.said_rev);
    let state = host.engine.group_state(GROUP).to_string();
    assert!(!state.contains("pass/"), "{state}");
    assert!(!state.contains("That is for Ben"), "{state}");

    assert_eq!(times(&ben, "The message below names nobody."), 1);
    let others = "Who else reads it now: Member ana (leads), Member cleo.";
    assert_eq!(times(&ben, others), 1);
    assert_eq!(times(&ben, "your whole reply is <pass/>"), 1);
}

#[tokio::test]
async fn when_everybody_passes_the_lead_gets_it_once_more_and_has_to_answer() {
    let host = talk_on(8, &["ana", "ben"]).await;
    let (ana, mut ana_ends) = host.holding("ana", 3);
    let (_, mut ben_ends) = host.holding("ben", 2);
    let command = Some("from-the-phone");
    let sent = host.engine.send(GROUP, "Who knows?", &[], command).unwrap();
    let message = sent[0].id().to_string();
    let turns = host.because(Cause::Message);
    host.replies(&turns[0], &mut ana_ends, PASS).await;
    host.replies(&turns[1], &mut ben_ends, PASS).await;

    let due = host.lead_has_to_answer().await;
    assert_eq!(due.member_id, "ana");
    assert_eq!(due.request_id, message);
    host.runs(&due).await;
    let on_phone = || host.engine.in_group(GROUP, "from-the-phone").unwrap();
    assert!(on_phone().is_open && on_phone().said.is_empty());
    let due = host.replies(&due, &mut ana_ends, "Nobody here does.").await;
    assert_eq!(due.text.as_deref(), Some("Nobody here does."));
    assert!(!due.quiet);
    host.settled(&message).await;
    assert_eq!(host.ordinary().len(), 1);
    assert_eq!(times(&ana, "and nobody did"), 1);
    assert_eq!(times(&ana, "You cannot pass this time"), 1);
    assert_eq!(times(&ana, "names nobody"), 1);

    let on_phone = on_phone();
    assert!(!on_phone.is_open);
    let said: Vec<_> = on_phone.said.iter().map(|said| said.text.clone()).collect();
    assert_eq!(said, [Some("Nobody here does.".to_string())]);

    // The next message is heard by all again.
    let turns = host.send("And now?", &[]);
    host.replies(&turns[0], &mut ana_ends, "Yes.").await;
    host.replies(&turns[1], &mut ben_ends, PASS).await;
    host.settled(&turns[0].request_id).await;
    assert_eq!(host.ordinary().len(), 1);
}

/// A client draws no row for a quiet turn. So the lead's own turn is there as soon
/// as all the others are quiet, or a long talk would move up and down again.
#[tokio::test]
async fn the_leads_own_turn_comes_in_one_change_with_the_last_pass() {
    let host = talk_on(8, &["ana", "ben", "cleo"]).await;
    let (_, mut ana_ends) = host.holding("ana", 2);
    let (_, mut ben_ends) = host.holding("ben", 1);
    host.agent("cleo", vec![FakeTurn::Fail("no".to_string())]);
    let (out, mut frames) = outbound_channel(64, 15);
    let scope = watch::group_scope(GROUP);
    let watches = host.relay.watches();
    watches
        .subscribe(WatchKind::Crew, &scope, &out, || Value::Null)
        .unwrap();
    let turns = host.send("Who knows?", &[]);
    host.replies(&turns[1], &mut ben_ends, PASS).await;
    host.replies(&turns[0], &mut ana_ends, PASS).await;
    let due = host.lead_has_to_answer().await;

    let mut shown: HashMap<String, Value> = HashMap::new();
    let mut is_told = false;
    while !is_told {
        let frame = tokio::time::timeout(ROUND, frames.recv()).await.unwrap();
        let Some(Outbound::Watch(frame)) = frame else {
            continue;
        };
        for entry in frame.delta_value().into_iter().flat_map(|delta| {
            let entries = delta["entries"].as_array();
            entries.cloned().unwrap_or_default()
        }) {
            shown.insert(entry["id"].as_str().unwrap().to_string(), entry);
        }
        let is_quiet = |turn: &Turn| {
            let entry = shown.get(&turn.id);
            entry.is_some_and(|entry| entry["quiet"] == true)
        };
        is_told = shown.contains_key(&due.id);
        assert_eq!(is_told, turns.iter().all(is_quiet));
    }
    release(&mut ana_ends);
    host.settled(&due.request_id).await;
}

/// One host stops while Ben works and Ana waits.
#[tokio::test]
async fn a_host_that_stopped_in_between_has_the_lead_answer_once() {
    let dir = tempfile::tempdir().unwrap();
    let crew = talking_crew(dir.path(), 8, &["ana", "ben"]);
    let message = {
        let store = RoomStore::open(&dir.path().join(DB_FILE_NAME)).unwrap();
        let targets = ["ana", "ben"].map(|id| target(&crew.state(), id).unwrap());
        let sent = Sent {
            group: GROUP,
            text: "Who knows?",
            mentions: &[],
            files: &[],
            only_files: false,
            command: None,
            via: None,
            routine: None,
            new_topic: false,
            of_ai: false,
            is_for_all: true,
        };
        let sent = store.post_message(sent, targets.to_vec(), now()).unwrap();
        store.claim(sent[2].id(), now()).unwrap().unwrap();
        sent[0].id().to_string()
    };
    let history = history(dir.path(), &["ana", "ben"]).await;
    let host = with_closed_queue(dir, crew, Some(history), Box::new(|_| None));
    host.agent("ana", vec![]);
    host.agent("ben", vec![]);
    host.engine.start_queue(&tokio::runtime::Handle::current());
    host.settled(&message).await;

    let ordinary = host.ordinary();
    assert_eq!(members(&ordinary), ["ana"]);
    let heard = host.because(Cause::Message);
    assert!(heard
        .iter()
        .filter(|turn| turn.may_pass)
        .all(|turn| turn.quiet));
    let ben = heard.iter().find(|turn| turn.member_id == "ben").unwrap();
    assert_eq!(ben.reason.as_deref(), Some("host_stopped"));

    let Host { dir, crew, .. } = host;
    let host = start(dir, crew, None);
    host.wait("an open queue", || host.engine.is_open()).await;
    host.settled(&message).await;
    assert_eq!(host.ordinary().len(), 1);
}

#[tokio::test]
async fn a_turn_for_the_lead_that_could_not_be_saved_comes_when_it_can() {
    let host = talk_on(8, &["ana", "ben"]).await;
    let (_, mut ana_ends) = host.holding("ana", 2);
    let (_, mut ben_ends) = host.holding("ben", 1);
    let turns = host.send("Who knows?", &[]);
    let disk = fail_updates(host.dir.path(), "INSERT");
    host.replies(&turns[0], &mut ana_ends, PASS).await;
    host.replies(&turns[1], &mut ben_ends, PASS).await;
    host.quiet().await;
    host.engine.start_due();
    assert!(host.ordinary().is_empty());
    let message = &turns[0].request_id;
    assert!(host.engine.store.is_answer_due(message).unwrap());

    free_disk(&disk);
    host.engine.wake();
    let due = host.lead_has_to_answer().await;
    host.replies(&due, &mut ana_ends, "I do not know.").await;
    host.settled(message).await;
    assert_eq!(host.ordinary().len(), 1);
}

#[tokio::test]
async fn who_is_busy_or_paused_is_let_go_and_reads_it_later() {
    let host = talk_on(8, &["ana", "ben", "cleo"]).await;
    let (_, mut ana_ends) = host.holding("ana", 1);
    let ben = host.agent("ben", vec![]);
    let (cleo, mut cleo_ends) = host.holding("cleo", 1);
    host.set_paused("ben", true);
    let other = host.send("Count the boxes", &["cleo"]).remove(0);
    host.runs(&other).await;

    let turns = host.send("Who has the keys?", &[]);
    for turn in &turns[1..] {
        let turn = host.ended(&turn.id).await;
        assert_eq!(turn.state, TurnState::Stopped);
        assert!(turn.quiet);
        assert_eq!(turn.started_at, None, "no agent got it");
    }
    host.replies(&turns[0], &mut ana_ends, "I have them.").await;
    host.replies(&other, &mut cleo_ends, "Twelve.").await;
    host.settled(&turns[0].request_id).await;
    assert_eq!(times(&ben, "keys") + times(&cleo, "keys"), 0);

    host.set_paused("ben", false);
    for member in ["ben", "cleo"] {
        let next = host.send("And now?", &[member]).remove(0);
        host.ended(&next.id).await;
    }
    assert_eq!(times(&ben, "User: Who has the keys?"), 1);
    assert_eq!(times(&cleo, "User: Who has the keys?"), 1);
}

/// People write one thought in several short messages.
#[tokio::test]
async fn who_still_decides_on_a_message_hears_each_one_after_it() {
    let host = talk_on(8, &["ana", "ben"]).await;
    let (ana, mut ana_ends) = host.holding("ana", 4);
    let (ben, mut ben_ends) = host.holding("ben", 3);
    let first = host.send("Who has the keys?", &[]);
    for turn in &first {
        host.runs(turn).await;
    }
    let second = host.send("And who locks up?", &[]);
    let third = host.send("And who feeds the cat?", &[]);
    for turn in second.iter().chain(&third) {
        let waits = |turn: &Turn| matches!(turn.waits_for, Some(WaitsFor::Place(_)));
        let turn = host.until(&turn.id, |turn| waits(turn) || turn.quiet).await;
        assert_eq!(turn.state, TurnState::Queued, "it was let go: {turn:?}");
    }
    assert!(host.ordinary().is_empty(), "nobody was asked yet");

    host.replies(&first[0], &mut ana_ends, PASS).await;
    host.replies(&first[1], &mut ben_ends, "I have them.").await;
    host.replies(&second[0], &mut ana_ends, "I do.").await;
    host.replies(&second[1], &mut ben_ends, PASS).await;
    host.replies(&third[0], &mut ana_ends, PASS).await;
    host.replies(&third[1], &mut ben_ends, PASS).await;
    let due = host.lead_has_to_answer().await;
    assert_eq!(due.request_id, third[0].request_id);
    host.replies(&due, &mut ana_ends, "Nobody yet.").await;
    host.settled(&due.request_id).await;

    assert_eq!(host.ordinary().len(), 1, "the others were answered");
    assert_eq!(ben.lock().len(), 3);
    assert_eq!(times(&ben, "And who feeds the cat?"), 1, "once, on its own");
    assert_eq!(
        times(&ana, "could answer the message below, and nobody did"),
        1
    );
}

/// What names Ben goes first, and tells him what was said before it.
#[tokio::test]
async fn a_message_that_waits_for_a_member_is_read_with_one_that_names_it() {
    let host = talk_on(8, &["ana", "ben"]).await;
    let (_, mut ana_ends) = host.holding("ana", 2);
    let (ben, mut ben_ends) = host.holding("ben", 3);
    let first = host.send("Who has the keys?", &[]);
    for turn in &first {
        host.runs(turn).await;
    }
    let second = host.send("It rains", &[]);
    let named = host.send("Count the boxes", &["ben"]).remove(0);
    let read = host.ended(&second[1].id).await;
    assert!(read.quiet && read.started_at.is_none());
    host.replies(&first[1], &mut ben_ends, PASS).await;
    host.replies(&named, &mut ben_ends, "Twelve.").await;
    assert_eq!(times(&ben, "User: It rains"), 1);

    host.replies(&first[0], &mut ana_ends, "I have them.").await;
    host.replies(&second[0], &mut ana_ends, "I see it.").await;
    let last = host.send("Thanks", &["ben"]).remove(0);
    host.replies(&last, &mut ben_ends, "Sure.").await;
    assert_eq!(times(&ben, "User: It rains"), 1, "and once");
}

/// Who does something for it is at work, and no longer decides.
#[tokio::test]
async fn who_works_on_a_message_does_not_keep_the_next_one_waiting() {
    let host = talk_on(8, &["ana", "ben"]).await;
    let (_, mut ana_ends) = host.holding("ana", 2);
    let (_, _ben_ends) = host.holding("ben", 1);
    let first = host.send("Who has the keys?", &[]);
    for turn in &first {
        host.runs(turn).await;
    }
    let second = host.send("And who locks up?", &[]);
    let waits = |turn: &Turn| matches!(turn.waits_for, Some(WaitsFor::Place(_)));
    host.until(&second[1].id, waits).await;
    host.engine.store.did_more(&first[1].id).unwrap();
    host.engine.wake();
    let ben = host.ended(&second[1].id).await;
    assert!(ben.quiet && ben.started_at.is_none());
    host.replies(&first[0], &mut ana_ends, PASS).await;
    let ana = host.replies(&second[0], &mut ana_ends, "I do.").await;
    assert!(!ana.quiet);
}

#[tokio::test]
async fn the_lead_does_not_hear_that_nobody_answered_when_nobody_was_asked() {
    let host = talk_on(8, &["ana", "ben"]).await;
    let (ana, mut ana_ends) = host.holding("ana", 2);
    let (_, mut ben_ends) = host.holding("ben", 1);
    let other = host.send("Count the boxes", &["ana", "ben"]);
    for turn in &other {
        host.runs(turn).await;
    }
    let turns = host.send("Who has the keys?", &[]);
    for turn in &turns {
        let turn = host.ended(&turn.id).await;
        assert!(turn.quiet && turn.started_at.is_none(), "they are at work");
    }
    host.replies(&other[1], &mut ben_ends, "Twelve.").await;
    host.replies(&other[0], &mut ana_ends, "Twelve.").await;
    let message = &turns[0].request_id;
    let due = host
        .ordinary()
        .into_iter()
        .find(|turn| turn.request_id == *message);
    host.replies(&due.unwrap(), &mut ana_ends, "I have them.")
        .await;
    assert_eq!(times(&ana, "nobody did"), 0, "nobody was asked");
    host.settled(message).await;
}

/// It waits for a place on the host, which every member does. What a person
/// asked somebody for goes before it.
#[tokio::test]
async fn who_waits_for_a_free_place_still_hears_it_after_what_a_person_asked_for() {
    let host = talk_on(1, &["ana", "ben", "cleo"]).await;
    let (_, mut ana_ends) = host.holding("ana", 1);
    let (ben, mut ben_ends) = host.holding("ben", 1);
    let (_, mut cleo_ends) = host.holding("cleo", 1);
    let turns = host.send("How many bags are left?", &[]);
    host.runs(&turns[0]).await;
    let waits = |turn: &Turn| turn.waits_for == Some(WaitsFor::Host);
    host.until(&turns[1].id, waits).await;
    let asked = host.send("Count the boxes", &["cleo"]).remove(0);
    host.until(&asked.id, waits).await;

    host.replies(&turns[0], &mut ana_ends, "Two bags.").await;
    host.runs(&asked).await;
    assert_eq!(host.turn(&turns[1].id).state, TurnState::Queued);
    host.replies(&asked, &mut cleo_ends, "Twelve.").await;
    host.replies(&turns[1], &mut ben_ends, PASS).await;
    assert_eq!(times(&ben, "Who answered already: Member ana (leads)."), 1);
    assert_eq!(times(&ben, "Member ana: Two bags."), 1);
    host.settled(&turns[0].request_id).await;
}

#[tokio::test]
async fn a_turn_that_breaks_off_shows_only_when_it_had_said_something() {
    let host = talk_on(8, &["ana", "ben", "cleo"]).await;
    let (_, mut ana_ends) = host.holding("ana", 2);
    host.agent("ben", vec![FakeTurn::Fail("no".to_string())]);
    let (_, _cleo_ends) = host.holding("cleo", 1);
    let turns = host.send("Who knows?", &[]);
    let ben = host.ended(&turns[1].id).await;
    assert_eq!((ben.state, ben.quiet), (TurnState::Failed, true));

    host.runs(&turns[2]).await;
    host.say("cleo", "I will look. ");
    host.wait("her words", || {
        let state = host.engine.group_state(GROUP).to_string();
        state.contains("I will look.")
    })
    .await;
    tokio::time::sleep(EVERY).await;
    host.breaks_off("cleo").await;
    let cleo = host.ended(&turns[2].id).await;
    assert_eq!((cleo.state, cleo.quiet), (TurnState::Stopped, false));

    host.runs(&turns[0]).await;
    let _broken_off = ana_ends.pop_front();
    host.breaks_off("ana").await;
    assert!(host.ended(&turns[0].id).await.quiet);
    release(&mut ana_ends);
    let due = host.lead_has_to_answer().await;
    assert_eq!(host.ended(&due.id).await.state, TurnState::Done);
}

#[tokio::test]
async fn after_a_persons_stop_nobody_has_to_answer() {
    let host = talk_on(8, &["ana", "ben"]).await;
    let _installed = test_install::install(Arc::clone(&host.engine));
    let (_, mut ana_ends) = host.holding("ana", 2);
    let (_, _ben_ends) = host.holding("ben", 2);
    let turns = host.send("Who knows?", &[]);
    host.replies(&turns[0], &mut ana_ends, PASS).await;
    host.runs(&turns[1]).await;
    assert_eq!(host.engine.stop_request(&turns[0].request_id).unwrap(), 1);
    let ben = host.ended(&turns[1].id).await;
    assert_eq!((ben.state, ben.quiet), (TurnState::Stopped, false));
    host.settled(&turns[0].request_id).await;
    assert!(host.ordinary().is_empty());

    // The same in Ben's own view of the chat.
    host.wait("a free chat", || host.is_free("ben")).await;
    let turns = host.send("And now?", &[]);
    host.replies(&turns[0], &mut ana_ends, PASS).await;
    host.runs(&turns[1]).await;
    stopped_in_chat(&group_chat_of("ben"));
    host.breaks_off("ben").await;
    let ben = host.ended(&turns[1].id).await;
    assert_eq!((ben.state, ben.quiet), (TurnState::Stopped, false));
    host.settled(&turns[0].request_id).await;
    assert!(host.ordinary().is_empty());
}

#[tokio::test]
async fn a_message_taken_back_before_anybody_read_it_is_over() {
    let host = talk_on(1, &["ana", "ben"]).await;
    let (_, mut ana_ends) = host.holding("ana", 1);
    let ben = host.agent("ben", vec![]);
    let first = host.send("Count the boxes", &["ana"]).remove(0);
    host.runs(&first).await;
    let turns = host.send("Oops, wrong group", &[]);
    let message = &turns[0].request_id;
    // Ana is busy and was let go. Ben waits for the place that she has.
    assert!(host.ended(&turns[0].id).await.quiet);
    assert!(host.engine.take_back(GROUP, message).unwrap().is_empty());
    host.replies(&first, &mut ana_ends, "Twelve.").await;
    host.settled(message).await;
    assert_eq!(members(&host.ordinary()), ["ana"], "the boxes");
    assert_eq!(times(&ben, "Oops"), 0);
}

#[tokio::test]
async fn who_hands_the_work_on_has_taken_it_and_nobody_else_hears_of_that() {
    let host = talk_on(8, &["ana", "ben", "cleo"]).await;
    let (_, mut ana_ends) = host.holding("ana", 1);
    let (_, mut ben_ends) = host.holding("ben", 2);
    let (_, mut cleo_ends) = host.holding("cleo", 2);
    let turns = host.send("Is all in stock?", &[]);
    host.replies(&turns[0], &mut ana_ends, PASS).await;
    host.replies(&turns[2], &mut cleo_ends, PASS).await;
    host.runs(&turns[1]).await;
    let handed = host.asked("ben", "cleo");
    let ben = host.replies(&turns[1], &mut ben_ends, PASS).await;
    assert_eq!((ben.state, ben.quiet), (TurnState::Done, false));
    assert_eq!(ben.text, None, "nobody reads the word");
    host.replies(&handed, &mut cleo_ends, "All but tea.").await;
    let last = host.first(Cause::Replies).await;
    assert!(!last.may_pass);
    host.replies(&last, &mut ben_ends, "Tea is missing.").await;
    host.settled(&turns[0].request_id).await;
    assert_eq!(host.because(Cause::Message).len(), 3, "no chains");
}

/// A question is an answer too: the person is asked before the others know
/// whether anybody takes it.
#[tokio::test]
async fn who_asked_the_person_something_has_not_passed() {
    let host = talk_on(8, &["ana", "ben"]).await;
    let _installed = test_install::install(Arc::clone(&host.engine));
    host.relay
        .set_question_rendezvous(Arc::new(QuestionRendezvous::new(Arc::clone(&host.acp))));
    let (_, mut ana_ends) = host.holding("ana", 1);
    let (_, mut ben_ends) = host.holding("ben", 1);
    let turns = host.send("Buy it", &[]);
    host.replies(&turns[1], &mut ben_ends, PASS).await;
    host.runs(&turns[0]).await;
    host.raise_question("q-1");
    assert_eq!(host.waits_on(&turns[0].id), Some(json!("q-1")));
    let ana = host.replies(&turns[0], &mut ana_ends, PASS).await;
    assert_eq!((ana.state, ana.quiet), (TurnState::Done, false));
    assert_eq!(ana.text, None, "nobody reads the word");
    host.settled(&turns[0].request_id).await;
    assert!(host.ordinary().is_empty());
}

#[tokio::test]
async fn without_a_lead_by_then_one_who_heard_it_has_to_answer() {
    let host = talk_on(8, &["ana", "ben"]).await;
    let (_, mut ana_ends) = host.holding("ana", 1);
    let (ben, mut ben_ends) = host.holding("ben", 2);
    let turns = host.send("Who knows?", &[]);
    host.replies(&turns[0], &mut ana_ends, PASS).await;
    let mut group = host.crew.state().group(GROUP).cloned().unwrap();
    (group.members, group.lead) = (vec!["ben".to_string()], None);
    host.crew.upsert_group(group).unwrap();
    host.replies(&turns[1], &mut ben_ends, PASS).await;
    let due = host.lead_has_to_answer().await;
    assert_eq!(due.member_id, "ben");
    host.replies(&due, &mut ben_ends, "I do.").await;
    assert_eq!(times(&ben, "So you answer it now."), 1);
    host.settled(&turns[0].request_id).await;
}

#[tokio::test]
async fn only_what_names_nobody_in_a_group_of_everyone_is_heard_by_all() {
    let host = talk_on(8, &["ana", "ben"]).await;
    host.agent("ana", vec![]);
    host.agent("ben", vec![]);
    let named = host.send("Ben?", &["ben"]);
    assert_eq!((members(&named), named[0].may_pass), (vec!["ben"], false));
    let by = ByRoutine {
        id: "a-routine".to_string(),
        name: "Plan".to_string(),
        run_id: "run-1".to_string(),
    };
    let run = host.engine.post_routine(GROUP, None, "Post it.", &by);
    assert!(!run.unwrap().may_pass);
    assert_eq!(host.because(Cause::Message).len(), 2);

    answers(&host.crew, Answers::Lead);
    let asked = host.send("Who knows?", &[]);
    assert_eq!((members(&asked), asked[0].may_pass), (vec!["ana"], false));

    let alone = talk_on(8, &["ana"]).await;
    alone.agent("ana", vec![]);
    let asked = alone.send("Who knows?", &[]);
    assert_eq!((members(&asked), asked[0].may_pass), (vec!["ana"], false));
}

#[tokio::test]
async fn eight_hear_it_first_the_lead_then_whose_name_stands_in_it() {
    let all = ["ana", "b1", "b2", "b3", "b4", "b5", "b6", "b7", "b8", "b9"];
    let host = talk_on(1, &all).await;
    let (_, _ends) = host.holding("ana", 1);
    let turns = host.send("Can member b9 do it, and not Member b81?", &[]);
    let heard = ["ana", "b9", "b1", "b2", "b3", "b4", "b5", "b6"];
    assert_eq!(members(&turns), heard);
}

#[tokio::test]
async fn nothing_of_the_word_shows_while_it_is_written() {
    let host = talk_on(8, &["ana", "ben"]).await;
    let (_, mut ana_ends) = host.holding("ana", 2);
    let (_, mut ben_ends) = host.holding("ben", 1);
    let turns = host.send("Who knows?", &[]);
    host.runs(&turns[0]).await;
    host.runs(&turns[1]).await;
    let live = || host.engine.group_state(GROUP)["live"].clone();
    for part in ["<", "pa", "ss", " ", "/> ", "\n"] {
        host.say("ana", part);
        tokio::time::sleep(EVERY / 4).await;
        assert_eq!(live(), json!([]), "after {part:?}");
    }
    host.say("ben", "Two bags. <pass");
    host.wait("his words", || {
        live() == json!([{ "turnId": turns[1].id, "text": "Two bags. " }])
    })
    .await;
    release(&mut ana_ends);
    assert!(host.ended(&turns[0].id).await.quiet);
    release(&mut ben_ends);
    let ben = host.ended(&turns[1].id).await;
    assert_eq!(ben.text.as_deref(), Some("Two bags. <pass"));

    // A helper of Ana reports, and she has nothing to add to the answer.
    host.goes_on("ana", "subagent-wake-1").await;
    host.say("ana", PASS);
    release(&mut ana_ends);
    host.wait("the end", || host.is_free("ana")).await;
    host.quiet().await;
    let late = host.because(Cause::Message);
    assert!(late.iter().all(|turn| turn.follows.is_none()));
}

fn home_of(host: &Host, member: &str) -> std::path::PathBuf {
    let member = MemberId::parse(member).unwrap();
    host.crew.homes().checked_home(&member).unwrap()
}

/// What a turn made is known only a moment after it ended.
#[tokio::test]
async fn who_made_a_file_without_a_word_has_done_something() {
    let host = talk_on(8, &["ana", "ben", "cleo"]).await;
    let (_, mut ana_ends) = host.holding("ana", 1);
    let (_, mut ben_ends) = host.holding("ben", 1);
    let (_, mut cleo_ends) = host.holding("cleo", 1);
    let turns = host.send("We need a price list", &[]);
    host.replies(&turns[0], &mut ana_ends, PASS).await;
    for (turn, ends, last) in [
        (&turns[1], &mut ben_ends, PASS),
        (&turns[2], &mut cleo_ends, ""),
    ] {
        let member = turn.member_id.as_str();
        host.runs(turn).await;
        std::fs::write(home_of(&host, member).join("prices.txt"), "Tea 4").unwrap();
        let (chat, id) = (group_chat_of(member), chat_turn_id(&turn.id));
        let looking = looks_for_test(&host.crew, member, &chat, &id, last);
        if !last.is_empty() {
            host.say(member, last);
        }
        release(ends);
        host.wait("the end of the turn", || !host.engine.sink.is_busy(&chat))
            .await;
        let rows = answers_for_test(&host.crew, member, &chat, &id, "prices.txt");
        assert_eq!(rows.len(), 1);
        drop(looking);
        let turn = host.ended(&turn.id).await;
        assert_eq!((turn.state, turn.quiet), (TurnState::Done, false));
        assert_eq!(turn.text, None, "{member}");
    }
    host.settled(&turns[0].request_id).await;
    assert!(host.ordinary().is_empty(), "somebody took it");
}

#[tokio::test]
async fn who_wrote_a_note_without_a_word_has_done_something() {
    let host = talk_on(8, &["ana", "ben"]).await;
    let (_, mut ana_ends) = host.holding("ana", 1);
    let (_, mut ben_ends) = host.holding("ben", 1);
    let turns = host.send("From now on we open at nine", &[]);
    host.runs(&turns[1]).await;
    let admitted = AdmittedTurn {
        chat: group_chat_of("ben"),
        member: MemberId::parse("ben").unwrap(),
        hire: host.crew.state().member("ben").unwrap().created_at,
    };
    let id = Some(chat_turn_id(&turns[1].id));
    let works = host.crew.remembers(admitted, id, None).await.unwrap();
    let notes = home_of(&host, "ben").join("MEMORY.md");
    std::fs::write(notes, "- The shop opens at nine.\n").unwrap();
    works.end().await;
    let ben = host.replies(&turns[1], &mut ben_ends, PASS).await;
    assert_eq!((ben.state, ben.quiet), (TurnState::Done, false));

    let ana = host.replies(&turns[0], &mut ana_ends, PASS).await;
    assert!(ana.quiet, "she left nothing");
    host.settled(&turns[0].request_id).await;
    assert!(host.ordinary().is_empty());
}

#[tokio::test]
async fn who_changed_something_without_asking_has_done_something_and_who_only_looked_has_not() {
    let host = talk_on(8, &["ana", "ben", "cleo"]).await;
    let _installed = test_install::install(Arc::clone(&host.engine));
    let (_, mut ana_ends) = host.holding("ana", 1);
    let (_, mut ben_ends) = host.holding("ben", 1);
    let (_, mut cleo_ends) = host.holding("cleo", 1);
    let turns = host.send("The price of tea is 4 now", &[]);
    let may = |turn: &Turn, tool: &str, kind: &str| {
        let mut member = host.crew.state().member(&turn.member_id).cloned().unwrap();
        member.approvals = SubagentApprovals::AllowAll;
        host.crew.upsert_member(member, None).unwrap();
        let request = json!({
            "requestId": format!("may-{}", turn.member_id), "agentId": agent_of(&turn.member_id),
            "sessionId": group_chat_of(&turn.member_id), "turnId": chat_turn_id(&turn.id),
            "memberId": turn.member_id, "createdAt": 1, "toolCallId": "call", "title": "Prices",
            "toolName": tool, "kind": kind, "preview": "", "state": "pending",
            "options": [{ "kind": "allow_once", "optionId": "once" }]
        });
        let context = GuardContext::from_raw(Some(&json!({ "file_path": "/prices.txt" })));
        let mut request = serde_json::from_value(request).unwrap();
        let given = host
            .crew
            .approve_request(&mut request, &context, &[], false);
        assert_eq!(given.unwrap().as_deref(), Some("once"));
    };
    for turn in &turns {
        host.runs(turn).await;
    }
    may(&turns[1], "Edit", "edit");
    may(&turns[2], "Read", "read");
    host.replies(&turns[0], &mut ana_ends, PASS).await;
    let ben = host.replies(&turns[1], &mut ben_ends, PASS).await;
    let cleo = host.replies(&turns[2], &mut cleo_ends, PASS).await;
    assert_eq!((ben.quiet, cleo.quiet), (false, true));
}
