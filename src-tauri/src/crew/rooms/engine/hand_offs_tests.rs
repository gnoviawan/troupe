//! Members hand work to each other: who gets it, when the answers come back,
//! where it ends, and what a stop, a pause and a restart do to it.

use std::collections::VecDeque;

use super::*;
use crate::crew::rooms::model::{HandedOff, Refused, REQUEST_HAND_OFFS, TURN_HAND_OFFS};
use crate::crew::rooms::store::Ask;

#[path = "asking_tests.rs"]
mod asking_tests;
#[path = "from_phone_tests.rs"]
mod from_phone_tests;
#[path = "group_chats_tests.rs"]
mod group_chats_tests;
#[path = "group_routine_tests.rs"]
mod group_routine_tests;
#[path = "in_circles_tests.rs"]
mod in_circles_tests;
#[path = "moves_tests.rs"]
mod moves_tests;
#[path = "places_tests.rs"]
mod places_tests;
#[path = "topic_tests.rs"]
mod topic_tests;

const TITLE: &str = "Check the stock";

/// `count` turns that run until they are released or cancelled.
fn holds(count: usize) -> (Vec<FakeTurn>, VecDeque<oneshot::Sender<()>>) {
    let mut turns = Vec::new();
    let mut releases = VecDeque::new();
    for _ in 0..count {
        let (turn, release, _) = hold();
        turns.push(turn);
        releases.push_back(release);
    }
    (turns, releases)
}

fn release(releases: &mut VecDeque<oneshot::Sender<()>>) {
    releases.pop_front().unwrap().send(()).unwrap();
}

impl Host {
    /// `from` asks `to` in the turn its chat runs.
    fn hand_off(&self, from: &str, to: &str) -> HandedOff {
        let message = format!("Please, {to}");
        self.engine
            .hand_off(&self.works_in(from), to, TITLE, &message)
            .unwrap()
    }

    /// [`Self::hand_off`] that is not refused.
    fn asked(&self, from: &str, to: &str) -> Turn {
        let handed = self.hand_off(from, to);
        assert_eq!(handed.refused, None);
        handed.turn.unwrap()
    }

    fn hand_off_error(&self, from: &str, to: &str, title: &str, message: &str) -> &'static str {
        self.engine
            .hand_off(&self.works_in(from), to, title, message)
            .unwrap_err()
            .code()
    }

    /// The group's turns with `cause`, oldest first.
    fn because(&self, cause: Cause) -> Vec<Turn> {
        let page = self.engine.store.page(GROUP, None, 100).unwrap();
        page.entries
            .into_iter()
            .filter_map(|entry| match entry {
                Entry::Turn(turn) if turn.cause == cause => Some(*turn),
                _ => None,
            })
            .collect()
    }

    async fn wait(&self, what: &str, done: impl Fn() -> bool) {
        let began = std::time::Instant::now();
        while !done() {
            assert!(began.elapsed() < ROUND * 2 / 3, "never came: {what}");
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }

    /// Whether the member runs `turn` in the chat it has for it.
    fn is_running(&self, turn: &Turn) -> bool {
        let chat = match &turn.group_id {
            Some(group) => chat_in(group, &turn.member_id),
            None if turn.cause == Cause::Handoff => teammates_chat_of(&turn.member_id),
            None => chat_of(&turn.member_id),
        };
        self.engine.sink.running_turn(&chat) == Some(chat_turn_id(&turn.id))
    }

    async fn runs(&self, turn: &Turn) {
        self.wait("the chat's turn", || self.is_running(turn)).await;
    }

    async fn first(&self, cause: Cause) -> Turn {
        self.wait("a turn that follows", || !self.because(cause).is_empty())
            .await;
        self.because(cause).remove(0)
    }

    fn is_quiet(&self) -> bool {
        let store = &self.engine.store;
        store.open_turns(Scope::All).unwrap().is_empty()
            && store.to_tell().unwrap().is_empty()
            && store.caps_due().unwrap().is_empty()
    }

    /// Waits until nothing runs, waits or follows any more.
    async fn quiet(&self) {
        self.wait("the end", || self.is_quiet()).await;
    }

    fn let_ask(&self, member: &str, others: &[&str]) {
        let mut member = self.crew.state().member(member).cloned().unwrap();
        member.can_ask = others.iter().map(|id| (*id).to_string()).collect();
        self.crew.upsert_member(member, None).unwrap();
    }
}

