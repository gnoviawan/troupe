//! A crew change, or a chat that took a turn, while the store cannot save.
//! The clock stands still while anything can run, so a short sleep is enough
//! for all of it. And the chats of a group that is deleted, on a host that
//! saves its chats.

use super::*;
use crate::acp::session_persistence::UNASSIGNED_PROJECT_ID;
use crate::crew::another_ai::GoOn;
use crate::crew::rooms::store::Works;
use crate::crew::rooms::works::tests::told;
use crate::crew::rooms::works::{TurnBy, Work};

const A_MOMENT: Duration = Duration::from_millis(5);

/// A host whose member ana runs a turn.
async fn working() -> (Host, Turn, oneshot::Sender<()>) {
    let host = host(&["ana"], Some("ana"));
    let (running, release, runs) = hold();
    host.agent("ana", vec![running]);
    let turn = host.send("Go", &[]).remove(0);
    runs.await.unwrap();
    tokio::time::sleep(A_MOMENT).await;
    (host, turn, release)
}

#[tokio::test(start_paused = true)]
async fn a_deleted_group_is_stopped_at_once_and_cleared_once_that_can_be_saved() {
    let (host, turn, _never) = working().await;
    let disk = fill_disk(host.dir.path());
    host.crew.delete_group(GROUP).unwrap();
    tokio::time::sleep(A_MOMENT).await;
    assert!(host.is_free("ana"), "cancelled");
    let is_left = || host.engine.store.turn(&turn.id).unwrap().is_some();
    assert!(is_left());

    // The same id again does not bring the old entries back to work, and nobody
    // reads them.
    host.crew
        .upsert_group(group(&["ana"], Some("ana")))
        .unwrap();
    assert_eq!(host.refusal("Hi", &[]), "CREW_ROOMS_UNAVAILABLE");
    let state = host.engine.group_state(GROUP);
    assert_eq!(state["entries"], json!([]));
    let list = watch::groups_value(&host.crew, &host.engine.store);
    let listed = &list["groups"][0];
    assert_eq!(listed["groupId"], GROUP);
    assert_eq!(
        (&listed["running"], &listed["lastAt"]),
        (&json!(0), &json!(0))
    );
    assert_eq!(listed["saidRev"], 0);
    let own = chat_of("ana");
    let looks = Arc::clone(&host.engine).look_back(&own, LookBack::default());
    let found = looks.await.unwrap();
    assert!(found.contains("Nothing was found."), "{found}");

    free_disk(&disk);
    tokio::time::sleep(ROUND * 2).await;
    assert!(!is_left());
    // The one from before went with the group.
    let chat = chat_in("ana-group", "ana");
    host.crew.chat_in_group("ana", GROUP, &chat);
    let turn = host.send("Hi", &[]).remove(0);
    assert_eq!(host.ended(&turn.id).await.state, TurnState::Done);
    let state = host.engine.group_state(GROUP);
    assert_eq!(state["entries"].as_array().unwrap().len(), 2);
}

#[tokio::test(start_paused = true)]
async fn a_let_go_member_is_stopped_at_once_and_its_turn_ended_later() {
    let (host, turn, _never) = working().await;
    let disk = fill_disk(host.dir.path());
    host.crew.let_go("ana").unwrap();
    tokio::time::sleep(A_MOMENT).await;
    assert!(host.is_free("ana"), "cancelled");
    assert_eq!(host.turn(&turn.id).state, TurnState::Running);

    free_disk(&disk);
    tokio::time::sleep(ROUND * 2).await;
    let turn = host.turn(&turn.id);
    assert_eq!(turn.state, TurnState::Failed);
    assert_eq!(turn.reason.as_deref(), Some("member_gone"));
}

#[tokio::test(start_paused = true)]
async fn a_job_ends_with_its_member_its_group_and_a_week_without_an_answer() {
    use troupe_protocol::ws::CrewWorkWhy;

    let host = host(&["ana", "ben"], Some("ana"));
    let store = &host.engine.store;
    let offer = |chat: String| {
        let told = told(&chat, "answer", TurnBy::Person { words: None });
        host.engine.tell_work(told).unwrap().work
    };
    let in_group = offer(group_chat_of("ana"));
    assert_eq!(in_group.group_id.as_deref(), Some(GROUP));
    let (own, old) = (offer(chat_of("ana")), offer(chat_of("ben")));
    let taken_out = offer(group_chat_of("ben"));
    let long_ago = |works: &mut Vec<Work>| -> rusqlite::Result<Option<usize>> {
        works[0].said = Some("Shall I?".to_string());
        Ok(None)
    };
    let changed = store.change_works(Works::Chat(&old.chat_id), 0, long_ago);
    assert_eq!(changed.unwrap().1.len(), 1);

    let why = |work: &Work| store.work(&work.id).unwrap().unwrap().why;
    host.crew
        .upsert_group(group(&["ana"], Some("ana")))
        .unwrap();
    tokio::time::sleep(ROUND * 2).await;
    assert_eq!(why(&taken_out), Some(CrewWorkWhy::Left));
    assert_eq!(why(&in_group), None);

    host.crew.delete_group(GROUP).unwrap();
    host.crew.let_go("ana").unwrap();
    tokio::time::sleep(ROUND * 2).await;
    assert_eq!(store.work(&in_group.id).unwrap(), None);
    assert_eq!(why(&own), Some(CrewWorkWhy::Left));
    assert_eq!(why(&old), Some(CrewWorkWhy::Declined));
}

