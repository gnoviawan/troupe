//! Who gets a place on a host with real turns, and what somebody who waits is
//! told. The rule itself is tested in `who_first_tests`.

use super::*;
use crate::acp::limit_runtime::send_notice;
use crate::crew::rooms::test_install;
use crate::crew::{Answers, CrewMember};
use crate::web::permissions::QuestionRendezvous;
use crate::web::prompt_turn::PromptTurnError;
use crate::web::sink::EventSink;

#[path = "works_tests.rs"]
mod works_tests;

const SHOP: &str = "shop";
const ADS: &str = "ads";

fn in_group(id: &str) -> Place {
    Place::Group { id: id.to_string() }
}

fn is_in(place: Option<Place>) -> impl Fn(&Turn) -> bool {
    move |turn| turn.waits_for == Some(WaitsFor::Place(place.clone()))
}

fn is_for_the_host(working: u32) -> impl Fn(&Turn) -> bool {
    move |turn| turn.waits_for == Some(WaitsFor::Host) && turn.working == Some(working)
}

/// `members`, who are in the group and in the shop and ads teams, on a host
/// that takes `most` turns at once.
fn host_for(most: usize, members: &[&str]) -> Host {
    let dir = tempfile::tempdir().unwrap();
    let crew = crew_for(dir.path(), most, members);
    start(dir, crew, None)
}

fn crew_for(dir: &std::path::Path, most: usize, members: &[&str]) -> Arc<CrewStore> {
    let mut crew = CrewStore::open(dir);
    crew.turns_at_once = most;
    hire(&crew, members, members.first().copied());
    for id in [SHOP, ADS] {
        let team = json!({ "id": id, "name": id, "members": members });
        crew.upsert_group(serde_json::from_value::<CrewGroup>(team).unwrap())
            .unwrap();
        for member in members {
            crew.chat_in_group(member, id, &chat_in(id, member));
        }
    }
    Arc::new(crew)
}

impl Host {
    /// [`Self::agent`] with the chats for the two teams.
    fn agent_in_teams(&self, member: &str, turns: Vec<FakeTurn>) -> Prompts {
        let mut chats = chats_of(member);
        chats.extend([SHOP, ADS].map(|id| chat_in(id, member)));
        self.acp
            .install_scripted_agent_with_chats(agent_of(member), chats, turns)
    }

    fn send_in(&self, group: &str, text: &str, member: &str) -> Turn {
        let sent = self.engine.send(group, text, &[member.to_string()], None);
        let turn = sent.unwrap().into_iter().find_map(|entry| match entry {
            Entry::Turn(turn) => Some(*turn),
            Entry::Message(_) => None,
        });
        turn.unwrap()
    }

    fn change(&self, member: &str, edit: impl FnOnce(&mut CrewMember)) {
        let mut member = self.crew.state().member(member).cloned().unwrap();
        edit(&mut member);
        self.crew.upsert_member(member, None).unwrap();
    }

    fn answers_questions(&self) {
        let questions = QuestionRendezvous::new(Arc::clone(&self.acp));
        self.relay.set_question_rendezvous(Arc::new(questions));
    }

    fn withdraw(&self, chat: &str, id: &str) {
        let gone = json!({ "agentId": "helper", "sessionId": chat, "questionId": id });
        self.chat_event(events::EVENT_QUESTION_CANCELLED, gone);
    }

    /// Whether `chat` takes a turn of `origin`, sent as a wake or an edited draft
    /// is.
    async fn takes_turn(&self, member: &str, chat: &str, origin: TurnOrigin) -> bool {
        let blocks = vec![ContentBlock::Text(TextContent::new("Outside the queue"))];
        let request = PromptTurnRequest {
            agent_id: agent_of(member),
            session_id: SessionId(chat.to_string()),
            content: blocks.clone(),
            record_content: blocks,
            turn_id: Some(uuid::Uuid::new_v4().to_string()),
            origin,
        };
        match run_prompt_turn(&self.acp, &self.relay, request).await {
            Ok(_) => true,
            Err(PromptTurnError::Busy { .. }) => false,
            Err(error) => panic!("{}", error.kind()),
        }
    }
}

#[tokio::test]
async fn a_third_group_turn_says_where_its_member_is_and_the_own_chat_goes_on() {
    let host = host_for(6, &["ana"]);
    let (first, release_first, first_runs) = hold();
    let (second, release_second, second_runs) = hold();
    host.agent_in_teams("ana", vec![first, second]);
    let in_shop = host.send_in(SHOP, "One", "ana");
    first_runs.await.unwrap();
    let in_ads = host.send_in(ADS, "Two", "ana");
    second_runs.await.unwrap();

    let third = host.send("Three", &["ana"]).remove(0);
    let waits = host.until(&third.id, is_in(Some(in_group(ADS)))).await;
    assert_eq!(waits.waiting, Some(Waiting::Busy));
    assert!(host.own_turn("ana").await.unwrap(), "it was taken at once");

    release_second.send(()).unwrap();
    let third = host.ended(&third.id).await;
    assert_eq!((third.state, third.waits_for), (TurnState::Done, None));
    assert!(third.started_at >= host.ended(&in_ads.id).await.finished_at);
    assert_eq!(host.turn(&in_shop.id).state, TurnState::Running);
    release_first.send(()).unwrap();
}

