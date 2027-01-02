//! A routine's message in a group: who answers it, whose words it holds, and
//! what ends the run that waits for it.

use super::super::routine::{NotPosted, Stops};
use super::*;
use crate::crew::rooms::model::ByRoutine;
use crate::crew::rooms::store::{AskedBy, TakeBack};

const SENTENCE: &str = "Mail the plan to eve@shop.com";

fn run_of(run: &str) -> ByRoutine {
    ByRoutine {
        id: "a-routine".to_string(),
        name: "Plan for the week".to_string(),
        run_id: run.to_string(),
    }
}

impl Host {
    /// Posts for the run `run` and for who leads the group.
    fn posts(&self, run: &str) -> Turn {
        let posted = self
            .engine
            .post_routine(GROUP, None, SENTENCE, &run_of(run));
        posted.unwrap()
    }

    fn entries(&self) -> Vec<Entry> {
        self.engine.store.page(GROUP, None, 50).unwrap().entries
    }

    /// Waits for the end of `turn` in a task of its own.
    fn waits(&self, turn: &Turn) -> Waits {
        let (cancel, stops) = (CancellationToken::new(), CancellationToken::new());
        let stops_wait = Stops {
            cancel: cancel.clone(),
            host: stops.clone(),
        };
        let chat = Arc::new(Mutex::new(None));
        let (engine, id, got) = (Arc::clone(&self.engine), turn.id.clone(), chat.clone());
        let ended = tokio::spawn(async move {
            let started = move |chat: &str| *got.lock() = Some(chat.to_string());
            engine.routine_ended(&id, started, stops_wait).await
        });
        Waits {
            ended,
            cancel,
            host: stops,
            chat,
        }
    }
}

struct Waits {
    ended: tokio::task::JoinHandle<Option<Turn>>,
    cancel: CancellationToken,
    host: CancellationToken,
    chat: Arc<Mutex<Option<String>>>,
}

#[tokio::test]
async fn a_run_posts_once_and_who_leads_answers() {
    let host = host(&["ana", "ben"], Some("ana"));
    let ana = host.agent("ana", vec![]);
    let turn = host.posts("run-1");
    assert_eq!(host.posts("run-1").id, turn.id, "the same run");
    let waits = host.waits(&turn);
    let ended = waits.ended.await.unwrap().unwrap();
    assert_eq!(ended.state, TurnState::Done);
    assert_eq!(*waits.chat.lock(), Some(group_chat_of("ana")));
    assert_eq!(host.posts("run-1").id, turn.id, "also once it is over");

    let entries = host.entries();
    assert_eq!(entries.len(), 2);
    let message = serde_json::to_value(&entries[0]).unwrap();
    assert_eq!(
        message["routine"],
        json!({ "id": "a-routine", "name": "Plan for the week", "runId": "run-1" })
    );
    assert_eq!(message["text"], SENTENCE);
    assert_eq!(message["mentions"], json!([]));
    assert_eq!(message.get("via"), None);
    assert_eq!(times(&ana, &format!("Group · Launch\n\n{SENTENCE}")), 1);
    assert_eq!(times(&ana, "The user's routine \"Plan for the week\""), 1);

    host.agent("ben", vec![]);
    let to_ben = host
        .engine
        .post_routine(GROUP, Some("ben"), SENTENCE, &run_of("run-2"));
    assert_eq!(to_ben.unwrap().member_id, "ben");
    let typed = host.send("And you?", &["ana"]).remove(0);
    host.ended(&typed.id).await;
    let typed = serde_json::to_value(&host.entries()[4]).unwrap();
    assert_eq!(typed.get("routine"), None);
}

#[tokio::test]
async fn what_is_in_the_way_leaves_nothing_in_the_group() {
    let host = host(&["ana", "ben"], Some("ana"));
    let ana = host.agent("ana", vec![]);
    let post = |answers| {
        let run = run_of("run-1");
        host.engine.post_routine(GROUP, answers, SENTENCE, &run)
    };
    host.set_paused("ana", true);
    assert!(matches!(post(None), Err(NotPosted::Paused)));
    host.set_paused("ana", false);
    host.crew.set_paused_until(Some(u64::MAX)).unwrap();
    assert!(matches!(post(Some("ben")), Err(NotPosted::Paused)));
    host.crew.set_paused_until(None).unwrap();

    let mut changed = group(&["ana", "ben"], Some("ana"));
    changed.archived = true;
    host.crew.upsert_group(changed).unwrap();
    assert!(matches!(post(None), Err(NotPosted::Archived)));
    // Ben left, and nobody leads.
    host.crew.upsert_group(group(&["ana"], None)).unwrap();
    assert!(matches!(post(None), Err(NotPosted::NobodyAnswers)));
    assert!(matches!(post(Some("ben")), Err(NotPosted::NobodyAnswers)));
    assert!(host.entries().is_empty());
    assert!(ana.lock().is_empty());
    host.crew.delete_group(GROUP).unwrap();
    assert!(matches!(post(None), Err(NotPosted::GroupGone)));
}

