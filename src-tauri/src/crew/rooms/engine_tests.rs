#![allow(clippy::unwrap_used, clippy::expect_used)]
//! What people see of a group's turns: who answers, in what order, and what
//! ends them. Members run on scripted agents, each with a personal chat, one for
//! the group, one for teammates and one for its own ideas.
//!
//! `until` gives up before the slow round of the queue, so whatever it waits
//! for did not need it.

use agent_client_protocol::schema::v1::{ContentBlock, StopReason, TextContent};
use serde_json::{json, Value};
use tokio::sync::oneshot;
use troupe_crew_words::quote::Reply;

use super::*;
use crate::acp::events;
use crate::acp::manager::FakeTurn;
use crate::acp::session_persistence::{SessionPersistence, SessionRegistration};
use crate::acp::{AgentId, SessionId};
use crate::crew::place::Place;
use crate::crew::rooms::model::{chat_turn_id, Cause};
use crate::crew::rooms::store::DB_FILE_NAME;
use crate::crew::{test_member, CrewGroup, MemberId};
use crate::web::prompt_turn::{run_prompt_turn, PromptTurnRequest};
use crate::web::watch::WatchKind;
use crate::web::ws::{outbound_channel, Outbound};

#[path = "engine/arriving_tests.rs"]
mod arriving_tests;
#[path = "engine/clean_up_tests.rs"]
mod clean_up_tests;
#[path = "engine/elsewhere_tests.rs"]
mod elsewhere_tests;
#[path = "engine/files_tests.rs"]
mod files_tests;
#[path = "engine/hand_offs_tests.rs"]
mod hand_offs_tests;
#[path = "engine/look_back_tests.rs"]
mod look_back_tests;
#[path = "engine/opening_tests.rs"]
mod opening_tests;
#[path = "engine/queue_tests.rs"]
mod queue_tests;
#[path = "engine/ran_on_tests.rs"]
mod ran_on_tests;
#[path = "engine/routine_tests.rs"]
mod routine_tests;
#[path = "engine/take_back_tests.rs"]
mod take_back_tests;
#[path = "engine/until_done_tests.rs"]
mod until_done_tests;

const GROUP: &str = "launch";

type Prompts = Arc<Mutex<Vec<Vec<ContentBlock>>>>;

#[path = "engine/in_chat_tests.rs"]
mod in_chat_tests;

struct Host {
    engine: Arc<RoomsEngine>,
    crew: Arc<CrewStore>,
    acp: Arc<AcpManager>,
    relay: Arc<WsRelaySink>,
    dir: tempfile::TempDir,
}

/// The personal chat of `member`.
fn chat_of(member: &str) -> String {
    format!("{member}-chat")
}

/// The chat `member` has for the group.
fn group_chat_of(member: &str) -> String {
    chat_in(GROUP, member)
}

/// The chat `member` has for what teammates hand it outside a group.
fn teammates_chat_of(member: &str) -> String {
    format!("{member}-teammates")
}

/// The chat `member` has for what it begins by itself.
fn ideas_chat_of(member: &str) -> String {
    format!("{member}-ideas")
}

fn chat_in(group: &str, member: &str) -> String {
    format!("{member}-{group}")
}

/// Every chat of `member` that a test may use.
fn chats_of(member: &str) -> Vec<String> {
    let own_group = format!("{member}-group");
    let groups = [GROUP, &own_group];
    let mut chats = vec![
        chat_of(member),
        teammates_chat_of(member),
        ideas_chat_of(member),
    ];
    chats.extend(groups.iter().map(|group| chat_in(group, member)));
    chats
}

fn agent_of(member: &str) -> AgentId {
    AgentId(format!("{member}-agent"))
}

fn group(members: &[&str], lead: Option<&str>) -> CrewGroup {
    serde_json::from_value(json!({
        "id": GROUP, "name": "Launch", "members": members, "lead": lead,
        "brief": "We ship on Friday."
    }))
    .unwrap()
}

/// A crew of `members`, each with an open chat for every place, in one group.
fn crew(dir: &std::path::Path, members: &[&str], lead: Option<&str>) -> Arc<CrewStore> {
    let crew = Arc::new(CrewStore::open(dir));
    hire(&crew, members, lead);
    crew
}

fn hire(crew: &CrewStore, members: &[&str], lead: Option<&str>) {
    for id in members {
        let view = crew.upsert_member(test_member(id), None).unwrap();
        let hire = view.state.member(id).unwrap().created_at;
        crew.set_member_chat(&MemberId::parse(id).unwrap(), hire, Some(&chat_of(id)))
            .unwrap();
        crew.chat_in_place(id, &Place::Teammates, &teammates_chat_of(id));
        crew.chat_in_place(id, &Place::Initiative, &ideas_chat_of(id));
    }
    crew.upsert_group(group(members, lead)).unwrap();
    for id in members {
        crew.chat_in_group(id, GROUP, &group_chat_of(id));
    }
}