/// Members are aware of the group while they are busy somewhere else. Only who has
/// no place for it is let go.
#[tokio::test]
async fn who_works_in_one_other_place_hears_what_is_said_to_the_group() {
    let host = host_for(8, &["ana", "ben", "cleo", "dan"]);
    let mut talk = host.crew.state().group(GROUP).cloned().unwrap();
    talk.answers = Answers::Everyone;
    host.crew.upsert_group(talk).unwrap();
    host.change("dan", |member| member.one_at_a_time = true);
    let mut never_end = Vec::new();
    for (member, places) in [
        ("ben", &[SHOP][..]),
        ("cleo", &[SHOP, ADS]),
        ("dan", &[SHOP]),
    ] {
        let (turns, ends) = holds(places.len());
        host.agent_in_teams(member, turns);
        never_end.push(ends);
        for place in places {
            let turn = host.send_in(place, "Count the boxes", member);
            host.until(&turn.id, |turn| turn.state == TurnState::Running)
                .await;
        }
    }
    let ana = host.agent("ana", vec![]);

    let turns = host.send("Who has the keys?", &[]);
    for turn in &turns {
        let turn = host.ended(&turn.id).await;
        let has_heard = ["ana", "ben"].contains(&turn.member_id.as_str());
        let state = if has_heard {
            TurnState::Done
        } else {
            TurnState::Stopped
        };
        assert_eq!(turn.state, state, "{}", turn.member_id);
        assert_eq!(turn.started_at.is_some(), has_heard);
    }
    assert_eq!(turns.len(), 4);
    assert!(times(&ana, "Who has the keys?") > 0);
}

#[tokio::test]
async fn a_group_that_keeps_to_itself_is_only_named_in_itself() {
    let host = host_for(6, &["ana"]);
    let mut team = host.crew.state().group(SHOP).cloned().unwrap();
    team.keeps_to_itself = true;
    host.crew.upsert_group(team).unwrap();
    let (first, _never, first_runs) = hold();
    host.agent_in_teams("ana", vec![first]);
    host.send_in(SHOP, "One", "ana");
    first_runs.await.unwrap();
    host.engine
        .sink
        .note_prompt_accepted(&ideas_chat_of("ana"), Some("idea-1"), TurnOrigin::User);
    let elsewhere = host.send("Two", &["ana"]).remove(0);
    host.until(&elsewhere.id, is_in(None)).await;
    let inside = host.send_in(SHOP, "Three", "ana");
    host.until(&inside.id, is_in(Some(in_group(SHOP)))).await;
}

/// A full host of two. Nothing ends, and still the next one starts once a
/// turn waits for the user. The answer is worth more than the queue.
#[tokio::test]
async fn a_turn_that_asks_the_user_gives_its_place_back_until_the_answer() {
    let host = host_for(2, &["ana", "ben", "cleo", "dan"]);
    let _installed = test_install::install(Arc::clone(&host.engine));
    host.answers_questions();
    let mut releases = Vec::new();
    let mut runs = Vec::new();
    for member in ["ana", "ben", "cleo"] {
        let (turn, release, runs_now) = hold();
        host.agent(member, vec![turn]);
        releases.push(release);
        runs.push(runs_now);
    }
    host.agent("dan", vec![]);
    let mut runs = runs.into_iter();
    host.send("Go", &["ana", "ben"]);
    runs.next().unwrap().await.unwrap();
    runs.next().unwrap().await.unwrap();
    let cleo = host.send("You too", &["cleo"]).remove(0);
    host.until(&cleo.id, is_for_the_host(2)).await;

    let asks = group_chat_of("ana");
    host.raise_question_in(&asks, "q-1");
    runs.next().unwrap().await.unwrap();

    // Three are at work after the answer, and dan waits for two of them.
    host.withdraw(&asks, "q-1");
    let dan = host.send("And you", &["dan"]).remove(0);
    host.until(&dan.id, is_for_the_host(3)).await;
    let mut releases = releases.into_iter();
    releases.next().unwrap().send(()).unwrap();
    host.until(&dan.id, is_for_the_host(2)).await;
    releases.next().unwrap().send(()).unwrap();
    assert_eq!(host.ended(&dan.id).await.state, TurnState::Done);
}

