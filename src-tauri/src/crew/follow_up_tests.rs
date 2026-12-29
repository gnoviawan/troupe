#![allow(clippy::unwrap_used, clippy::expect_used)]
//! An edited message waits in the ledger until its chat took it, its time is
//! over or the chat is deleted: across a host restart, an agent that stops
//! and a chat that stays busy.
use std::collections::HashSet;
use std::path::Path;

use serde_json::{json, Value};
use tokio::sync::oneshot;
use tokio_util::sync::CancellationToken;

use super::*;
use crate::acp::manager::FakeTurn;
use crate::acp::{AgentId, SessionPersistence, SessionRegistration};
use crate::crew::requests::RequestState;
use crate::crew::{post, test_member, MemberId};
use crate::web::sink::EventSink;

pub(in crate::crew) const TEXT: &str = "Hello Mia, the invoice is attached.";
const FILE: &str = "crew-requests.json";

/// Accept `text` as the edit of the request `id`, without sending it.
pub(in crate::crew) fn answer_with_an_edit(store: &CrewStore, id: &str, chat: &str, text: &str) {
    store
        .requests
        .insert(ApprovalRequest {
            request_id: id.into(),
            agent_id: "agent-gone".into(),
            session_id: chat.into(),
            turn_id: None,
            member_id: Some("ana".into()),
            created_at: now_ms(),
            tool_call_id: "call".into(),
            kind: Some("other".into()),
            title: "Send mail".into(),
            tool_name: None,
            mcp_server: None,
            options: vec![json!({"kind":"reject_once", "optionId":"no"})],
            preview: String::new(),
            draft: None,
            always_asks: None,
            rule_id: None,
            beyond_offer: false,
            found: Default::default(),
            unseen: None,
            state: RequestState::Pending,
            answer: None,
            resolved_at: None,
        })
        .unwrap();
    store
        .requests
        .answer(id, Some("no".into()), None, Some(text))
        .unwrap();
    assert_eq!(follow_up_of(store, id), "queued");
    assert!(
        !store.requests.view().to_string().contains(text),
        "clients never see the kept text"
    );
}

/// A host that died right after `text` was accepted as the edit of `id`.
fn died_with_a_queued_edit(dir: &Path, id: &str, chat: &str, text: &str) {
    answer_with_an_edit(&CrewStore::open(dir), id, chat, text);
}