fn start(
    dir: tempfile::TempDir,
    crew: Arc<CrewStore>,
    persistence: Option<Arc<SessionPersistence>>,
) -> Host {
    start_with(dir, crew, persistence, Box::new(|_| None))
}

fn start_with(
    dir: tempfile::TempDir,
    crew: Arc<CrewStore>,
    persistence: Option<Arc<SessionPersistence>>,
    resolve: OwnedResolver,
) -> Host {
    let host = with_closed_queue(dir, crew, persistence, resolve);
    host.engine.start_queue(&tokio::runtime::Handle::current());
    host
}

fn with_closed_queue(
    dir: tempfile::TempDir,
    crew: Arc<CrewStore>,
    persistence: Option<Arc<SessionPersistence>>,
    resolve: OwnedResolver,
) -> Host {
    let sink = RoomsSink::new();
    let (relay, acp) = match persistence {
        Some(persistence) => {
            let relay = Arc::new(WsRelaySink::with_persistence(64, Arc::clone(&persistence)));
            let acp = AcpManager::with_persistence(vec![relay.clone(), sink.clone()], persistence);
            (relay, acp)
        }
        None => {
            let relay = Arc::new(WsRelaySink::new());
            let acp = AcpManager::new(vec![relay.clone(), sink.clone()]);
            (relay, acp)
        }
    };
    let acp = Arc::new(acp);
    let engine = RoomsEngine::new(
        RoomStore::open(&dir.path().join(DB_FILE_NAME)).unwrap(),
        Arc::clone(&crew),
        Arc::clone(&acp),
        Arc::clone(&relay),
        sink,
        resolve,
    );
    Host {
        engine,
        crew,
        acp,
        relay,
        dir,
    }
}

fn host(members: &[&str], lead: Option<&str>) -> Host {
    let dir = tempfile::tempdir().unwrap();
    let crew = crew(dir.path(), members, lead);
    start(dir, crew, None)
}

/// Lets no change of a saved turn through, as a full disk does.
fn fill_disk(dir: &std::path::Path) -> rusqlite::Connection {
    fail_updates(dir, "UPDATE")
}

fn fail_updates(dir: &std::path::Path, which: &str) -> rusqlite::Connection {
    let db = rusqlite::Connection::open(dir.join(DB_FILE_NAME)).unwrap();
    db.execute_batch(&format!(
        "CREATE TRIGGER disk_full BEFORE {which} ON entry
         BEGIN SELECT RAISE(ABORT, 'full'); END;"
    ))
    .unwrap();
    db
}

fn free_disk(db: &rusqlite::Connection) {
    db.execute_batch("DROP TRIGGER disk_full").unwrap();
}

/// A turn that runs until it is released or cancelled.
fn hold() -> (FakeTurn, oneshot::Sender<()>, oneshot::Receiver<()>) {
    let (release_tx, release) = oneshot::channel();
    let (entered, entered_rx) = oneshot::channel();
    (FakeTurn::Hold { release, entered }, release_tx, entered_rx)
}

impl Host {
    fn agent(&self, member: &str, turns: Vec<FakeTurn>) -> Prompts {
        self.acp
            .install_scripted_agent_with_chats(agent_of(member), chats_of(member), turns)
    }

    /// The chat `member` works in now. When it is idle, the group's or the one
    /// for teammates once it worked there.
    fn works_in(&self, member: &str) -> String {
        let (own, sink) = (chat_of(member), &self.engine.sink);
        if sink.is_busy(&own) {
            return own;
        }
        let others = [group_chat_of(member), teammates_chat_of(member)];
        let busy = others.iter().find(|chat| sink.is_busy(chat));
        let worked = || others.iter().find(|chat| sink.works_for(chat).is_some());
        busy.or_else(worked).cloned().unwrap_or(own)
    }

    /// None of `member`'s chats runs a turn.
    fn is_free(&self, member: &str) -> bool {
        let sink = &self.engine.sink;
        !chats_of(member).iter().any(|chat| sink.is_busy(chat))
    }

    /// Posts a message and answers its turns.
    fn send(&self, text: &str, mentions: &[&str]) -> Vec<Turn> {
        let mentions: Vec<String> = mentions.iter().map(|id| (*id).to_string()).collect();
        self.engine
            .send(GROUP, text, &mentions, None)
            .unwrap()
            .into_iter()
            .filter_map(|entry| match entry {
                Entry::Turn(turn) => Some(*turn),
                Entry::Message(_) => None,
            })
            .collect()
    }