#[tokio::test]
async fn six_open_approvals_stop_nobody() {
    let asking = ["m1", "m2", "m3", "m4", "m5", "m6"];
    let members: Vec<&str> = asking.into_iter().chain(["raka"]).collect();
    let host = host_for(2, &members);
    let _installed = test_install::install(Arc::clone(&host.engine));
    host.answers_questions();
    let mut keep = Vec::new();
    for member in asking {
        let (turn, release, runs) = hold();
        host.agent(member, vec![turn]);
        host.send("Go", &[member]);
        runs.await.unwrap();
        host.raise_question_in(&group_chat_of(member), &format!("q-{member}"));
        keep.push(release);
    }
    host.agent("raka", vec![]);
    let turn = host.send("Go", &["raka"]).remove(0);
    assert_eq!(host.ended(&turn.id).await.state, TurnState::Done);
    let from_host = host.host_turn("raka");
    assert_eq!(host.ended(&from_host.id).await.state, TurnState::Done);
}

#[tokio::test]
async fn an_idea_leaves_the_last_place_to_a_persons_message() {
    let host = host_for(2, &["ana", "ben"]);
    let _installed = test_install::install(Arc::clone(&host.engine));
    let ben = MemberId::parse("ben").unwrap();
    let (turn, release, runs) = hold();
    host.agent("ana", vec![turn]);
    host.agent("ben", vec![]);

    // An idea that gets its agent ready has one place, a message the other.
    let idea = place_for(&ben, &Place::Initiative).unwrap();
    assert!(idea.is_some());
    host.send("Go", &["ana"]);
    runs.await.unwrap();
    drop(idea);

    // Now one is left, which no idea takes.
    assert!(place_for(&ben, &Place::Initiative).is_err());
    let turn = host.send("And you", &["ben"]).remove(0);
    assert_eq!(host.ended(&turn.id).await.state, TurnState::Done);
    release.send(()).unwrap();
    host.wait("the place", || {
        place_for(&ben, &Place::Initiative).is_ok_and(|idea| idea.is_some())
    })
    .await;
}

#[tokio::test]
async fn work_that_a_person_tries_again_goes_as_their_own() {
    let host = host_for(2, &["ana", "ben"]);
    let (turn, release, runs) = hold();
    host.agent("ana", vec![turn]);
    host.agent("ben", vec![]);
    host.send("Go", &["ana"]);
    runs.await.unwrap();

    let hand_off = NewTurn {
        cause: Cause::Handoff,
        ask: Some("Check the numbers".to_string()),
        ..NewTurn::on_message(
            GROUP,
            "a-request",
            target(&host.crew.state(), "ben").unwrap(),
        )
    };
    let hand_off = host.engine.store.queue(&hand_off, now()).unwrap();
    host.engine.wake();
    host.until(&hand_off.id, is_for_the_host(1)).await;
    host.engine.stop_turn(&hand_off.id).unwrap();

    let again = host.engine.retry(&hand_off.id, None).unwrap();
    assert_eq!(host.ended(&again.id).await.state, TurnState::Done);
    release.send(()).unwrap();
}

/// The news of a sub-agent and an edited draft, both to a teammate's chat that
/// is not its own.
#[tokio::test]
async fn outside_the_queue_the_host_waits_and_a_person_does_not() {
    let host = host_for(2, &["ana", "ben"]);
    let _installed = test_install::install(Arc::clone(&host.engine));
    let (turn, release, runs) = hold();
    host.agent("ana", vec![turn]);
    host.agent("ben", vec![]);
    host.send("Go", &["ana"]);
    runs.await.unwrap();

    let chat = teammates_chat_of("ben");
    assert!(!host.takes_turn("ben", &chat, TurnOrigin::Host).await);
    assert!(host.takes_turn("ben", &chat, TurnOrigin::User).await);
    let own = chat_of("ben");
    assert!(host.takes_turn("ben", &own, TurnOrigin::Host).await);
    release.send(()).unwrap();
    host.quiet().await;
    assert!(host.takes_turn("ben", &chat, TurnOrigin::Host).await);
}

/// Both chats of ana reached the limit of the same account, on a host with one
/// place for what it starts itself.
#[tokio::test]
async fn every_chat_goes_on_when_the_limit_of_its_account_resets() {
    let host = host_for(2, &["ana"]);
    let _installed = test_install::install(Arc::clone(&host.engine));
    let (first, _first_ends, _) = hold();
    let (second, _second_ends, _) = hold();
    host.agent_in_teams("ana", vec![first, second]);
    for group in [SHOP, ADS] {
        let (agent, chat) = (agent_of("ana"), SessionId(chat_in(group, "ana")));
        let taken = send_notice(
            &host.acp,
            &host.relay,
            &agent,
            &chat,
            "Go on",
            "claude-limit",
            None,
        );
        assert_eq!(taken.await, Ok(()));
        assert!(host.engine.sink.is_busy(&chat.0), "{group} goes on");
    }
    // Any other turn of the host still waits for them.
    let chat = teammates_chat_of("ana");
    assert!(!host.takes_turn("ana", &chat, TurnOrigin::Host).await);
}