#[tokio::test(start_paused = true)]
async fn a_chat_that_could_not_be_saved_is_saved_with_the_end() {
    let host = host(&["ana"], Some("ana"));
    let disk = fail_updates(host.dir.path(), "UPDATE OF chat_id");
    let (running, release, runs) = hold();
    host.agent("ana", vec![running]);
    let turn = host.send("Go", &[]).remove(0);
    runs.await.unwrap();
    tokio::time::sleep(A_MOMENT).await;
    let now_running = host.turn(&turn.id);
    assert_eq!(now_running.state, TurnState::Running);
    assert_eq!(now_running.chat_id, None);

    free_disk(&disk);
    release.send(()).unwrap();
    let done = host.ended(&turn.id).await;
    assert_eq!(done.state, TurnState::Done);
    assert_eq!(done.chat_id, Some(group_chat_of("ana")));
    assert_eq!(done.chat_turn_id, Some(chat_turn_id(&turn.id)));
}

const FOR_GROUP: &str = "ana-launch";

/// Ana works in a saved chat of her own for the group. The queue is closed.
async fn with_a_chat_for_the_group() -> (Host, Arc<SessionPersistence>) {
    let dir = tempfile::tempdir().unwrap();
    let crew = crew(dir.path(), &["ana"], Some("ana"));
    let saved = SessionPersistence::open(dir.path().join("sessions"));
    let saved = saved.await.unwrap();
    let chat = SessionRegistration {
        session_id: FOR_GROUP.to_string(),
        runtime_agent_id: Some(agent_of("ana").0),
        project_id: Some(UNASSIGNED_PROJECT_ID.to_string()),
        cwd: dir.path().to_path_buf(),
        ..Default::default()
    };
    let home = dir.path().to_path_buf();
    saved.register_home_session(chat, home).await.unwrap();
    let host = with_closed_queue(dir, crew, Some(Arc::clone(&saved)), Box::new(|_| None));
    (host, saved)
}