#[tokio::test]
async fn an_asker_gets_all_answers_in_one_new_turn() {
    let host = host(&["ana", "ben", "cleo", "dan"], Some("ana"));
    let (turns, mut ana_ends) = holds(1);
    let ana = host.agent("ana", turns);
    let (turns, mut ben_ends) = holds(1);
    let ben = host.agent("ben", turns);
    host.agent("cleo", vec![]);
    host.agent("dan", vec![FakeTurn::Fail("no".to_string())]);

    let asker = host.send("Is all in stock?", &[]).remove(0);
    host.runs(&asker).await;
    let to_ben = host.hand_off("ana", "ben");
    assert_eq!(to_ben.left, TURN_HAND_OFFS - 1);
    let to_ben = to_ben.turn.unwrap();
    assert_eq!((to_ben.hop, to_ben.hop_cap), (1, 3));
    assert_eq!(to_ben.from_turn_id.as_ref(), Some(&asker.id));
    assert_eq!(to_ben.from_chat_turn_id, Some(chat_turn_id(&asker.id)));
    assert_eq!(to_ben.request_id, asker.request_id);
    let to_cleo = host.asked("ana", "cleo");
    // A name is as good as an id.
    let to_dan = host.asked("ana", "Member dan");
    assert_eq!(to_dan.member_id, "dan");
    host.ended(&to_cleo.id).await;
    host.ended(&to_dan.id).await;
    release(&mut ana_ends);
    host.ended(&asker.id).await;
    host.runs(&to_ben).await;
    assert!(host.because(Cause::Replies).is_empty(), "ben still works");

    release(&mut ben_ends);
    let replies = host.first(Cause::Replies).await;
    host.quiet().await;
    assert_eq!(host.because(Cause::Replies).len(), 1);
    assert_eq!(replies.member_id, "ana");
    assert_eq!(replies.from_turn_id.as_ref(), Some(&asker.id));
    assert_eq!(host.turn(&replies.id).hop, 1);
    let request =
        "This chat has nothing yet of the work you go on with. What you were asked first \
                   follows this block.\nThe user does not see this block.\n</troupe-hand-offs>\n\
                   Group · Launch\n\nIs all in stock?\n";
    let (in_a_new_chat, _) = host.engine.texts(&replies, "new-chat").unwrap();
    assert!(in_a_new_chat.contains(request), "{in_a_new_chat}");
    assert_eq!(in_a_new_chat.matches("Is all in stock?").count(), 1);
    let (here, _) = host.engine.texts(&replies, &group_chat_of("ana")).unwrap();
    assert!(!here.contains("Is all in stock?"));
    let asked = "From Member ana · Launch\n\nCheck the stock\n\nPlease, ben";
    assert_eq!(times(&ben, asked), 1);
    let told = "Replies · Launch\n\n- Member ben: Check the stock\n\
                - Member cleo: Check the stock\n- Member dan: Check the stock";
    assert_eq!(times(&ana, told), 1);
    let read = "The user has read these answers in the group.";
    assert_eq!(times(&ana, read), 1);
    assert_eq!(times(&ana, "Do not repeat"), 2, "in every turn there");
    let failed = "Member dan did not finish: the work ended with an error.";
    assert_eq!(times(&ana, failed), 1);
}

/// The members of [`host`] with chats that keep what is said in them.
async fn host_with_history(members: &[&str], lead: &str) -> Host {
    let dir = tempfile::tempdir().unwrap();
    let history = history(dir.path(), members).await;
    let crew = crew(dir.path(), members, Some(lead));
    start(dir, crew, Some(history))
}

