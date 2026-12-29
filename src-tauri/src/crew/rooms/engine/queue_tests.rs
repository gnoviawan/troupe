//! When the host may start on the queue.

use super::*;
use crate::automation::service::{self, AutomationService};
use crate::automation::test_support::{self, no_history, test_engine_with_chats};
use crate::crew::rooms::{start_queue, test_install};

/// A crew with ana and what a host that is gone left queued for her.
fn left_queued() -> (tempfile::TempDir, Arc<CrewStore>, String) {
    let dir = tempfile::tempdir().unwrap();
    let crew = crew(dir.path(), &["ana"], Some("ana"));
    let ana = target(&crew.state(), "ana").unwrap();
    let store = RoomStore::open(&dir.path().join(DB_FILE_NAME)).unwrap();
    let entries = store.post(GROUP, "Still waiting", &[], vec![ana], None, now());
    let id = entries.unwrap()[1].id().to_string();
    (dir, crew, id)
}

/// The hosts start the queue once a member's apps can be read.
#[tokio::test]
async fn queued_work_waits_until_the_host_starts_the_queue() {
    let (dir, crew, id) = left_queued();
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
    let host = with_closed_queue(dir, crew, Some(persistence), Box::new(|_| None));
    let ana = host.agent("ana", vec![]);
    let _installed = test_install::install(Arc::clone(&host.engine));

    host.engine.wake();
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(host.turn(&id).state, TurnState::Queued);
    assert!(ana.lock().is_empty());
    assert_eq!(host.refusal("Hi", &[]), "CREW_ROOMS_UNAVAILABLE");

    start_queue(None, &tokio::runtime::Handle::current());
    assert_eq!(host.ended(&id).await.state, TurnState::Done);
    assert_eq!(times(&ana, "Still waiting"), 1);
}

/// The service comes in with the start of the queue, and the agent is asked
/// for as the member's chat opens, which is when its apps are read. There is
/// none here, so none is launched.
#[tokio::test]
async fn a_member_chat_opens_with_the_automation_service_installed() {
    let _automations = test_support::test_install::Installed;
    let (dir, crew, id) = left_queued();
    let persistence = SessionPersistence::open(dir.path().join("sessions"))
        .await
        .unwrap();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let opened = Arc::clone(&seen);
    let resolve: OwnedResolver = Box::new(move |_| {
        opened.lock().push(service::installed().is_some());
        None
    });
    let host = with_closed_queue(dir, crew, Some(persistence), resolve);
    let _installed = test_install::install(Arc::clone(&host.engine));
    assert!(service::installed().is_none());

    let automations = AutomationService::new(test_engine_with_chats(None).engine, no_history());
    start_queue(
        Some(Arc::new(automations)),
        &tokio::runtime::Handle::current(),
    );
    assert_eq!(host.ended(&id).await.state, TurnState::Failed);
    assert_eq!(*seen.lock(), [true]);
}

#[tokio::test(start_paused = true)]
async fn without_chat_history_nothing_starts_and_queued_work_is_kept() {
    let (dir, crew, id) = left_queued();
    let host = with_closed_queue(dir, crew, None, Box::new(|_| None));
    let ana = host.agent("ana", vec![]);
    let _installed = test_install::install(Arc::clone(&host.engine));

    start_queue(None, &tokio::runtime::Handle::current());
    tokio::time::sleep(ROUND * 2).await;
    assert_eq!(host.turn(&id).state, TurnState::Queued);
    assert!(ana.lock().is_empty());
    assert_eq!(host.refusal("Hi", &[]), "CREW_ROOMS_UNAVAILABLE");
}

/// The queue was read before the crew change and the turn is taken after it.
#[tokio::test]
async fn a_member_who_just_left_the_group_does_not_get_the_turn() {
    let (dir, crew, id) = left_queued();
    let host = with_closed_queue(dir, crew, None, Box::new(|_| None));
    let ana = host.agent("ana", vec![]);
    let before = host.crew.state();
    host.crew.upsert_group(group(&[], None)).unwrap();

    let queued = host.turn(&id);
    assert_eq!(host.engine.step(&before, &queued).unwrap(), None);
    assert_eq!(host.turn(&id).state, TurnState::Queued);

    host.engine.start_queue(&tokio::runtime::Handle::current());
    let turn = host.ended(&id).await;
    assert_eq!(turn.reason.as_deref(), Some("not_in_group"));
    assert!(ana.lock().is_empty());
}

/// Every agent the host may have open is at work, here Ben's.
#[tokio::test]
async fn a_turn_says_that_it_waits_for_a_free_place_and_not_for_its_member() {
    let dir = tempfile::tempdir().unwrap();
    let mut crew = CrewStore::open(dir.path());
    crew.open_agents.limit = 1;
    hire(&crew, &["ana", "ben"], Some("ana"));
    let host = start(dir, Arc::new(crew), None);
    let (running, _never, runs) = hold();
    host.acp
        .install_scripted_agent(agent_of("ben"), &group_chat_of("ben"), vec![running]);
    host.send("Go", &["ben"]);
    runs.await.unwrap();

    let turn = host.send("And you", &["ana"]).remove(0);
    let waits = host
        .until(&turn.id, |turn| turn.waits_for == Some(WaitsFor::Host))
        .await;
    // What a client from before knows is still there.
    assert_eq!(waits.waiting, Some(Waiting::Busy));

    let db = rusqlite::Connection::open(host.dir.path().join(DB_FILE_NAME)).unwrap();
    db.execute(
        "UPDATE entry SET created_at = created_at - ?1 WHERE id = ?2",
        rusqlite::params![MAX_WAIT_MS + 1000, turn.id],
    )
    .unwrap();
    host.engine.wake();
    let turn = host.ended(&turn.id).await;
    assert_eq!(turn.reason.as_deref(), Some("no_free_place"));
}