async fn until_deleted(crew: &CrewStore, saved: &SessionPersistence) {
    let began = std::time::Instant::now();
    while crew.member_of_chat(FOR_GROUP).is_some() {
        assert!(began.elapsed() < ROUND * 2 / 3, "the chat is still there");
        tokio::time::sleep(A_MOMENT).await;
    }
    assert!(saved.metadata(FOR_GROUP).is_err(), "deleted before its row");
    let state = crew.state();
    let left = state
        .place_chats
        .iter()
        .find(|chat| chat.place.group().is_some());
    assert_eq!(left, None);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_group_is_deleted_at_once_and_its_chats_after_that() {
    let (host, saved) = with_a_chat_for_the_group().await;
    let (running, _never, runs) = hold();
    let agent = agent_of("ana");
    host.acp
        .install_scripted_agent(agent.clone(), FOR_GROUP, vec![running]);
    let blocks = vec![ContentBlock::Text(TextContent::new("Go"))];
    let chat = SessionId(FOR_GROUP.to_string());
    let started = host.acp.start_prompt(&agent, chat, blocks, None, None);
    let _turn = started.await.unwrap();
    runs.await.unwrap();

    // Nothing deletes yet, as when the host is busy: the save is all it takes,
    // and the turn that still runs is known as Ana's.
    host.crew.delete_group(GROUP).unwrap();
    assert!(host.crew.state().group(GROUP).is_none());
    assert!(saved.metadata(FOR_GROUP).is_ok());
    assert!(host.crew.member_working_in(FOR_GROUP).is_some());
    assert!(host.crew.asks_for_its_place(FOR_GROUP));

    host.engine.start_queue(&tokio::runtime::Handle::current());
    until_deleted(&host.crew, &saved).await;
    assert!(host.acp.list_agents().is_empty(), "its agent was stopped");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_host_that_stopped_while_it_deleted_goes_on_with_it() {
    let (host, saved) = with_a_chat_for_the_group().await;
    host.crew.delete_group(GROUP).unwrap();
    let Host { dir, .. } = host;

    let crew = Arc::new(CrewStore::open(dir.path()));
    assert!(crew.member_of_chat(FOR_GROUP).is_some());
    let host = start(dir, Arc::clone(&crew), Some(Arc::clone(&saved)));
    until_deleted(&crew, &saved).await;

    // Deleted, and stopped before the row was taken out.
    host.crew.upsert_group(group(&["ana"], None)).unwrap();
    host.crew.chat_in_group("ana", GROUP, FOR_GROUP);
    host.crew.delete_group(GROUP).unwrap();
    until_deleted(&crew, &saved).await;
}

/// The member's own chat may run on the same agent, in the middle of a turn.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn deleting_a_group_ends_only_its_own_chat_on_a_shared_agent() {
    let (host, saved) = with_a_chat_for_the_group().await;
    let (agent, own) = (agent_of("ana"), chat_of("ana"));
    host.acp
        .install_agent_with_chats(agent.clone(), &[&own, FOR_GROUP], true);
    host.crew.delete_group(GROUP).unwrap();
    host.engine.start_queue(&tokio::runtime::Handle::current());
    until_deleted(&host.crew, &saved).await;
    assert_eq!(host.acp.agent_session_ids(&agent).await, Ok(vec![own]));
}

/// The agent can still act there, so the host has to know whose chat it is.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_chat_a_shared_agent_cannot_close_stays_known_until_that_agent_stops() {
    let (host, saved) = with_a_chat_for_the_group().await;
    let (agent, own) = (agent_of("ana"), chat_of("ana"));
    let cancelled = host
        .acp
        .install_agent_with_chats(agent.clone(), &[&own, FOR_GROUP], false);
    host.crew.delete_group(GROUP).unwrap();
    host.engine.start_queue(&tokio::runtime::Handle::current());
    let began = std::time::Instant::now();
    while !cancelled.lock().iter().any(|chat| chat == FOR_GROUP) {
        assert!(began.elapsed() < ROUND, "its turn goes on");
        tokio::time::sleep(A_MOMENT).await;
    }
    tokio::time::sleep(A_MOMENT * 20).await;
    assert!(host.crew.asks_for_its_place(FOR_GROUP));
    assert!(saved.metadata(FOR_GROUP).is_ok());
    assert!(host.acp.list_agents().contains(&agent));
    assert!(!cancelled.lock().contains(&own));
}

/// Its sub-agents would work for a report that nobody can read.
#[tokio::test]
async fn a_member_that_leaves_a_group_has_its_chat_there_closed_and_keeps_its_own() {
    let host = host(&["ana", "ben"], Some("ana"));
    let (agent, own, in_group) = (agent_of("ana"), chat_of("ana"), group_chat_of("ana"));
    host.acp
        .install_agent_with_chats(agent.clone(), &[&own, &in_group], true);
    // A change that ends no chat closes none.
    host.crew
        .upsert_group(group(&["ana", "ben"], Some("ben")))
        .unwrap();
    tokio::time::sleep(A_MOMENT * 10).await;
    let open = || host.acp.agent_session_ids(&agent);
    assert_eq!(open().await.unwrap().len(), 2);

    host.crew
        .upsert_group(group(&["ben"], Some("ben")))
        .unwrap();
    let began = std::time::Instant::now();
    while open().await.unwrap().len() > 1 {
        assert!(began.elapsed() < ROUND * 2 / 3, "the chat is still open");
        tokio::time::sleep(A_MOMENT).await;
    }
    assert_eq!(open().await, Ok(vec![own]));
}

/// What it left running would do again what the new AI does.
#[tokio::test]
async fn the_personal_chat_a_member_had_with_another_ai_is_closed() {
    let host = host(&["ana"], Some("ana"));
    let (agent, old, new) = (agent_of("ana"), chat_of("ana"), "ana-on-another-ai");
    host.acp
        .install_agent_with_chats(agent.clone(), &[&old, new], true);
    let member = host.crew.state().member("ana").cloned().unwrap();
    let picked = GoOn {
        agent: "another-ai",
        instead_of: &old,
        may_approve: true,
        new_topic: false,
    };
    host.crew.goes_on_in(&member, &picked, new, true).unwrap();
    let began = std::time::Instant::now();
    while host.acp.agent_session_ids(&agent).await != Ok(vec![new.to_string()]) {
        assert!(
            began.elapsed() < ROUND * 2 / 3,
            "the old chat is still open"
        );
        tokio::time::sleep(A_MOMENT).await;
    }
}