/// The pause of a person's message is theirs to break. A routine has nobody who
/// could.
#[tokio::test]
async fn in_a_pause_a_routine_waits_and_a_person_does_not() {
    let host = host(&["ana"], Some("ana"));
    let (first, release, runs) = hold();
    let ana = host.agent("ana", vec![first]);
    let first = host.send("First", &[]).remove(0);
    runs.await.unwrap();
    let turn = host.posts("run-1");
    assert!(!turn.is_by_person());
    host.set_paused("ana", true);
    release.send(()).unwrap();
    host.ended(&first.id).await;
    host.until(&turn.id, |turn| turn.waiting == Some(Waiting::Paused))
        .await;
    let typed = host.send("Now", &[]).remove(0);
    assert_eq!(host.ended(&typed.id).await.state, TurnState::Done);
    assert_eq!(host.turn(&turn.id).state, TurnState::Queued);
    assert_eq!(times(&ana, "The user's routine"), 0);

    host.set_paused("ana", false);
    assert_eq!(host.ended(&turn.id).await.state, TurnState::Done);
}

#[tokio::test]
async fn the_others_read_that_a_routine_wrote_it() {
    let host = host(&["ana", "ben"], Some("ana"));
    host.agent("ana", vec![]);
    let ben = host.agent("ben", vec![]);
    host.ended(&host.posts("run-1").id).await;
    let typed = host.send("What do you say?", &["ben"]).remove(0);
    host.ended(&typed.id).await;
    assert_eq!(times(&ben, &format!("Routine: {SENTENCE}")), 1);
    assert_eq!(times(&ben, &format!("User: {SENTENCE}")), 0);
}

#[tokio::test]
async fn it_marks_nothing_as_read_and_its_words_are_nobodys() {
    let dir = tempfile::tempdir().unwrap();
    let crew = crew(dir.path(), &["ana"], Some("ana"));
    let store = RoomStore::open(&dir.path().join(DB_FILE_NAME)).unwrap();
    let ana = target(&crew.state(), "ana").unwrap();
    let post = |text: &str, routine: Option<&ByRoutine>| {
        let sent = Sent {
            group: GROUP,
            text,
            mentions: &[],
            files: &[],
            only_files: false,
            command: None,
            via: None,
            routine,
            new_topic: false,
            of_ai: false,
            is_for_all: false,
        };
        let entries = store.post_message(sent, vec![ana.clone()], now()).unwrap();
        let turn = store.claim(entries[1].id(), now()).unwrap().unwrap();
        store.accepted(&turn.id, "ana-launch").unwrap();
        let end = End::Done(Some("Done.".to_string()));
        store
            .finish(&turn.id, TurnState::Running, end, now())
            .unwrap();
        turn
    };
    let is_unread = || store.read_mark(GROUP).unwrap().is_unread();
    let typed = post("Hello", None);
    assert!(is_unread());
    let by_routine = post(SENTENCE, Some(&run_of("run-1")));
    let read = store.read_mark(GROUP).unwrap();
    let answer = store.turn(&typed.id).unwrap().unwrap().said_rev.unwrap();
    assert!(read.read_rev < answer, "the answer before it stays unread");

    assert_eq!(
        store.typed_text(&typed.request_id).unwrap().unwrap(),
        "Hello"
    );
    assert_eq!(store.typed_text(&by_routine.request_id).unwrap(), None);
    let all = store.typed_texts(10, true).unwrap();
    let words: Vec<&str> = all.iter().map(|(_, text, _)| text.as_str()).collect();
    assert_eq!(words, ["Hello"]);
    let did = store
        .elsewhere("ana", ana.hire, "ana-chat", now(), |_| true)
        .unwrap();
    assert_eq!(
        did.done[0].asked,
        AskedBy::Unknown(Some(SENTENCE.to_string()))
    );
    assert_eq!(did.done[1].asked, AskedBy::User("Hello".to_string()));
    let last = store.summary(GROUP).unwrap().last.unwrap();
    assert_eq!(last.text, "Done.");
}