fn follow_up_of(store: &CrewStore, id: &str) -> String {
    let view = store.requests.view();
    let requests = view["requests"].as_array().unwrap();
    let request = requests.iter().find(|r| r["requestId"] == id).unwrap();
    request["answer"]["followUp"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// What became of the only edit in `store`.
pub(in crate::crew) fn follow_up(store: &CrewStore) -> String {
    let view = store.requests.view();
    let id = view["requests"][0]["requestId"].as_str().unwrap();
    follow_up_of(store, id)
}

/// A chat on a turn that lasts until the answered sender is dropped.
async fn busy_chat(
    agent: &AgentId,
    chat: &str,
) -> (Arc<AcpManager>, Arc<WsRelaySink>, oneshot::Sender<()>) {
    let relay = Arc::new(WsRelaySink::new());
    let acp = Arc::new(AcpManager::new(vec![relay.clone()]));
    let (end_turn, release) = oneshot::channel();
    let (entered, started) = oneshot::channel();
    acp.install_test_agent_with_turns(
        agent.clone(),
        HashSet::from([chat.to_string()]),
        vec![FakeTurn::Hold { release, entered }],
        false,
    );
    crate::acp::chat_turn::start_text_turn(
        &acp,
        &relay,
        agent,
        &SessionId(chat.into()),
        "Write to Mia.".into(),
        "test",
        "test",
    )
    .await
    .unwrap();
    started.await.unwrap();
    (acp, relay, end_turn)
}

/// Long enough for several tries of a queued edit.
async fn a_few_tries() {
    tokio::time::sleep(Duration::from_millis(900)).await;
}

/// The host's own folders, with a saved chat for each of `chats`.
async fn saved_chats(root: &Path, chats: &[&str]) -> Arc<SessionPersistence> {
    let persistence = SessionPersistence::open(root.join("sessions"))
        .await
        .unwrap();
    for chat in chats {
        let registration = SessionRegistration {
            session_id: (*chat).to_string(),
            project_id: Some("p-1".into()),
            cwd: root.to_path_buf(),
            ..Default::default()
        };
        persistence.register_session(registration).await.unwrap();
    }
    persistence
}

fn on_disk(dir: &Path) -> String {
    std::fs::read_to_string(dir.join(FILE)).unwrap()
}

/// Rewrite the ledger file as `change` leaves it.
fn rewrite(dir: &Path, change: impl FnOnce(&mut Value)) {
    let mut file: Value = serde_json::from_str(&on_disk(dir)).unwrap();
    change(&mut file);
    std::fs::write(dir.join(FILE), file.to_string()).unwrap();
}

/// The chats whose waiting turns were told to look again.
#[derive(Default)]
struct Freed(parking_lot::Mutex<Vec<String>>);

impl EventSink for Freed {
    fn emit(&self, _event: &crate::web::sink::AcpEvent) {}

    fn note_turn_claim_released(&self, session_id: &str) {
        self.0.lock().push(session_id.to_string());
    }
}

pub(in crate::crew) async fn until_delivered(store: &CrewStore) {
    tokio::time::timeout(Duration::from_secs(30), async {
        while follow_up(store) != "delivered" {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the edit is delivered");
}

#[tokio::test]
async fn an_edit_a_crash_left_queued_is_sent_once_when_its_chat_opens() {
    let dir = tempfile::tempdir().unwrap();
    died_with_a_queued_edit(dir.path(), "resumed-edit", "resumed-edit-chat", TEXT);
    let still_queued = on_disk(dir.path());
    assert!(still_queued.contains(TEXT));

    let relay = Arc::new(WsRelaySink::new());
    let acp = Arc::new(AcpManager::new(vec![relay.clone()]));
    let handle = tokio::runtime::Handle::current();
    let store = Arc::new(CrewStore::open(dir.path()));
    resume_queued(&acp, &relay, &store, &handle);
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(follow_up(&store), "queued", "the edit waits for its chat");
    assert!(acp.list_agents().is_empty(), "no chat is opened for it");

    let sent = acp.install_approval_test_agent(
        crate::acp::AgentId("resumed-agent".into()),
        "resumed-edit-chat",
    );
    until_delivered(&store).await;
    assert_eq!(sent.lock().len(), 1);
    assert_eq!(
        sent.lock()[0]["prompt"][0]["text"],
        format!("Use this version instead of what you drafted:\n\n{TEXT}")
    );
    assert!(
        !on_disk(dir.path()).contains(TEXT),
        "a delivered text leaves the disk"
    );

    // The host died after the chat took the edit and before the ledger said so.
    std::fs::write(dir.path().join(FILE), still_queued).unwrap();
    let store = Arc::new(CrewStore::open(dir.path()));
    resume_queued(&acp, &relay, &store, &handle);
    until_delivered(&store).await;
    assert_eq!(sent.lock().len(), 1, "the chat took this turn once");
}

#[test]
fn an_edit_without_a_kept_text_is_not_delivered_after_a_restart() {
    // A text that may hold a secret is never written.
    let secret = "-----BEGIN PRIVATE KEY----- abc";
    let dir = tempfile::tempdir().unwrap();
    died_with_a_queued_edit(dir.path(), "secret-edit", "secret-edit-chat", secret);
    assert!(!on_disk(dir.path()).contains(secret));
    let store = CrewStore::open(dir.path());
    assert_eq!(follow_up(&store), "not_delivered");
    assert!(
        on_disk(dir.path()).contains("not_delivered"),
        "the outcome is saved"
    );

    // An older host kept no text at all.
    let dir = tempfile::tempdir().unwrap();
    died_with_a_queued_edit(dir.path(), "old-edit", "old-edit-chat", TEXT);
    rewrite(dir.path(), |file| {
        file.as_object_mut().unwrap().remove("edits").unwrap();
    });
    assert_eq!(follow_up(&CrewStore::open(dir.path())), "not_delivered");
}

#[test]
fn an_edit_older_than_a_day_is_given_up_and_its_text_dropped() {
    let dir = tempfile::tempdir().unwrap();
    died_with_a_queued_edit(dir.path(), "stale-edit", "stale-edit-chat", TEXT);
    let day_ago = now_ms() - 24 * 60 * 60 * 1000 - 1;
    rewrite(dir.path(), |file| {
        file["requests"][0]["answer"]["at"] = day_ago.into()
    });
    let store = CrewStore::open(dir.path());
    assert_eq!(follow_up(&store), "not_delivered");
    assert!(!on_disk(dir.path()).contains(TEXT));
}

#[tokio::test]
async fn a_text_whose_chat_never_opens_is_given_up_at_its_deadline() {
    let dir = tempfile::tempdir().unwrap();
    died_with_a_queued_edit(dir.path(), "closed-edit", "closed-edit-chat", TEXT);
    let almost = now_ms() - 24 * 60 * 60 * 1000 + 1_500;
    rewrite(dir.path(), |file| {
        file["requests"][0]["answer"]["at"] = almost.into()
    });
    let store = Arc::new(CrewStore::open(dir.path()));
    assert_eq!(follow_up(&store), "queued");
    let relay = Arc::new(WsRelaySink::new());
    let freed = Arc::new(Freed::default());
    let acp = Arc::new(AcpManager::new(vec![relay.clone(), freed.clone()]));
    resume_queued(&acp, &relay, &store, &tokio::runtime::Handle::current());
    tokio::time::timeout(Duration::from_secs(10), async {
        while follow_up(&store) != "not_delivered" {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the edit is given up");
    assert!(!on_disk(dir.path()).contains(TEXT));
    // A group's turn that waited for the edit does not wait for its round.
    tokio::time::timeout(Duration::from_secs(10), async {
        while *freed.0.lock() != ["closed-edit-chat"] {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the crew's queue is told");
}

#[tokio::test]
async fn an_edit_whose_time_ended_while_the_host_slept_is_not_sent() {
    let dir = tempfile::tempdir().unwrap();
    let chat = "slept-chat";
    let relay = Arc::new(WsRelaySink::new());
    let acp = Arc::new(AcpManager::new(vec![relay.clone()]));
    let sent = acp.install_approval_test_agent(AgentId("slept-agent".into()), chat);
    let store = CrewStore::open(dir.path());
    answer_with_an_edit(&store, "slept-edit", chat, TEXT);
    let (mut entry, prompt) = store.requests.next_edit(chat).unwrap();
    entry.answer.as_mut().unwrap().at -= MAX_EDIT_AGE_MS;
    let outcome = deliver(&acp, &relay, &store, &entry, &prompt).await;
    assert_eq!(outcome, Some(FollowUp::NotDelivered));
    assert!(sent.lock().is_empty());
}

#[tokio::test]
async fn a_host_that_stops_leaves_the_edit_queued_for_the_next_one() {
    let dir = tempfile::tempdir().unwrap();
    let (chat, agent) = ("stopped-host-chat", AgentId("stopped-host-agent".into()));
    let (acp, relay, end_turn) = busy_chat(&agent, chat).await;
    let store = Arc::new(CrewStore::open(dir.path()));
    answer_with_an_edit(&store, "stopped-host-edit", chat, TEXT);
    queue_edit(&acp, &relay, &store, chat);
    a_few_tries().await;
    assert_eq!(follow_up(&store), "queued", "the chat is still busy");

    acp.kill_all_checked().await.unwrap();
    drop(end_turn);
    a_few_tries().await;
    assert_eq!(follow_up(&store), "queued");
    assert!(on_disk(dir.path()).contains(TEXT));

    let relay = Arc::new(WsRelaySink::new());
    let acp = Arc::new(AcpManager::new(vec![relay.clone()]));
    let store = Arc::new(CrewStore::open(dir.path()));
    resume_queued(&acp, &relay, &store, &Handle::current());
    let sent = acp.install_approval_test_agent(AgentId("next-host-agent".into()), chat);
    until_delivered(&store).await;
    assert_eq!(sent.lock().len(), 1);
    assert!(!on_disk(dir.path()).contains(TEXT));
}

#[tokio::test]
async fn an_edit_waits_for_the_agent_that_takes_over_its_chat() {
    let dir = tempfile::tempdir().unwrap();
    // One that crashed and one whose chat moved to another account look the
    // same here: the chat has no owner for a while, then a new one.
    let (chat, agent) = ("moved-chat", AgentId("moved-from-agent".into()));
    let (acp, relay, end_turn) = busy_chat(&agent, chat).await;
    let store = Arc::new(CrewStore::open(dir.path()));
    // A text that may hold a secret is sent as well, just never saved.
    let secret = "-----BEGIN PRIVATE KEY----- abc";
    answer_with_an_edit(&store, "moved-edit", chat, secret);
    queue_edit(&acp, &relay, &store, chat);
    acp.kill(&agent).await.unwrap();
    drop(end_turn);
    a_few_tries().await;
    assert_eq!(follow_up(&store), "queued");
    assert!(!on_disk(dir.path()).contains(secret));

    let sent = acp.install_approval_test_agent(AgentId("moved-to-agent".into()), chat);
    until_delivered(&store).await;
    assert_eq!(sent.lock()[0]["prompt"][0]["text"], edit_text(secret));
}

#[tokio::test]
async fn an_edit_waits_until_the_host_has_moved_its_chat() {
    let dir = tempfile::tempdir().unwrap();
    let chat = "moving-chat";
    let relay = Arc::new(WsRelaySink::new());
    let acp = Arc::new(AcpManager::new(vec![relay.clone()]));
    let store = Arc::new(CrewStore::open(dir.path()));
    // The new agent has the chat before the interrupted work goes on.
    let moving = acp.begin_host_move(&SessionId(chat.into())).await;
    let sent = acp.install_approval_test_agent(AgentId("new-account-agent".into()), chat);
    answer_with_an_edit(&store, "moving-edit", chat, TEXT);
    queue_edit(&acp, &relay, &store, chat);
    a_few_tries().await;
    assert_eq!(follow_up(&store), "queued");
    assert!(sent.lock().is_empty());

    drop(moving);
    until_delivered(&store).await;
    assert_eq!(sent.lock().len(), 1);
}

#[tokio::test]
async fn the_edits_of_a_chat_are_sent_in_the_order_they_were_answered() {
    let dir = tempfile::tempdir().unwrap();
    let chat = "ordered-chat";
    let relay = Arc::new(WsRelaySink::new());
    let acp = Arc::new(AcpManager::new(vec![relay.clone()]));
    let store = Arc::new(CrewStore::open(dir.path()));
    let edits = ["ordered-1", "ordered-2", "ordered-3"];
    for id in edits {
        answer_with_an_edit(&store, id, chat, &format!("text of {id}"));
        queue_edit(&acp, &relay, &store, chat);
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    let sent = acp.install_approval_test_agent(AgentId("ordered-agent".into()), chat);
    tokio::time::timeout(Duration::from_secs(20), async {
        while edits
            .iter()
            .any(|id| follow_up_of(&store, id) != "delivered")
        {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("every edit is delivered");
    let texts: Vec<Value> = sent
        .lock()
        .iter()
        .map(|prompt| prompt["prompt"][0]["text"].clone())
        .collect();
    let expected = edits.map(|id| edit_text(&format!("text of {id}")));
    assert_eq!(texts, expected);
}

/// The crew's queue is woken when a chat gets free, before the edit's next try.
#[tokio::test]
async fn a_turn_the_crew_starts_waits_for_the_edit_of_its_chat() {
    let dir = tempfile::tempdir().unwrap();
    let chat = "edit-first-chat";
    let relay = Arc::new(WsRelaySink::new());
    let acp = Arc::new(AcpManager::new(vec![relay.clone()]));
    let store = Arc::new(CrewStore::open(dir.path()));
    let ana = MemberId::parse("ana").unwrap();
    let view = store.upsert_member(test_member("ana"), None).unwrap();
    let hire = view.state.member("ana").unwrap().created_at;
    store.set_member_chat(&ana, hire, Some(chat)).unwrap();
    answer_with_an_edit(&store, "edit-first", chat, TEXT);
    queue_edit(&acp, &relay, &store, chat);
    // The first try finds no agent; the next one comes 250 ms later.
    tokio::time::sleep(Duration::from_millis(50)).await;
    let sent = acp.install_approval_test_agent(AgentId("edit-first-agent".into()), chat);

    let cancel = CancellationToken::new();
    let group_turn = |max_wait| post::Turn {
        content: "Group turn".into(),
        pictures: Vec::new(),
        record: "Group turn".into(),
        turn_id: "group-turn-1".into(),
        origin: TurnOrigin::User,
        sent_for: None,
        said: None,
        max_wait,
        still_wanted: None,
        from_phone: None,
        on_taken: None,
    };
    let once = group_turn(Duration::ZERO);
    let tried = post::start(&acp, &relay, &store, &ana, &|_| None, once, &cancel).await;
    assert_eq!(tried.err(), Some(post::StartError::Busy));
    let patient = group_turn(Duration::from_secs(10));
    let started = post::start(&acp, &relay, &store, &ana, &|_| None, patient, &cancel).await;
    let running = started.ok().and_then(|started| started.running);
    complete_prompt_turn(&acp, running.expect("the turn starts after the edit"))
        .await
        .unwrap();

    assert_eq!(follow_up(&store), "delivered");
    let sent = sent.lock();
    assert_eq!(sent.len(), 2);
    assert_eq!(sent[0]["prompt"][0]["text"], edit_text(TEXT));
    assert!(sent[1].to_string().contains("Group turn"));
}

#[test]
fn an_edit_its_chat_refused_holds_up_no_other_turn() {
    let dir = tempfile::tempdir().unwrap();
    let store = CrewStore::open(dir.path());
    let chat = "refusing-chat";
    assert!(!store.requests.edit_goes_first(chat));
    answer_with_an_edit(&store, "refused-edit", chat, TEXT);
    assert!(store.requests.claim_edits(chat) && !store.requests.claim_edits(chat));
    assert!(store.requests.edit_goes_first(chat));
    store.requests.edit_refused(chat);
    assert!(!store.requests.edit_goes_first(chat));

    let (entry, _) = store.requests.next_edit(chat).unwrap();
    store.requests.set_follow_up(&entry, FollowUp::NotDelivered);
    assert!(store.requests.next_edit(chat).is_none());
    assert!(store.requests.claim_edits(chat), "the claim is free again");
}

#[tokio::test]
async fn deleting_a_chat_drops_its_queued_edit() {
    let root = tempfile::tempdir().unwrap();
    let chat = "deleted-edit-chat";
    let persistence = saved_chats(root.path(), &[chat]).await;
    let acp = AcpManager::with_persistence(vec![], persistence.clone());
    let store = crate::crew::installed_for_test();
    answer_with_an_edit(&store, "deleted-edit", chat, TEXT);

    acp.delete_persisted_session(&persistence, chat)
        .await
        .unwrap();
    assert_eq!(follow_up_of(&store, "deleted-edit"), "not_delivered");
    assert!(store.requests.next_edit(chat).is_none());
    persistence.shutdown().await.unwrap();
}

#[tokio::test]
async fn at_start_only_a_chat_known_to_be_gone_loses_its_edit() {
    let dir = tempfile::tempdir().unwrap();
    let root = tempfile::tempdir().unwrap();
    let relay = Arc::new(WsRelaySink::new());
    died_with_a_queued_edit(dir.path(), "gone-edit", "gone-chat", TEXT);
    died_with_a_queued_edit(dir.path(), "kept-edit", "kept-chat", "Keep this one.");

    // A chat folder that cannot be read may be the missing chat's.
    let persistence = saved_chats(root.path(), &["kept-chat"]).await;
    persistence.shutdown().await.unwrap();
    let unreadable = root
        .path()
        .join("sessions")
        .join(uuid::Uuid::new_v4().to_string());
    std::fs::create_dir(&unreadable).unwrap();
    std::fs::write(unreadable.join("metadata.json"), "not json").unwrap();
    let persistence = saved_chats(root.path(), &[]).await;
    let acp = Arc::new(AcpManager::with_persistence(vec![], persistence.clone()));
    let store = Arc::new(CrewStore::open(dir.path()));
    resume_queued(&acp, &relay, &store, &Handle::current());
    assert_eq!(follow_up_of(&store, "gone-edit"), "queued");
    assert_eq!(follow_up_of(&store, "kept-edit"), "queued");
    persistence.shutdown().await.unwrap();

    std::fs::remove_dir_all(&unreadable).unwrap();
    let persistence = saved_chats(root.path(), &[]).await;
    let acp = Arc::new(AcpManager::with_persistence(vec![], persistence.clone()));
    let store = Arc::new(CrewStore::open(dir.path()));
    resume_queued(&acp, &relay, &store, &Handle::current());
    assert_eq!(follow_up_of(&store, "gone-edit"), "not_delivered");
    assert_eq!(follow_up_of(&store, "kept-edit"), "queued");
    let saved = on_disk(dir.path());
    assert!(!saved.contains(TEXT) && saved.contains("Keep this one."));
    persistence.shutdown().await.unwrap();
}

#[test]
fn a_set_aside_ledger_copy_loses_its_edited_text_after_a_day() {
    let dir = tempfile::tempdir().unwrap();
    let copy = |name: &str, text: &str, hours: u64| {
        let path = dir.path().join(format!("{FILE}.{name}"));
        std::fs::write(&path, text).unwrap();
        let written = std::time::SystemTime::now() - Duration::from_secs(hours * 60 * 60);
        let file = std::fs::File::options().write(true).open(&path).unwrap();
        file.set_modified(written).unwrap();
        path
    };
    let with_text = format!(r#"{{"edits":{{"a":"{TEXT}"}}"#);
    let old = copy("corrupt-1-0.bak", &with_text, 25);
    let old_moved = copy("unreadable-1", &with_text, 25);
    let recent = copy("corrupt-2-0.bak", &with_text, 23);
    let without_text = copy("corrupt-3-0.bak", r#"{"requests":["#, 25);
    drop(CrewStore::open(dir.path()));
    assert!(!old.exists() && !old_moved.exists());
    assert!(recent.exists() && without_text.exists());

    // Nor does a copy stay for as long as the host runs.
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join(FILE), &with_text).unwrap();
    let store = CrewStore::open(dir.path());
    let copies = || {
        std::fs::read_dir(dir.path())
            .unwrap()
            .map(|file| file.unwrap().path())
            .filter(|path| path.to_string_lossy().contains(".corrupt-"))
            .collect::<Vec<_>>()
    };
    assert_eq!(copies().len(), 1);
    store.requests.drop_old_copies();
    assert_eq!(copies().len(), 1, "its edits could still be sent");
    let day_ago = std::time::SystemTime::now() - Duration::from_millis(MAX_EDIT_AGE_MS);
    let file = std::fs::File::options().write(true).open(&copies()[0]);
    file.unwrap().set_modified(day_ago).unwrap();
    store.requests.drop_old_copies();
    assert!(copies().is_empty());
}