    fn refusal(&self, text: &str, mentions: &[&str]) -> &'static str {
        let mentions: Vec<String> = mentions.iter().map(|id| (*id).to_string()).collect();
        self.engine
            .send(GROUP, text, &mentions, None)
            .unwrap_err()
            .code()
    }

    fn turn(&self, id: &str) -> Turn {
        self.engine.store.turn(id).unwrap().unwrap()
    }

    async fn until(&self, id: &str, wanted: impl Fn(&Turn) -> bool) -> Turn {
        let began = std::time::Instant::now();
        while began.elapsed() < ROUND * 2 / 3 {
            let turn = self.turn(id);
            if wanted(&turn) {
                return turn;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        panic!("the turn stayed {:?}", self.turn(id));
    }

    async fn ended(&self, id: &str) -> Turn {
        self.until(id, |turn| turn.finished_at.is_some()).await
    }

    /// A turn the user starts in the member's own chat.
    fn own_turn(&self, member: &str) -> tokio::task::JoinHandle<bool> {
        let (acp, relay) = (Arc::clone(&self.acp), Arc::clone(&self.relay));
        let blocks = vec![ContentBlock::Text(TextContent::new("Something else"))];
        let request = PromptTurnRequest {
            agent_id: agent_of(member),
            session_id: SessionId(chat_of(member)),
            content: blocks.clone(),
            record_content: blocks,
            turn_id: Some(uuid::Uuid::new_v4().to_string()),
            origin: TurnOrigin::User,
        };
        tokio::spawn(async move { run_prompt_turn(&acp, &relay, request).await.is_ok() })
    }

    /// The agent of `member` says `text` in the turn it runs.
    fn say(&self, member: &str, text: &str) {
        self.say_in(&self.works_in(member), member, text);
    }

    fn say_in(&self, chat: &str, member: &str, text: &str) {
        let event = events::MessageChunkEvent {
            agent_id: agent_of(member),
            session_id: SessionId(chat.to_string()),
            role: events::ChunkRole::Agent,
            content: ContentBlock::Text(TextContent::new(text)),
            message_id: None,
            parent_tool_call_id: None,
            sender: None,
        };
        events::fan_out(
            self.acp.sinks(),
            Some(chat),
            events::EVENT_MESSAGE_CHUNK,
            &event,
        );
    }

    fn set_paused(&self, member: &str, paused: bool) {
        let mut member = self.crew.state().member(member).cloned().unwrap();
        member.paused = paused;
        self.crew.upsert_member(member, None).unwrap();
    }

    /// Queues a turn no person asked for.
    fn host_turn(&self, member: &str) -> Turn {
        let target = target(&self.crew.state(), member).unwrap();
        let turn = NewTurn {
            cause: Cause::Handoff,
            ask: Some("Check the numbers".to_string()),
            ..NewTurn::on_message(GROUP, "a-request", target)
        };
        let turn = self.engine.store.queue(&turn, now()).unwrap();
        self.engine.wake();
        turn
    }
}

/// How often the agent was sent `text`.
fn times(prompts: &Prompts, text: &str) -> usize {
    prompts
        .lock()
        .iter()
        .filter(|blocks| {
            blocks.iter().any(
                |block| matches!(block, ContentBlock::Text(block) if block.text.contains(text)),
            )
        })
        .count()
}

#[tokio::test]
async fn a_message_goes_to_who_it_mentions_or_else_to_the_lead() {
    let host = host(&["ana", "ben", "cleo"], Some("ana"));
    let ana = host.agent("ana", vec![]);
    let ben = host.agent("ben", vec![]);

    let turns = host.send("Who is free?", &["ben", "ben"]);
    assert_eq!(turns.len(), 1);
    assert_eq!(turns[0].member_id, "ben");
    assert_eq!(turns[0].state, TurnState::Queued);
    let turn = host.ended(&turns[0].id).await;
    assert_eq!(turn.state, TurnState::Done);
    assert_eq!(turn.chat_id.as_deref(), Some("ben-launch"));
    assert_eq!(turn.chat_turn_id, Some(format!("crew-{}", turn.id)));
    assert!(ana.lock().is_empty());

    let turns = host.send("And who leads?", &[]);
    assert_eq!(turns[0].member_id, "ana");
    host.ended(&turns[0].id).await;
    assert_eq!(times(&ana, "Group · Launch\n\nAnd who leads?"), 1);
    assert_eq!(times(&ana, "User: Who is free?"), 1, "what it missed");
    assert_eq!(times(&ben, "And who leads?"), 0);
}

/// Who gets a message is what the app says, not who is named in its text.
#[tokio::test]
async fn a_name_in_the_quote_of_a_reply_wakes_nobody() {
    let host = host(&["ana", "ben", "cleo"], Some("ana"));
    let ana = host.agent("ana", vec![]);
    let ben = host.agent("ben", vec![]);
    let cleo = host.agent("cleo", vec![]);
    let reply = Reply::to("Ben", "@cleo has the list, and ana knows it").unwrap();

    let turns = host.send(&reply.over("Thank you"), &["ben"]);
    assert_eq!(turns.len(), 1);
    assert_eq!(turns[0].member_id, "ben");
    host.ended(&turns[0].id).await;
    assert_eq!(times(&ben, "> Ben: @cleo has the list"), 1);
    assert!(ana.lock().is_empty() && cleo.lock().is_empty());

    // Its author has left, so it goes as any message does.
    let turns = host.send(&reply.over("Who does it now?"), &[]);
    assert_eq!(turns.len(), 1);
    assert_eq!(turns[0].member_id, "ana");
    host.ended(&turns[0].id).await;
    assert!(cleo.lock().is_empty());
}

#[tokio::test]
async fn a_message_nobody_may_answer_is_refused_and_not_kept() {
    let members = ["ana", "ben", "cleo", "dan", "eve", "fay"];
    let host = host(&members, None);
    host.crew.upsert_member(test_member("gus"), None).unwrap();

    assert_eq!(host.refusal("Hi", &[]), "CREW_GROUP_NEEDS_MENTION");
    assert_eq!(host.refusal("Hi", &["gus"]), "VALIDATION_ERROR");
    assert_eq!(host.refusal("Hi", &members), "VALIDATION_ERROR");
    assert_eq!(host.refusal(" \n", &["ana"]), "VALIDATION_ERROR");
    let long = "a".repeat(MAX_MESSAGE_BYTES + 1);
    assert_eq!(host.refusal(&long, &["ana"]), "VALIDATION_ERROR");
    let unknown = host.engine.send("nowhere", "Hi", &[], None).unwrap_err();
    assert_eq!(unknown.code(), "not_found");
    let mut archived = group(&members, Some("ana"));
    archived.archived = true;
    host.crew.upsert_group(archived).unwrap();
    assert_eq!(host.refusal("Hi", &["ana"]), "CREW_GROUP_ARCHIVED");

    let page = host.engine.store.page(GROUP, None, 10).unwrap();
    assert!(page.entries.is_empty());
}

#[tokio::test]
async fn one_member_takes_one_message_at_a_time_and_two_members_work_together() {
    let host = host(&["ana", "ben"], Some("ana"));
    let (first, release_first, first_runs) = hold();
    let (other, release_other, other_runs) = hold();
    let ana = host.agent("ana", vec![first]);
    host.agent("ben", vec![other]);

    let one = host.send("One", &["ana"]).remove(0);
    let two = host.send("Two", &["ana"]).remove(0);
    let three = host.send("Three", &["ben"]).remove(0);
    first_runs.await.unwrap();
    other_runs.await.unwrap();
    let two = host
        .until(&two.id, |turn| turn.waiting == Some(Waiting::Busy))
        .await;
    assert_eq!(two.state, TurnState::Queued);
    assert_eq!(times(&ana, "Two"), 0);

    release_first.send(()).unwrap();
    let two = host.ended(&two.id).await;
    let one = host.turn(&one.id);
    assert_eq!(two.state, TurnState::Done);
    assert!(two.started_at >= one.finished_at);
    assert_eq!(host.turn(&three.id).state, TurnState::Running);
    release_other.send(()).unwrap();
    assert_eq!(host.ended(&three.id).await.state, TurnState::Done);
}

/// The clock stands still while anything can run, so the turn starts here
/// only because the member got free, not because a timer passed.
#[tokio::test(start_paused = true)]
async fn a_turn_starts_as_soon_as_its_member_gets_free() {
    let host = host(&["ana"], Some("ana"));
    let (first, release_first, first_runs) = hold();
    let ana = host.agent("ana", vec![first]);
    host.send("First", &[]);
    first_runs.await.unwrap();
    let began = tokio::time::Instant::now();

    let turn = host.send("When you can", &[]).remove(0);
    let (shared, id) = (&host, turn.id.as_str());
    let reaches = move |wanted: TurnState, waiting: Option<Waiting>| async move {
        for _ in 0..100_000 {
            let turn = shared.turn(id);
            if turn.state == wanted && turn.waiting == waiting {
                return;
            }
            tokio::task::yield_now().await;
        }
        panic!("the turn stayed {:?}", shared.turn(id));
    };
    reaches(TurnState::Queued, Some(Waiting::Busy)).await;
    assert_eq!(times(&ana, "When you can"), 0);
    release_first.send(()).unwrap();
    reaches(TurnState::Done, None).await;
    assert_eq!(began.elapsed(), Duration::ZERO);
}

/// Neither waits for the other: the user gets an answer while the member works
/// in a group, and the group while the member answers the user.
#[tokio::test]
async fn a_member_answers_in_its_own_chat_while_it_works_in_a_group() {
    let host = host(&["ana"], Some("ana"));
    let (in_group, release_group, group_runs) = hold();
    let ana = host.agent("ana", vec![in_group]);
    let turn = host.send("Check the orders", &[]).remove(0);
    group_runs.await.unwrap();
    assert!(host.own_turn("ana").await.unwrap(), "it was taken at once");
    assert_eq!(host.turn(&turn.id).state, TurnState::Running);
    assert_eq!(times(&ana, "Something else"), 1);
    release_group.send(()).unwrap();
    host.ended(&turn.id).await;

    let (own, release_own, own_runs) = hold();
    host.agent("ana", vec![own]);
    let own_turn = host.own_turn("ana");
    own_runs.await.unwrap();
    let turn = host.send("And the stock", &[]).remove(0);
    assert_eq!(host.ended(&turn.id).await.state, TurnState::Done);
    assert!(host.engine.sink.is_busy(&chat_of("ana")));
    release_own.send(()).unwrap();
    assert!(own_turn.await.unwrap());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_turn_keeps_what_its_member_said_in_it_and_nothing_else() {
    let dir = tempfile::tempdir().unwrap();
    let persistence = SessionPersistence::open(dir.path().join("sessions"))
        .await
        .unwrap();
    persistence
        .register_session(SessionRegistration {
            session_id: group_chat_of("ana"),
            cwd: dir.path().to_path_buf(),
            ..Default::default()
        })
        .await
        .unwrap();
    let crew = crew(dir.path(), &["ana"], Some("ana"));
    let host = start(dir, crew, Some(persistence));
    let (first, release_first, first_runs) = hold();
    let (second, release_second, second_runs) = hold();
    host.agent("ana", vec![first, second]);

    let one = host.send("One", &[]).remove(0);
    first_runs.await.unwrap();
    host.say("ana", "The first answer");
    release_first.send(()).unwrap();
    let one = host.ended(&one.id).await;
    assert_eq!(one.text.as_deref(), Some("The first answer"));

    let two = host.send("Two", &[]).remove(0);
    second_runs.await.unwrap();
    host.say("ana", "The second answer");
    release_second.send(()).unwrap();
    let two = host.ended(&two.id).await;
    assert_eq!(two.text.as_deref(), Some("The second answer"));

    let silent = host.send("Three", &[]).remove(0);
    let silent = host.ended(&silent.id).await;
    assert_eq!(silent.state, TurnState::Done);
    assert_eq!(silent.text, None);
}

#[tokio::test]
async fn a_pause_holds_back_the_hosts_turns_but_not_a_persons_message() {
    let host = host(&["ana"], Some("ana"));
    let ana = host.agent("ana", vec![]);
    host.set_paused("ana", true);

    let waits = host.host_turn("ana");
    host.until(&waits.id, |turn| turn.waiting == Some(Waiting::Paused))
        .await;
    let asked = host.send("Still there?", &[]).remove(0);
    assert_eq!(host.ended(&asked.id).await.state, TurnState::Done);
    assert_eq!(times(&ana, "Check the numbers"), 0);

    host.set_paused("ana", false);
    assert_eq!(host.ended(&waits.id).await.state, TurnState::Done);
    assert_eq!(times(&ana, "Check the numbers"), 1);
}

#[tokio::test]
async fn a_stopped_turn_ends_and_frees_its_member() {
    let host = host(&["ana"], Some("ana"));
    let (running, _never, runs) = hold();
    let ana = host.agent("ana", vec![running]);
    let one = host.send("One", &[]).remove(0);
    runs.await.unwrap();
    let two = host.send("Two", &[]).remove(0);

    assert_eq!(host.engine.stop_turn(&two.id).unwrap(), 1);
    assert_eq!(host.turn(&two.id).state, TurnState::Stopped);
    assert_eq!(host.engine.stop_turn(&one.id).unwrap(), 1);
    let stopped = host.ended(&one.id).await;
    assert_eq!((stopped.state, stopped.reason), (TurnState::Stopped, None));
    assert_eq!(host.engine.stop_turn(&one.id).unwrap(), 0, "again is fine");

    // Only a cancelled chat takes another turn.
    let three = host.send("Three", &[]).remove(0);
    assert_eq!(host.ended(&three.id).await.state, TurnState::Done);
    assert_eq!(times(&ana, "Group · Launch\n\nTwo"), 0);
    assert_eq!(
        host.engine.stop_turn("no-such-turn").unwrap_err().code(),
        "not_found"
    );
}

#[tokio::test]
async fn stopping_a_message_stops_everyone_it_set_to_work() {
    let host = host(&["ana", "ben"], None);
    let (one, _never, ana_runs) = hold();
    let (two, _nor_this, ben_runs) = hold();
    host.agent("ana", vec![one]);
    host.agent("ben", vec![two]);
    let turns = host.send("Both of you", &["ana", "ben"]);
    ana_runs.await.unwrap();
    ben_runs.await.unwrap();

    assert_eq!(host.engine.stop_request(&turns[0].request_id).unwrap(), 2);
    for turn in &turns {
        assert_eq!(host.turn(&turn.id).state, TurnState::Stopped);
    }
}

#[tokio::test]
async fn a_turn_cancelled_in_the_groups_chat_is_stopped_in_the_group() {
    let host = host(&["ana"], Some("ana"));
    let (running, _never, runs) = hold();
    host.agent("ana", vec![running]);
    let turn = host.send("Go", &[]).remove(0);
    runs.await.unwrap();

    host.acp
        .cancel_prompt(&agent_of("ana"), SessionId(group_chat_of("ana")))
        .await
        .unwrap();
    assert_eq!(host.ended(&turn.id).await.state, TurnState::Stopped);
}

#[tokio::test]
async fn a_late_stop_leaves_the_chats_next_turn_alone() {
    let host = host(&["ana"], Some("ana"));
    let (second, release_second, second_runs) = hold();
    host.agent("ana", vec![FakeTurn::Stop(StopReason::EndTurn), second]);
    let turn = host.send("Quick one", &[]).remove(0);
    host.ended(&turn.id).await;
    let next = host.send("And another", &[]).remove(0);
    second_runs.await.unwrap();

    assert_eq!(host.engine.stop_turn(&turn.id).unwrap(), 0);
    host.engine
        .stop_chat(&turn, &agent_of("ana"), &SessionId(group_chat_of("ana")))
        .await;
    assert_eq!(host.turn(&turn.id).state, TurnState::Done);
    // A cancelled turn would have dropped its end of this.
    release_second.send(()).unwrap();
    assert_eq!(host.ended(&next.id).await.state, TurnState::Done);
}

#[tokio::test]
async fn a_failed_turn_can_be_tried_again_and_a_done_one_cannot() {
    let host = host(&["ana"], Some("ana"));
    let ana = host.agent("ana", vec![FakeTurn::Fail("no".to_string())]);
    let turn = host.send("Try this", &[]).remove(0);
    let failed = host.ended(&turn.id).await;
    assert_eq!(failed.state, TurnState::Failed);
    assert_eq!(failed.reason.as_deref(), Some("turn_failed"));

    let again = host.engine.retry(&turn.id, None).unwrap();
    assert_eq!(again.retry_of.as_ref(), Some(&turn.id));
    assert_eq!(again.request_id, turn.request_id);
    let again = host.ended(&again.id).await;
    assert_eq!(again.state, TurnState::Done);
    assert_eq!(times(&ana, "Try this"), 2);
    let refused = host.engine.retry(&again.id, None).unwrap_err();
    assert_eq!(refused.code(), "CREW_TURN_STATE");

    host.crew.upsert_group(group(&[], None)).unwrap();
    let refused = host.engine.retry(&turn.id, None).unwrap_err();
    assert_eq!(refused.code(), "VALIDATION_ERROR");
}

#[tokio::test]
async fn a_restart_ends_what_ran_and_goes_on_with_what_waited() {
    let dir = tempfile::tempdir().unwrap();
    let crew = crew(dir.path(), &["ana"], Some("ana"));
    let ana = target(&crew.state(), "ana").unwrap();
    let store = RoomStore::open(&dir.path().join(DB_FILE_NAME)).unwrap();
    let mut ids = Vec::new();
    for text in ["Cut off", "Still waiting", "No place yet"] {
        let entries = store.post(GROUP, text, &[], vec![ana.clone()], None, now());
        ids.push(entries.unwrap()[1].id().to_string());
    }
    store.claim(&ids[0], now()).unwrap().unwrap();
    // The host stopped while this one looked for a free place.
    let looks = store.take(&ids[2], now()).unwrap().unwrap();
    assert_eq!((looks.state, looks.started_at), (TurnState::Running, None));
    drop(store);

    let host = start(dir, crew, None);
    let prompts = host.agent("ana", vec![]);
    let cut_off = host.turn(&ids[0]);
    assert_eq!(cut_off.state, TurnState::Failed);
    assert_eq!(cut_off.reason.as_deref(), Some("host_stopped"));
    assert_eq!(host.ended(&ids[1]).await.state, TurnState::Done);
    assert_eq!(host.ended(&ids[2]).await.state, TurnState::Done);
    assert_eq!(times(&prompts, "Group · Launch\n\nNo place yet"), 1);
    assert_eq!(times(&prompts, "Group · Launch\n\nCut off"), 0);
    assert!(host.dir.path().join(DB_FILE_NAME).exists());
}

/// The group changed since, so a new command like it would be refused.
#[tokio::test]
async fn a_command_sent_again_answers_what_it_stored() {
    let host = host(&["ana"], Some("ana"));
    host.agent("ana", vec![FakeTurn::Fail("no".to_string())]);
    let ids = |entries: Vec<Entry>| -> Vec<String> {
        entries.iter().map(|entry| entry.id().to_string()).collect()
    };
    let send = || host.engine.send(GROUP, "Go", &[], Some("send-1")).unwrap();
    let sent = ids(send());
    host.ended(&sent[1]).await;
    let retry = || host.engine.retry(&sent[1], Some("retry-1")).unwrap();
    let again = retry();
    host.ended(&again.id).await;
    let mut archived = group(&["ana"], Some("ana"));
    archived.archived = true;
    host.crew.upsert_group(archived).unwrap();

    assert_eq!(ids(send()), sent, "the message and its first turn");
    assert_eq!(retry().id, again.id);
    let page = host.engine.store.page(GROUP, None, 10).unwrap();
    assert_eq!(page.entries.len(), 3);
}

#[tokio::test(start_paused = true)]
async fn nothing_is_taken_until_the_turns_of_the_last_host_have_ended() {
    let dir = tempfile::tempdir().unwrap();
    let crew = crew(dir.path(), &["ana"], Some("ana"));
    let ana = target(&crew.state(), "ana").unwrap();
    let store = RoomStore::open(&dir.path().join(DB_FILE_NAME)).unwrap();
    let entries = store.post(GROUP, "Cut off", &[], vec![ana], None, now());
    let id = entries.unwrap()[1].id().to_string();
    store.claim(&id, now()).unwrap().unwrap();
    drop(store);
    let disk = fill_disk(dir.path());

    let host = start(dir, crew, None);
    host.agent("ana", vec![]);
    tokio::time::sleep(ROUND / 2).await;
    assert_eq!(host.refusal("Hi", &[]), "CREW_ROOMS_UNAVAILABLE");
    let refused = host.engine.retry(&id, None).unwrap_err();
    assert_eq!(refused.code(), "CREW_ROOMS_UNAVAILABLE");

    free_disk(&disk);
    tokio::time::sleep(ROUND * 2).await;
    assert_eq!(host.turn(&id).reason.as_deref(), Some("host_stopped"));
    let turn = host.send("Hi", &[]).remove(0);
    assert_eq!(host.ended(&turn.id).await.state, TurnState::Done);
}

#[tokio::test(start_paused = true)]
async fn an_end_that_could_not_be_saved_is_saved_later() {
    let host = host(&["ana"], Some("ana"));
    let (running, release, runs) = hold();
    host.agent("ana", vec![running]);
    let turn = host.send("Go", &[]).remove(0);
    runs.await.unwrap();
    let disk = fill_disk(host.dir.path());
    release.send(()).unwrap();
    tokio::time::sleep(ROUND / 2).await;
    assert_eq!(host.turn(&turn.id).state, TurnState::Running);

    free_disk(&disk);
    tokio::time::sleep(ROUND * 2).await;
    assert_eq!(host.turn(&turn.id).state, TurnState::Done);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_turn_whose_agent_goes_down_with_the_host_was_cut_off() {
    let dir = tempfile::tempdir().unwrap();
    let persistence = SessionPersistence::open(dir.path().join("sessions"))
        .await
        .unwrap();
    let crew = crew(dir.path(), &["ana"], Some("ana"));
    let going_down = Arc::clone(&persistence);
    // Asked for while the member's chat opens.
    let resolve: OwnedResolver = Box::new(move |_| {
        going_down.begin_process_shutdown();
        None
    });
    let host = start_with(dir, crew, Some(persistence), resolve);

    let turn = host.send("Go", &[]).remove(0);
    let turn = host.ended(&turn.id).await;
    assert_eq!(turn.state, TurnState::Failed);
    assert_eq!(turn.reason.as_deref(), Some("host_stopped"));
}

#[tokio::test]
async fn a_member_taken_out_of_the_group_only_ends_what_it_has_begun() {
    let host = host(&["ana", "ben"], Some("ana"));
    let (running, release, runs) = hold();
    let ana = host.agent("ana", vec![running]);
    let one = host.send("One", &[]).remove(0);
    runs.await.unwrap();
    let two = host.send("Two", &[]).remove(0);

    host.crew
        .upsert_group(group(&["ben"], Some("ben")))
        .unwrap();
    let two = host.ended(&two.id).await;
    assert_eq!(two.state, TurnState::Failed);
    assert_eq!(two.reason.as_deref(), Some("not_in_group"));
    assert_eq!(host.turn(&one.id).state, TurnState::Running);
    release.send(()).unwrap();
    assert_eq!(host.ended(&one.id).await.state, TurnState::Done);
    assert_eq!(times(&ana, "Group · Launch\n\nTwo"), 0);
}

#[tokio::test]
async fn letting_a_member_go_ends_its_turns_and_cancels_its_chat() {
    let host = host(&["ana", "ben"], Some("ana"));
    let (running, _never, runs) = hold();
    let ana = host.agent("ana", vec![running]);
    let one = host.send("One", &[]).remove(0);
    let two = host.send("Two", &[]).remove(0);
    runs.await.unwrap();

    host.crew.let_go("ana").unwrap();
    for id in [&one.id, &two.id] {
        let turn = host.ended(id).await;
        assert_eq!(turn.state, TurnState::Failed);
        assert_eq!(turn.reason.as_deref(), Some("member_gone"));
    }
    let began = std::time::Instant::now();
    while !host.is_free("ana") {
        assert!(began.elapsed() < ROUND, "the chat was not cancelled");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert_eq!(times(&ana, "Group · Launch\n\nTwo"), 0);
}

#[tokio::test]
async fn a_new_hire_with_an_old_id_does_not_get_the_old_queue() {
    let host = host(&["ana"], Some("ana"));
    let ana = host.agent("ana", vec![]);
    let mut earlier = target(&host.crew.state(), "ana").unwrap();
    earlier.hire -= 1;
    let turn = NewTurn {
        ask: Some("For who was here before".to_string()),
        ..NewTurn::on_message(GROUP, "an-old-message", earlier)
    };
    let turn = host.engine.store.queue(&turn, now()).unwrap();
    host.engine.wake();

    let turn = host.ended(&turn.id).await;
    assert_eq!(turn.reason.as_deref(), Some("member_gone"));
    assert!(ana.lock().is_empty());
}

#[tokio::test]
async fn a_turn_that_waited_a_day_fails() {
    let host = host(&["ana"], Some("ana"));
    let ana = host.agent("ana", vec![]);
    let entries = host.engine.store.post(
        GROUP,
        "Yesterday",
        &[],
        vec![target(&host.crew.state(), "ana").unwrap()],
        None,
        now() - MAX_WAIT_MS - 1000,
    );
    let id = entries.unwrap()[1].id().to_string();
    host.engine.wake();
    let turn = host.ended(&id).await;
    assert_eq!(turn.reason.as_deref(), Some("waited_too_long"));
    assert!(ana.lock().is_empty());
}

#[tokio::test]
async fn deleting_a_group_stops_its_work_and_drops_its_transcript() {
    let host = host(&["ana"], Some("ana"));
    let (running, _never, runs) = hold();
    host.agent("ana", vec![running]);
    host.send("Go", &[]);
    runs.await.unwrap();
    let (out, mut frames) = outbound_channel(64, 15);
    let watches = host.relay.watches();
    for scope in [watch::group_scope(GROUP), watch::GROUPS_SCOPE.to_string()] {
        watches
            .subscribe(WatchKind::Crew, &scope, &out, || Value::Null)
            .unwrap();
    }

    host.crew.delete_group(GROUP).unwrap();

    let page = host.engine.store.page(GROUP, None, 10).unwrap();
    assert!(page.entries.is_empty());
    let mut deltas: Vec<Value> = Vec::new();
    // The list of groups may come a moment later.
    while !deltas.iter().any(|delta| delta["groups"] == json!([])) {
        let frame = tokio::time::timeout(ROUND, frames.recv()).await.unwrap();
        if let Some(Outbound::Watch(frame)) = frame {
            deltas.extend(frame.delta_value().cloned());
        }
    }
    let last = |key: &str| deltas.iter().rev().find(|delta| delta.get(key).is_some());
    assert_eq!(
        last("groupId"),
        Some(&json!({ "groupId": GROUP, "entries": [], "deleted": true }))
    );
    assert_eq!(
        last("groups"),
        Some(&json!({ "groups": [], "handoffsRev": 0, "unseen": [] }))
    );
    let scope = watch::group_scope(GROUP);
    assert_eq!(watches.subscriber_count(WatchKind::Crew, &scope), 0);
    let began = std::time::Instant::now();
    while !host.is_free("ana") {
        assert!(began.elapsed() < ROUND, "the chat was not cancelled");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

#[tokio::test]
async fn watchers_follow_a_turn_from_queued_to_done() {
    let host = host(&["ana"], Some("ana"));
    host.agent("ana", vec![]);
    let (out, mut frames) = outbound_channel(64, 15);
    let scope = watch::group_scope(GROUP);
    let watches = host.relay.watches();
    watches
        .subscribe(WatchKind::Crew, &scope, &out, || {
            watch::group_value(&host.engine.store, GROUP)
        })
        .unwrap();
    watches
        .subscribe(WatchKind::Crew, watch::GROUPS_SCOPE, &out, || {
            watch::groups_value(&host.crew, &host.engine.store)
        })
        .unwrap();

    let turn = host.send("Go\nnow", &[]).remove(0);
    host.ended(&turn.id).await;

    let (mut revs, mut states, mut running, mut last) = (vec![], vec![], vec![], Value::Null);
    // The end is sent right after it is stored.
    while states.last() != Some(&json!("done")) || running.last() != Some(&json!(0)) {
        let frame = tokio::time::timeout(ROUND, frames.recv()).await.unwrap();
        let Some(Outbound::Watch(frame)) = frame else {
            continue;
        };
        let Some(delta) = frame.delta_value() else {
            continue;
        };
        if let Some(groups) = delta.get("groups") {
            running.push(groups[0]["running"].clone());
            last = groups[0]["last"].clone();
        }
        for entry in delta["entries"].as_array().into_iter().flatten() {
            if entry["kind"] == "turn" {
                revs.push(entry["rev"].as_i64().unwrap());
                states.push(entry["state"].clone());
            }
        }
    }
    assert!(revs.is_sorted(), "{revs:?}");
    assert!(states.contains(&json!("running")), "{states:?}");
    assert_eq!(last, json!({ "memberId": null, "line": "Go" }));
}