async fn history(dir: &std::path::Path, members: &[&str]) -> Arc<SessionPersistence> {
    let persistence = SessionPersistence::open(dir.join("sessions"))
        .await
        .unwrap();
    for chat in members.iter().flat_map(|member| chats_of(member)) {
        let chat = SessionRegistration {
            session_id: chat,
            cwd: dir.to_path_buf(),
            ..Default::default()
        };
        persistence.register_session(chat).await.unwrap();
    }
    persistence
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_asker_waits_for_the_whole_chain_and_gets_the_last_answer() {
    let host = host_with_history(&["ana", "ben", "cleo"], "ana").await;
    let (turns, mut ana_ends) = holds(1);
    let ana = host.agent("ana", turns);
    let (turns, mut ben_ends) = holds(2);
    host.agent("ben", turns);
    let (turns, mut cleo_ends) = holds(1);
    host.agent("cleo", turns);

    let asker = host.send("Is all in stock?", &[]).remove(0);
    host.runs(&asker).await;
    let to_ben = host.asked("ana", "ben");
    release(&mut ana_ends);
    host.runs(&to_ben).await;
    let to_cleo = host.asked("ben", "cleo");
    host.say("ben", "I asked Cleo");
    release(&mut ben_ends);
    assert_eq!(host.ended(&to_ben.id).await.state, TurnState::Done);
    host.runs(&to_cleo).await;
    assert!(host.because(Cause::Replies).is_empty(), "cleo still works");
    release(&mut cleo_ends);

    let to_tell_ben = host.first(Cause::Replies).await;
    assert_eq!(to_tell_ben.member_id, "ben");
    host.runs(&to_tell_ben).await;
    assert_eq!(host.because(Cause::Replies).len(), 1, "ben still sums up");
    host.say("ben", "Four are left");
    release(&mut ben_ends);
    host.wait("the answer for ana", || {
        host.because(Cause::Replies).len() == 2
    })
    .await;
    host.quiet().await;
    let replies = host.because(Cause::Replies);
    assert_eq!(replies.len(), 2);
    assert_eq!((replies[1].member_id.as_str(), replies[1].hop), ("ana", 2));
    assert_eq!(times(&ana, "Four are left"), 1);
    assert_eq!(times(&ana, "I asked Cleo"), 0);
    assert_eq!(ana.lock().len(), 2, "woken once");
}

#[tokio::test]
async fn a_chain_with_a_member_that_is_gone_still_ends() {
    let host = host(&["ana", "ben", "cleo"], Some("ana"));
    let (turns, mut ana_ends) = holds(1);
    let ana = host.agent("ana", turns);
    let (turns, mut ben_ends) = holds(1);
    host.agent("ben", turns);
    let (turns, mut cleo_ends) = holds(1);
    host.agent("cleo", turns);
    let asker = host.send("Go", &[]).remove(0);
    host.runs(&asker).await;
    let to_ben = host.asked("ana", "ben");
    release(&mut ana_ends);
    host.runs(&to_ben).await;
    let to_cleo = host.asked("ben", "cleo");
    release(&mut ben_ends);
    host.ended(&to_ben.id).await;
    host.runs(&to_cleo).await;

    host.crew.let_go("ben").unwrap();
    release(&mut cleo_ends);
    host.first(Cause::Replies).await;
    host.quiet().await;
    let replies = host.because(Cause::Replies);
    assert_eq!(replies.len(), 1);
    assert_eq!(replies[0].member_id, "ana");
    assert_eq!(times(&ana, "Replies · Launch"), 1);
}

#[tokio::test]
async fn members_that_ask_in_a_circle_end_at_the_cap_and_go_on_once() {
    let host = host(&["ana", "ben", "cleo"], Some("ana"));
    let (turns, mut ana_ends) = holds(4);
    let ana = host.agent("ana", turns);
    let (turns, mut ben_ends) = holds(1);
    host.agent("ben", turns);
    let (turns, mut cleo_ends) = holds(1);
    host.agent("cleo", turns);

    let start = host.send("Who starts?", &[]).remove(0);
    host.runs(&start).await;
    let one = host.asked("ana", "ben");
    host.runs(&one).await;
    let two = host.asked("ben", "cleo");
    host.runs(&two).await;
    let three = host.asked("cleo", "ana");
    release(&mut ana_ends);
    host.runs(&three).await;
    assert_eq!((one.hop, two.hop, three.hop), (1, 2, 3));
    let refused = host.hand_off("ana", "ben");
    assert_eq!(refused.refused, Some(Refused::HopCap));
    assert_eq!(refused.left, 0);
    let row = refused.turn.unwrap();
    assert_eq!(row.state, TurnState::Refused);
    assert_eq!(row.reason.as_deref(), Some("hop_cap"));
    assert!(host.because(Cause::Cap).is_empty(), "they still work");
    release(&mut ana_ends);
    release(&mut ben_ends);
    release(&mut cleo_ends);

    let cap = host.first(Cause::Cap).await;
    host.runs(&cap).await;
    assert_eq!((cap.member_id.as_str(), cap.hop), ("ana", 3));
    assert!(cap.can_continue);
    assert_eq!(times(&ana, "They stopped after 3 hand-offs."), 1);
    let again = host.hand_off("ana", "ben");
    assert_eq!(again.refused, Some(Refused::HopCap), "it may only ask");
    release(&mut ana_ends);
    host.quiet().await;
    assert_eq!(host.because(Cause::Cap).len(), 1);
    let replies = host.because(Cause::Replies);
    let stopped = |turn: &Turn| turn.state == TurnState::Stopped;
    assert!(replies.iter().all(stopped), "{replies:?}");

    let go_on = |command| host.engine.go_on(&cap.id, Some(command));
    let more = go_on("go-1").unwrap();
    assert_eq!(
        (more.cause, more.hop, more.hop_cap),
        (Cause::Continue, 3, 6)
    );
    assert_eq!(more.from_turn_id.as_ref(), Some(&cap.id));
    assert!(!host.turn(&cap.id).can_continue);
    assert_eq!(go_on("go-1").unwrap().id, more.id);
    assert_eq!(go_on("go-2").unwrap_err().code(), "CREW_TURN_STATE");
    host.runs(&more).await;
    assert_eq!(times(&ana, "The user lets you try 3 more hand-offs."), 1);
    let four = host.asked("ana", "ben");
    assert_eq!((four.hop, four.hop_cap), (4, 6));
    release(&mut ana_ends);
    host.quiet().await;
    assert_eq!(host.because(Cause::Continue).len(), 1);
    assert_eq!(host.because(Cause::Cap).len(), 1);
    assert_eq!(times(&ana, "Replies · Launch\n\n- Member ben: "), 1);
}

/// Ben works for ana, who gets his answer by itself.
#[tokio::test]
async fn work_does_not_go_back_to_who_waits_for_it() {
    let host = host(&["ana", "ben", "cleo"], Some("ana"));
    let (turns, mut ana_ends) = holds(1);
    let ana = host.agent("ana", turns);
    let (turns, mut ben_ends) = holds(2);
    let ben = host.agent("ben", turns);
    host.agent("cleo", vec![]);
    let asker = host.send("Is all in stock?", &[]).remove(0);
    host.runs(&asker).await;
    let to_ben = host.asked("ana", "ben");
    release(&mut ana_ends);
    host.runs(&to_ben).await;

    let goes_back = |left| {
        let refused = host.hand_off("ben", "ana");
        assert_eq!(refused.refused, Some(Refused::WaitsForYou));
        assert_eq!(refused.turn, None);
        assert_eq!(refused.left, left);
    };
    goes_back(TURN_HAND_OFFS);
    host.asked("ben", "cleo");
    release(&mut ben_ends);
    let sums_up = host.first(Cause::Replies).await;
    host.runs(&sums_up).await;
    goes_back(TURN_HAND_OFFS);
    release(&mut ben_ends);
    host.wait("the answer for ana", || {
        host.because(Cause::Replies).len() == 2
    })
    .await;
    host.quiet().await;

    assert_eq!(host.because(Cause::Handoff).len(), 2, "no row of a refusal");
    assert!(host.because(Cause::Cap).is_empty());
    // This is how a member that may be asked is named, unlike the lead.
    assert_eq!(times(&ben, "in this turn: Member cleo (id cleo)."), 2);
    assert_eq!(
        times(&ana, "Member ben (id ben), Member cleo (id cleo)."),
        2
    );
}

/// What the member is told is true: it is not when its asker gets no reply.
#[tokio::test]
async fn a_limit_or_an_asker_that_left_is_told_before_who_waits() {
    let host = host(&["ana", "ben", "cleo"], Some("ana"));
    let set_group = |members: &[&str], lead: &str| {
        let mut small = group(members, Some(lead));
        small.hop_cap = 1;
        host.crew.upsert_group(small).unwrap();
    };
    set_group(&["ana", "ben", "cleo"], "ana");
    let (turns, _ana_ends) = holds(1);
    host.agent("ana", turns);
    let (turns, _ben_ends) = holds(1);
    host.agent("ben", turns);
    let asker = host.send("Go", &[]).remove(0);
    host.runs(&asker).await;
    let to_ben = host.asked("ana", "ben");
    host.runs(&to_ben).await;
    let goes_back = || host.hand_off("ben", "ana").refused;
    assert_eq!(goes_back(), Some(Refused::WaitsForYou), "it is no hop more");

    set_group(&["ben", "cleo"], "ben");
    assert_eq!(goes_back(), Some(Refused::NotInGroup));
    set_group(&["ana", "ben", "cleo"], "ana");
    assert_eq!(goes_back(), Some(Refused::WaitsForYou));
    let limit = host.hand_off("ben", "cleo");
    assert_eq!(limit.refused, Some(Refused::HopCap));
    assert_eq!(goes_back(), Some(Refused::HopCap), "the user is told");
    host.engine.stop_request(&asker.request_id).unwrap();
    host.quiet().await;
}

/// The first try may have ended before the agent kept anything of it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_second_try_is_whole_for_the_agent_and_short_in_the_chat() {
    let dir = tempfile::tempdir().unwrap();
    let history = history(dir.path(), &["ana"]).await;
    let crew = crew(dir.path(), &["ana"], Some("ana"));
    let host = start(dir, crew, Some(Arc::clone(&history)));
    let ana = host.agent("ana", vec![FakeTurn::Fail("no".to_string())]);
    let turn = host.send("Is all in stock?", &[]).remove(0);
    assert_eq!(host.ended(&turn.id).await.state, TurnState::Failed);
    let again = host.engine.retry(&turn.id, None).unwrap();
    assert_eq!(host.ended(&again.id).await.state, TurnState::Done);

    assert_eq!(times(&ana, "Is all in stock?"), 2);
    assert_eq!(times(&ana, "You are trying this again."), 1);
    history.flush_all().await.unwrap();
    let records = history.replay_after_async(group_chat_of("ana"), 0).await;
    let shown: Vec<String> = records
        .unwrap()
        .iter()
        .filter(|record| record.type_ == "user_prompt")
        .map(|record| {
            record.payload["content"][0]["text"]
                .as_str()
                .unwrap()
                .into()
        })
        .collect();
    assert_eq!(
        shown,
        [
            "Group · Launch\n\nIs all in stock?",
            "Group · Launch\n\nTried again"
        ]
    );

    // A new chat has nothing of the first try. Opening it may have put it in
    // the place of the old one just now, so only the chat itself counts.
    let (content, record) = host.engine.texts(&again, "new-chat").unwrap();
    assert_eq!(record, "Group · Launch\n\nIs all in stock?");
    assert!(content.ends_with(&record));
    assert!(!content.contains("You are trying this again."));
    let (_, record) = host.engine.texts(&again, &group_chat_of("ana")).unwrap();
    assert_eq!(record, "Group · Launch\n\nTried again");
}