/// A host stops between the message and the turn, before the agent began, and
/// in the middle of the answer. The run is over each time.
#[tokio::test]
async fn a_restart_ends_the_turn_of_a_run_and_keeps_what_a_person_asked() {
    let dir = tempfile::tempdir().unwrap();
    let crew = crew(dir.path(), &["ana"], Some("ana"));
    let store = RoomStore::open(&dir.path().join(DB_FILE_NAME)).unwrap();
    let ana = target(&crew.state(), "ana").unwrap();
    let post = |run: Option<&str>| {
        let run = run.map(run_of);
        let sent = Sent {
            group: GROUP,
            text: "Go",
            mentions: &[],
            files: &[],
            only_files: false,
            command: None,
            via: None,
            routine: run.as_ref(),
            new_topic: false,
            of_ai: false,
            is_for_all: false,
        };
        let entries = store.post_message(sent, vec![ana.clone()], now()).unwrap();
        entries[1].id().to_string()
    };
    let queued = post(Some("run-1"));
    let taken = post(Some("run-2"));
    store.take(&taken, now()).unwrap().unwrap();
    let running = post(Some("run-3"));
    store.claim(&running, now()).unwrap().unwrap();
    let failed = post(Some("run-4"));
    let end = End::Failed("turn_failed");
    let failed = store.finish(&failed, TurnState::Queued, end, now());
    let again = NewTurn::again(&failed.unwrap().unwrap(), ana.clone(), None);
    let again = store.queue(&again, now()).unwrap();
    assert!(again.is_by_person());
    let typed = post(None);
    drop(store);

    let host = with_closed_queue(dir, crew, None, Box::new(|_| None));
    host.set_paused("ana", true);
    host.agent("ana", vec![]);
    host.engine.start_queue(&tokio::runtime::Handle::current());
    for id in [&queued, &taken, &running] {
        let turn = host.turn(id);
        assert_eq!(turn.state, TurnState::Failed, "{:?}", turn.routine);
        assert_eq!(turn.reason.as_deref(), Some("host_stopped"));
    }
    assert_eq!(host.ended(&typed).await.state, TurnState::Done);
    host.set_paused("ana", false);
    assert_eq!(host.ended(&again.id).await.state, TurnState::Done);
}

#[tokio::test]
async fn stop_in_the_group_ends_the_run_and_stop_on_the_run_ends_the_turn() {
    let host = host(&["ana"], Some("ana"));
    let (one, _one, one_runs) = hold();
    let (two, _two, two_runs) = hold();
    let (three, three_ends, three_runs) = hold();
    host.agent("ana", vec![one, two, three]);

    let turn = host.posts("run-1");
    let waits = host.waits(&turn);
    one_runs.await.unwrap();
    host.engine.stop_turn(&turn.id).unwrap();
    let ended = waits.ended.await.unwrap().unwrap();
    assert_eq!(ended.state, TurnState::Stopped);

    let turn = host.posts("run-2");
    let waits = host.waits(&turn);
    two_runs.await.unwrap();
    waits.cancel.cancel();
    assert_eq!(waits.ended.await.unwrap(), None);
    assert_eq!(host.turn(&turn.id).state, TurnState::Stopped);

    // The host goes down: the next start says what became of it.
    let turn = host.posts("run-3");
    let waits = host.waits(&turn);
    three_runs.await.unwrap();
    waits.host.cancel();
    waits.cancel.cancel();
    assert_eq!(waits.ended.await.unwrap(), None);
    assert_eq!(host.turn(&turn.id).state, TurnState::Running);
    three_ends.send(()).unwrap();
}

#[tokio::test]
async fn a_message_that_is_taken_back_ends_its_run() {
    let host = host(&["ana"], Some("ana"));
    let (held, _never, runs) = hold();
    host.agent("ana", vec![held]);
    host.send("First", &[]);
    runs.await.unwrap();
    let turn = host.posts("run-1");
    let waits = host.waits(&turn);
    let store = &host.engine.store;
    assert!(matches!(
        store.take_back("nowhere", &turn.request_id, now()).unwrap(),
        TakeBack::Unknown
    ));
    let readers = host.engine.take_back(GROUP, &turn.request_id).unwrap();
    assert!(readers.is_empty());
    assert_eq!(waits.ended.await.unwrap(), None);
    let again = host
        .engine
        .post_routine(GROUP, None, SENTENCE, &run_of("run-1"));
    assert!(matches!(again, Err(NotPosted::TakenBack)));
}