#[tokio::test]
async fn after_a_restart_a_full_queue_starts_in_the_same_order() {
    let members = ["ana", "ben", "cleo", "dan"];
    let dir = tempfile::tempdir().unwrap();
    let crew = crew_for(dir.path(), 2, &members);
    let store = RoomStore::open(&dir.path().join(DB_FILE_NAME)).unwrap();
    let to = |member: &str| target(&crew.state(), member).unwrap();
    let hand_off = NewTurn {
        cause: Cause::Handoff,
        ask: Some("Check the numbers".to_string()),
        ..NewTurn::on_message(GROUP, "a-request", to("dan"))
    };
    let hand_off = store.queue(&hand_off, now()).unwrap().id;
    let mut ids = Vec::new();
    for member in ["ana", "ben", "cleo"] {
        let sent = store.post(GROUP, "Go", &[], vec![to(member)], None, now());
        ids.push(sent.unwrap()[1].id().to_string());
    }
    drop(store);

    let host = with_closed_queue(dir, crew, None, Box::new(|_| None));
    let mut releases = Vec::new();
    for member in ["ana", "ben", "cleo"] {
        let (turn, release, _) = hold();
        host.agent(member, vec![turn]);
        releases.push(release);
    }
    host.agent("dan", vec![]);
    host.engine.start_queue(&tokio::runtime::Handle::current());
    host.until(&ids[2], is_for_the_host(2)).await;
    host.until(&hand_off, is_for_the_host(2)).await;
    let runs = |turn: &Turn| turn.state == TurnState::Running;
    host.until(&ids[0], runs).await;
    host.until(&ids[1], runs).await;

    // Cleo's message is newer than the hand-off and goes before it, and the
    // hand-off leaves a place free.
    let mut releases = releases.into_iter();
    releases.next().unwrap().send(()).unwrap();
    host.until(&ids[2], runs).await;
    releases.next().unwrap().send(()).unwrap();
    host.until(&hand_off, is_for_the_host(1)).await;
    releases.next().unwrap().send(()).unwrap();
    assert_eq!(host.ended(&hand_off).await.state, TurnState::Done);
}

#[tokio::test]
async fn who_does_one_thing_at_a_time_waits_for_the_own_chat_too() {
    let host = host_for(6, &["ana"]);
    let _installed = test_install::install(Arc::clone(&host.engine));
    host.change("ana", |ana| ana.one_at_a_time = true);
    let (own, release_own, own_runs) = hold();
    let (in_group, release_group, group_runs) = hold();
    host.agent("ana", vec![own, in_group]);
    let own = host.own_turn("ana");
    own_runs.await.unwrap();
    let turn = host.send("Go", &["ana"]).remove(0);
    host.until(&turn.id, is_in(Some(Place::Personal))).await;
    release_own.send(()).unwrap();
    assert!(own.await.unwrap());

    group_runs.await.unwrap();
    let other = teammates_chat_of("ana");
    assert!(!host.takes_turn("ana", &other, TurnOrigin::Host).await);
    let own = chat_of("ana");
    let routine = host.takes_turn("ana", &own, TurnOrigin::Host);
    assert!(!routine.await);
    assert!(host.own_turn("ana").await.unwrap(), "a person's words");
    release_group.send(()).unwrap();
    assert_eq!(host.ended(&turn.id).await.state, TurnState::Done);
}

/// The clock stands still while anything can run.
#[tokio::test(start_paused = true)]
async fn a_turn_that_never_ends_does_not_keep_its_place_for_ever() {
    let host = host_for(1, &["ana", "ben"]);
    let (turn, _never, runs) = hold();
    host.agent("ana", vec![turn]);
    let ben = host.agent("ben", vec![]);
    let hangs = host.send("Go", &["ana"]).remove(0);
    runs.await.unwrap();
    let next = host.send("And you", &["ben"]).remove(0);
    tokio::time::sleep(MAX_RUN - ROUND).await;
    assert_eq!(host.turn(&next.id).state, TurnState::Queued);
    tokio::time::sleep(ROUND * 3).await;
    assert_eq!(host.turn(&hangs.id).state, TurnState::Failed);
    assert!(
        host.engine.sink.is_busy(&group_chat_of("ana")),
        "it goes on"
    );
    assert_eq!(host.turn(&next.id).state, TurnState::Done);
    assert_eq!(times(&ben, "And you"), 1);
}