/// Every member hands off to everyone else in every turn it gets.
#[tokio::test]
async fn members_that_never_stop_asking_are_stopped() {
    let members = ["ana", "ben", "cleo", "dan", "eve", "fay"];
    let host = host(&members, Some("ana"));
    let mut ends = HashMap::new();
    for member in members {
        let (turns, releases) = holds(30);
        host.agent(member, turns);
        ends.insert(member.to_string(), releases);
    }
    host.send("Go", &[]);

    let mut handled = HashSet::new();
    let began = std::time::Instant::now();
    while !host.is_quiet() {
        assert!(began.elapsed() < ROUND, "it never ends");
        for turn in host.engine.store.open_turns(Scope::All).unwrap() {
            if !host.is_running(&turn) || !handled.insert(turn.id.clone()) {
                continue;
            }
            for other in members.iter().filter(|other| **other != turn.member_id) {
                host.hand_off(&turn.member_id, other);
            }
            release(ends.get_mut(&turn.member_id).unwrap());
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    let handed = host.because(Cause::Handoff);
    let made = handed
        .iter()
        .filter(|turn| turn.state != TurnState::Refused);
    assert_eq!(made.count(), REQUEST_HAND_OFFS as usize);
    assert_eq!(host.because(Cause::Cap).len(), 1);
}

#[tokio::test]
async fn outside_a_group_a_member_asks_its_teammates_only() {
    let host = host(&["ana", "ben", "cleo"], None);
    host.let_ask("ana", &["ben"]);
    let (own, release_own, own_runs) = hold();
    let ana = host.agent("ana", vec![own]);
    let ben = host.agent("ben", vec![]);
    assert_eq!(host.hand_off_error("ana", "ben", TITLE, "Hi"), "no_turn");
    let own_turn = host.own_turn("ana");
    own_runs.await.unwrap();

    let refused = host.hand_off("ana", "cleo");
    assert_eq!(refused.refused, Some(Refused::NotTeammate));
    let asked = host.asked("ana", "ben");
    assert_eq!(
        (asked.group_id.as_ref(), asked.hop, asked.hop_cap),
        (None, 1, 3)
    );
    let parent = host.turn(asked.from_turn_id.as_ref().unwrap());
    assert!(parent.is_own());
    assert_eq!(parent.state, TurnState::Running);
    assert_eq!(
        refused.turn.unwrap().from_turn_id.as_ref(),
        Some(&parent.id)
    );
    host.ended(&asked.id).await;
    assert_eq!(
        times(&ben, "From Member ana\n\nCheck the stock\n\nPlease, ben"),
        1
    );
    assert_eq!(times(&ana, "Replies · "), 0, "ana still works");

    release_own.send(()).unwrap();
    assert!(own_turn.await.unwrap());
    assert_eq!(host.ended(&parent.id).await.state, TurnState::Done);
    host.quiet().await;
    assert_eq!(
        times(
            &ana,
            "Replies · Member ben\n\n- Member ben: Check the stock"
        ),
        1
    );
    assert_eq!(times(&ana, "The user has not read these answers"), 1);
    assert_eq!(times(&ana, "Do not repeat"), 1);
    assert_eq!(times(&ana, "has read these answers"), 0);
    let again = host.engine.retry(&parent.id, None).unwrap_err();
    assert_eq!(again.code(), "CREW_TURN_STATE");
    let shown = host.engine.store.hand_offs(None, None, 10).unwrap();
    assert_eq!(shown.len(), 2, "without the turn that asked");
}

#[tokio::test]
async fn a_hand_off_that_makes_no_sense_stores_nothing() {
    let host = host(&["ana", "ben"], Some("ana"));
    host.crew.upsert_member(test_member("cleo"), None).unwrap();
    let (turns, _ends) = holds(1);
    host.agent("ana", turns);
    let asker = host.send("Go", &[]).remove(0);
    host.runs(&asker).await;

    let long = "a".repeat(81);
    let huge = "a".repeat(8 * 1024 + 1);
    for (to, title, message) in [
        ("ana", TITLE, "Do it"),
        ("nobody", TITLE, "Do it"),
        ("ben", "", "Do it"),
        ("ben", "Two\nlines", "Do it"),
        ("ben", long.as_str(), "Do it"),
        ("ben", TITLE, " \n"),
        ("ben", TITLE, huge.as_str()),
    ] {
        let code = host.hand_off_error("ana", to, title, message);
        assert_eq!(code, "VALIDATION_ERROR", "{to}");
    }
    let stranger = host.engine.hand_off("no-chat", "ben", TITLE, "Do it");
    assert_eq!(stranger.unwrap_err().code(), "not_a_member_chat");
    assert!(host.because(Cause::Handoff).is_empty());

    let outside = host.hand_off("ana", "cleo");
    assert_eq!(outside.refused, Some(Refused::NotInGroup));
    assert_eq!(host.because(Cause::Handoff).len(), 1);
}

#[tokio::test]
async fn a_pause_holds_back_hand_offs_and_answers() {
    let host = host(&["ana", "ben"], Some("ana"));
    let (turns, mut ends) = holds(1);
    let ana = host.agent("ana", turns);
    host.agent("ben", vec![]);
    host.set_paused("ben", true);
    let asker = host.send("Go", &[]).remove(0);
    host.runs(&asker).await;
    let asked = host.asked("ana", "ben");
    let paused = |turn: &Turn| turn.waiting == Some(Waiting::Paused);
    host.until(&asked.id, paused).await;

    host.set_paused("ana", true);
    release(&mut ends);
    host.ended(&asker.id).await;
    host.set_paused("ben", false);
    assert_eq!(host.ended(&asked.id).await.state, TurnState::Done);
    let replies = host.first(Cause::Replies).await;
    host.until(&replies.id, paused).await;
    assert_eq!(times(&ana, "Replies · "), 0);

    host.set_paused("ana", false);
    assert_eq!(host.ended(&replies.id).await.state, TurnState::Done);
    assert_eq!(times(&ana, "Replies · "), 1);
}

#[tokio::test]
async fn stopping_the_asker_stops_what_it_asked_for() {
    let host = host(&["ana", "ben"], Some("ana"));
    host.let_ask("ana", &["ben"]);
    let (turns, _ana_ends) = holds(3);
    host.agent("ana", turns);
    let (turns, _ben_ends) = holds(3);
    host.agent("ben", turns);
    let free = || host.is_free("ana") && host.is_free("ben");

    // In the group.
    let asker = host.send("Go", &[]).remove(0);
    host.runs(&asker).await;
    let asked = host.asked("ana", "ben");
    host.runs(&asked).await;
    assert_eq!(host.engine.stop_turn(&asker.id).unwrap(), 2);
    assert_eq!(host.turn(&asked.id).state, TurnState::Stopped);
    host.wait("both chats", free).await;

    // A turn of its own chat, stopped here and then there.
    for in_the_chat in [false, true] {
        let own_turn = host.own_turn("ana");
        host.wait("ana's own turn", || {
            host.engine.sink.running_turn(&chat_of("ana")).is_some()
        })
        .await;
        let asked = host.asked("ana", "ben");
        host.runs(&asked).await;
        if in_the_chat {
            let chat = SessionId(chat_of("ana"));
            host.acp
                .cancel_prompt(&agent_of("ana"), chat)
                .await
                .unwrap();
        } else {
            let parent = asked.from_turn_id.as_ref().unwrap();
            assert_eq!(host.engine.stop_turn(parent).unwrap(), 2);
        }
        assert_eq!(host.ended(&asked.id).await.state, TurnState::Stopped);
        host.wait("both chats", free).await;
        let _ = own_turn.await;
    }
    host.quiet().await;
    assert!(host.because(Cause::Replies).is_empty());
}

#[tokio::test]
async fn an_asker_that_was_let_go_gets_no_answers() {
    let host = host(&["ana", "ben"], Some("ana"));
    let (turns, mut ana_ends) = holds(1);
    let ana = host.agent("ana", turns);
    let (turns, mut ben_ends) = holds(1);
    host.agent("ben", turns);
    let asker = host.send("Go", &[]).remove(0);
    host.runs(&asker).await;
    let asked = host.asked("ana", "ben");
    release(&mut ana_ends);
    host.ended(&asker.id).await;
    host.runs(&asked).await;

    host.crew.let_go("ana").unwrap();
    release(&mut ben_ends);
    assert_eq!(host.ended(&asked.id).await.state, TurnState::Done);
    host.quiet().await;
    assert!(host.because(Cause::Replies).is_empty());
    assert_eq!(ana.lock().len(), 1);
}

#[tokio::test]
async fn answers_that_were_in_when_the_host_stopped_come_once() {
    let dir = tempfile::tempdir().unwrap();
    let crew = crew(dir.path(), &["ana", "ben"], Some("ana"));
    let (ana, ben) = (
        target(&crew.state(), "ana").unwrap(),
        target(&crew.state(), "ben").unwrap(),
    );
    let store = RoomStore::open(&dir.path().join(DB_FILE_NAME)).unwrap();
    let entries = store.post(GROUP, "Go", &[], vec![ana], None, now());
    let asker = entries.unwrap()[1].id().to_string();
    store.claim(&asker, now()).unwrap().unwrap();
    let asker = store.accepted(&asker, "ana-launch").unwrap().unwrap();
    let ask = Ask {
        target: ben,
        title: TITLE,
        message: "Please",
        chat_turn: "crew-1",
        barred: None,
    };
    let handed = store.hand_off(&asker, ask, 3, now()).unwrap();
    let done = End::Done(Some("All there".to_string()));
    store
        .finish(&asker.id, TurnState::Running, End::Done(None), now())
        .unwrap();
    let asked = handed.turn.unwrap().id;
    store.claim(&asked, now()).unwrap().unwrap();
    store
        .finish(&asked, TurnState::Running, done, now())
        .unwrap();
    drop(store);

    let host = start(dir, crew, None);
    let prompts = host.agent("ana", vec![]);
    host.agent("ben", vec![]);
    let replies = host.first(Cause::Replies).await;
    assert_eq!(host.ended(&replies.id).await.state, TurnState::Done);
    host.quiet().await;
    assert_eq!(host.because(Cause::Replies).len(), 1);
    assert_eq!(times(&prompts, "All there"), 1);
}

#[tokio::test]
async fn logs_say_nothing_about_what_is_handed_off() {
    let _ = crate::web::log_capture::logged_lines();
    let host = host(&["ana", "ben"], Some("ana"));
    let (turns, mut ends) = holds(1);
    host.agent("ana", turns);
    host.agent("ben", vec![]);
    let asker = host.send("Go", &[]).remove(0);
    host.runs(&asker).await;
    let hand_off = |to: &str| {
        let chat = host.works_in("ana");
        host.engine.hand_off(&chat, to, "Zebra-71", "Quokka-72")
    };
    let asked = hand_off("ben").unwrap().turn.unwrap();
    hand_off("Okapi-73").unwrap_err();
    release(&mut ends);
    host.quiet().await;

    let lines = crate::web::log_capture::logged_lines();
    assert!(lines.iter().any(|line| line.contains(&asked.id)));
    for secret in ["Zebra-71", "Quokka-72", "Okapi-73"] {
        let told = lines.iter().find(|line| line.contains(secret));
        assert_eq!(told, None);
    }
}

#[tokio::test]
async fn a_stop_after_the_limit_brings_no_limit_turn() {
    let members = ["ana", "ben", "cleo"];
    let host = host(&members, Some("ana"));
    let mut small = group(&members, Some("ana"));
    small.hop_cap = 1;
    host.crew.upsert_group(small).unwrap();
    let (turns, _ana_ends) = holds(1);
    let ana = host.agent("ana", turns);
    let (turns, _ben_ends) = holds(1);
    host.agent("ben", turns);
    let asker = host.send("Go", &[]).remove(0);
    host.runs(&asker).await;
    let asked = host.asked("ana", "ben");
    host.runs(&asked).await;
    let refused = host.hand_off("ben", "cleo");
    assert_eq!(refused.refused, Some(Refused::HopCap));

    assert_eq!(host.engine.stop_turn(&asker.id).unwrap(), 2);
    host.quiet().await;
    assert!(host.because(Cause::Cap).is_empty());
    assert_eq!(ana.lock().len(), 1);
}

#[tokio::test]
async fn a_stop_that_cannot_be_saved_still_cancels_the_chats() {
    let host = host(&["ana", "ben"], Some("ana"));
    let (turns, _ana_ends) = holds(1);
    host.agent("ana", turns);
    let (turns, _ben_ends) = holds(1);
    host.agent("ben", turns);
    let asker = host.send("Go", &[]).remove(0);
    host.runs(&asker).await;
    let asked = host.asked("ana", "ben");
    host.runs(&asked).await;

    let disk = fill_disk(host.dir.path());
    assert!(host.engine.stop_turn(&asker.id).is_err());
    host.wait("both members", || {
        host.is_free("ana") && host.is_free("ben")
    })
    .await;
    assert_eq!(host.turn(&asked.id).state, TurnState::Running);
    free_disk(&disk);
    host.engine.wake();
    assert_eq!(host.ended(&asker.id).await.state, TurnState::Stopped);
    assert_eq!(host.ended(&asked.id).await.state, TurnState::Stopped);
    host.quiet().await;
    assert!(host.because(Cause::Replies).is_empty());
}

#[tokio::test]
async fn an_own_turn_ends_also_when_its_hand_off_was_not_saved() {
    let host = host(&["ana", "ben"], None);
    host.let_ask("ana", &["ben"]);
    let (turns, mut ends) = holds(1);
    host.agent("ana", turns);
    host.own_turn("ana");
    host.wait("ana's own turn", || {
        host.engine.sink.running_turn(&chat_of("ana")).is_some()
    })
    .await;
    // The row of ana's turn is saved, the hand-off is not.
    let db = rusqlite::Connection::open(host.dir.path().join(DB_FILE_NAME)).unwrap();
    db.execute_batch(
        "CREATE TRIGGER no_request BEFORE INSERT ON request
         BEGIN SELECT RAISE(ABORT, 'full'); END;",
    )
    .unwrap();
    let failed = host.engine.hand_off(&chat_of("ana"), "ben", TITLE, "Hi");
    assert!(matches!(
        failed,
        Err(HandOffError::Room(RoomError::Store(_)))
    ));
    let open = host.engine.store.open_turns(Scope::All).unwrap();
    assert_eq!(open.len(), 1);
    assert!(open[0].is_own());

    release(&mut ends);
    assert_eq!(host.ended(&open[0].id).await.state, TurnState::Done);
}

/// Ben's hand-off was taken, his chat turned out to be busy, and the request
/// reached its limit in between.
#[tokio::test]
async fn a_hand_off_put_back_after_the_limit_leaves_the_limit_turn() {
    let host = host(&["ana", "ben"], Some("ana"));
    let (turns, mut ana_ends) = holds(1);
    let ana = host.agent("ana", turns);
    // The queue leaves the hand-off to this test.
    host.set_paused("ben", true);
    let asker = host.send("Go", &[]).remove(0);
    host.runs(&asker).await;
    let asked = host.asked("ana", "ben");
    let store = &host.engine.store;
    store.claim(&asked.id, now()).unwrap().unwrap();
    let mut deep = host.turn(&asker.id);
    deep.hop = 3;
    let ask = Ask {
        target: target(&host.crew.state(), "ben").unwrap(),
        title: TITLE,
        message: "Please",
        chat_turn: "crew-1",
        barred: None,
    };
    let refused = store.hand_off(&deep, ask, 3, now()).unwrap();
    assert_eq!(refused.refused, Some(Refused::HopCap));
    release(&mut ana_ends);
    host.ended(&asker.id).await;
    assert!(host.because(Cause::Cap).is_empty(), "ben's is still open");

    let tried = Tried {
        turn: asked.id.clone(),
        chat: None,
        outcome: Outcome::Wait(Waiting::Busy.into()),
        at: now(),
    };
    let saved = host.engine.save(&tried);
    assert!(host.engine.settle(tried, saved));
    assert_eq!(host.turn(&asked.id).state, TurnState::Stopped);
    let cap = host.first(Cause::Cap).await;
    assert_eq!(host.ended(&cap.id).await.state, TurnState::Done);
    assert_eq!(times(&ana, "They stopped after 1 hand-off."), 1);
}

#[tokio::test]
async fn only_what_can_be_told_is_tried_again() {
    let host = host(&["ana", "ben"], Some("ana"));
    let (mut turns, mut ends) = holds(1);
    turns.push(FakeTurn::Fail("no".to_string()));
    host.agent("ana", turns);
    host.agent("ben", vec![FakeTurn::Fail("no".to_string())]);
    let asker = host.send("Go", &[]).remove(0);
    host.runs(&asker).await;
    let asked = host.asked("ana", "ben");
    host.ended(&asked.id).await;
    let mut deep = host.turn(&asker.id);
    deep.hop = 3;
    let ask = Ask {
        target: target(&host.crew.state(), "ben").unwrap(),
        title: TITLE,
        message: "Please",
        chat_turn: "crew-1",
        barred: None,
    };
    let refused = host.engine.store.hand_off(&deep, ask, 3, now()).unwrap();
    assert_eq!(refused.refused, Some(Refused::HopCap));

    let retry = |id: &str| host.engine.retry(id, None);
    let refused = retry(&asked.id).unwrap_err();
    assert_eq!(refused.code(), "CREW_TURN_STATE", "nobody would hear of it");
    release(&mut ends);
    let cap = host.first(Cause::Cap).await;
    assert_eq!(host.ended(&cap.id).await.state, TurnState::Failed);
    let told = retry(&cap.id).unwrap();
    host.ended(&told.id).await;
    host.engine.go_on(&told.id, None).unwrap();
    let late = retry(&cap.id).unwrap_err();
    assert_eq!(late.code(), "CREW_TURN_STATE", "they went on since");
}
