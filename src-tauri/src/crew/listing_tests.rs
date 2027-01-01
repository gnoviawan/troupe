#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Which chats the lists show as crew chats: a member's home chat, also one
//! opened before the rule existed, and an unused one nobody took. The chat of
//! a let-go member, a used chat no member owns, a real quick chat, an older
//! chat with no project and a project chat are listed as stored.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::json;

use crate::acp::session_persistence::{
    PersistedEventRecord, SessionKind, SESSION_SCHEMA_VERSION, UNASSIGNED_PROJECT_ID,
};
use crate::acp::{SessionPersistence, SessionRegistration};
use crate::crew::model::MemberId;
use crate::crew::{test_member, CrewStore};
use crate::web::watch::{chat_history_state, WatchKind};
use crate::web::ws::{outbound_channel, HistoryMode, Outbound};
use crate::web::WsRelaySink;

/// Saved chats that hold only `member`'s home chat `chat`. The member is on
/// the store every host list reads, so each test uses its own names.
pub(crate) async fn sessions_with_member_chat(
    dir: &Path,
    member: &str,
    chat: &str,
) -> Arc<SessionPersistence> {
    let store = crate::crew::installed_for_test();
    let home = hire(&store, member);
    let sessions = SessionPersistence::open(dir.join("sessions"))
        .await
        .unwrap();
    home_chat(&sessions, chat, &home).await;
    record_chat(&store, member, chat);
    sessions
}

fn id(raw: &str) -> MemberId {
    MemberId::parse(raw).unwrap()
}

fn hire(store: &CrewStore, member: &str) -> PathBuf {
    store
        .upsert_member(test_member(member), Some("Answer email.".to_string()))
        .unwrap();
    std::fs::canonicalize(store.homes().home_dir(&id(member))).unwrap()
}

fn record_chat(store: &CrewStore, member: &str, chat: &str) {
    let hired_at = store.state().member(member).unwrap().created_at;
    store
        .set_member_chat(&id(member), hired_at, Some(chat))
        .unwrap();
}

fn registration(chat: &str, project: &str, cwd: &Path) -> SessionRegistration {
    SessionRegistration {
        session_id: chat.to_string(),
        project_id: Some(project.to_string()),
        cwd: cwd.to_path_buf(),
        ..Default::default()
    }
}

/// A home chat as the host stores it, today and before this rule.
async fn home_chat(sessions: &SessionPersistence, chat: &str, home: &Path) {
    sessions
        .register_home_session(
            registration(chat, UNASSIGNED_PROJECT_ID, home),
            home.to_path_buf(),
        )
        .await
        .unwrap();
}

async fn write_in(sessions: &SessionPersistence, chat: &str) {
    sessions
        .enqueue_event(PersistedEventRecord {
            schema_version: SESSION_SCHEMA_VERSION,
            session_id: chat.to_string(),
            seq: 1,
            type_: "user_prompt".to_string(),
            recorded_at: 1,
            payload: json!({
                "sessionId": chat,
                "content": [{ "type": "text", "text": "hello" }]
            }),
        })
        .unwrap();
    sessions.flush_session(chat).await.unwrap();
}

/// `chat`'s kind and project in the list a client gets.
fn listed(
    store: &CrewStore,
    sessions: &SessionPersistence,
    chat: &str,
) -> (SessionKind, Option<String>) {
    let entry = store
        .list_sessions(sessions)
        .into_iter()
        .find(|entry| entry.session_id == chat)
        .expect("the chat is still listed");
    (entry.kind, entry.project_id)
}

fn crew() -> (SessionKind, Option<String>) {
    (SessionKind::Crew, None)
}

fn quick() -> (SessionKind, Option<String>) {
    (SessionKind::Quick, Some(UNASSIGNED_PROJECT_ID.to_string()))
}

#[tokio::test]
async fn a_members_chat_is_listed_as_a_crew_chat_and_stays_stored_as_a_quick_chat() {
    let dir = tempfile::tempdir().unwrap();
    let store = CrewStore::open(dir.path());
    let home = hire(&store, "ana");
    let sessions = SessionPersistence::open(dir.path().join("sessions"))
        .await
        .unwrap();
    home_chat(&sessions, "chat-ana", &home).await;
    record_chat(&store, "ana", "chat-ana");
    write_in(&sessions, "chat-ana").await;

    assert_eq!(listed(&store, &sessions, "chat-ana"), crew());
    let stored = sessions.metadata("chat-ana").unwrap();
    assert_eq!(stored.kind, SessionKind::Quick, "older hosts can read it");
    assert_eq!(stored.project_id.as_deref(), Some(UNASSIGNED_PROJECT_ID));

    let restarted = CrewStore::open(dir.path());
    assert_eq!(listed(&restarted, &sessions, "chat-ana"), crew());
}

#[tokio::test]
async fn a_let_go_members_chat_is_a_quick_chat_again() {
    let dir = tempfile::tempdir().unwrap();
    let store = CrewStore::open(dir.path());
    let home = hire(&store, "ana");
    let sessions = SessionPersistence::open(dir.path().join("sessions"))
        .await
        .unwrap();
    home_chat(&sessions, "chat-ana", &home).await;
    record_chat(&store, "ana", "chat-ana");
    write_in(&sessions, "chat-ana").await;

    store.let_go("ana").unwrap();

    assert_eq!(listed(&store, &sessions, "chat-ana"), quick());
    let restarted = CrewStore::open(dir.path());
    assert_eq!(listed(&restarted, &sessions, "chat-ana"), quick());
}

fn save_group(store: &CrewStore, group: &str, member: &str) {
    let group = json!({ "id": group, "name": "Shop team", "members": [member] });
    let group: crate::crew::CrewGroup = serde_json::from_value(group).unwrap();
    store.upsert_group(group).unwrap();
}

/// The crew's record is the only way to it, whatever became of its member.
#[tokio::test]
async fn a_chat_for_a_group_is_in_no_chat_list() {
    let dir = tempfile::tempdir().unwrap();
    let store = CrewStore::open(dir.path());
    let home = hire(&store, "ana");
    let sessions = SessionPersistence::open(dir.path().join("sessions"))
        .await
        .unwrap();
    for chat in ["chat-ana", "chat-shop"] {
        home_chat(&sessions, chat, &home).await;
        write_in(&sessions, chat).await;
    }
    record_chat(&store, "ana", "chat-ana");
    save_group(&store, "shop", "ana");
    store.chat_in_group("ana", "shop", "chat-shop");
    let listed = |store: &CrewStore| -> Vec<(String, SessionKind)> {
        let entries = store.list_sessions(&sessions).into_iter();
        entries
            .map(|entry| (entry.session_id, entry.kind))
            .collect()
    };
    for store in [&store, &CrewStore::open(dir.path())] {
        assert_eq!(listed(store), [("chat-ana".to_string(), SessionKind::Crew)]);
    }
    store.let_go("ana").unwrap();
    for store in [&store, &CrewStore::open(dir.path())] {
        assert_eq!(
            listed(store),
            [("chat-ana".to_string(), SessionKind::Quick)]
        );
    }
}

#[tokio::test]
async fn a_chat_recorded_for_a_group_leaves_the_chat_lists_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let relay = Arc::new(WsRelaySink::new());
    let store = CrewStore::open(dir.path());
    hire(&store, "ana");
    save_group(&store, "shop", "ana");
    crate::crew::attach_watch(&store, Arc::clone(&relay));
    let (out, mut frames) = outbound_channel(16, 15);
    relay
        .watches()
        .subscribe(WatchKind::ChatHistory, "", &out, || json!([]))
        .expect("subscribe");
    frames.try_recv().expect("the state frame comes first");
    store.chat_in_group("ana", "shop", "chat-shop");
    let Ok(Outbound::Watch(delta)) = frames.try_recv() else {
        panic!("the lists hear of it");
    };
    assert_eq!(
        delta.delta_value().unwrap()["changed"],
        json!(["chat-shop"])
    );
}

#[tokio::test]
async fn a_home_chat_no_member_owns_is_a_quick_chat_only_once_it_was_used() {
    let dir = tempfile::tempdir().unwrap();
    let store = CrewStore::open(dir.path());
    let home = hire(&store, "ana");
    let sessions = SessionPersistence::open(dir.path().join("sessions"))
        .await
        .unwrap();
    home_chat(&sessions, "chat-lost", &home).await;
    assert_eq!(
        listed(&store, &sessions, "chat-lost"),
        crew(),
        "a chat still being opened, or replaced unused, is no quick chat"
    );

    write_in(&sessions, "chat-lost").await;
    assert_eq!(
        listed(&store, &sessions, "chat-lost"),
        quick(),
        "a chat with messages never disappears"
    );
}

#[tokio::test]
async fn chats_outside_the_crew_folder_are_listed_as_stored() {
    let dir = tempfile::tempdir().unwrap();
    let store = CrewStore::open(dir.path());
    hire(&store, "ana");
    let sessions = SessionPersistence::open(dir.path().join("sessions"))
        .await
        .unwrap();
    let folder = dir.path().join("work");
    std::fs::create_dir_all(&folder).unwrap();
    let folder = std::fs::canonicalize(folder).unwrap();
    for (chat, project) in [
        ("chat-older", UNASSIGNED_PROJECT_ID),
        ("chat-project", "p-1"),
    ] {
        sessions
            .register_session(registration(chat, project, &folder))
            .await
            .unwrap();
    }
    home_chat(&sessions, "chat-quick", &folder).await;

    assert_eq!(
        listed(&store, &sessions, "chat-older"),
        (
            SessionKind::Project,
            Some(UNASSIGNED_PROJECT_ID.to_string())
        )
    );
    assert_eq!(
        listed(&store, &sessions, "chat-project"),
        (SessionKind::Project, Some("p-1".to_string()))
    );
    assert_eq!(listed(&store, &sessions, "chat-quick"), quick());
}

/// What a client gets: the frame that lists the chats says `crew`, names no
/// project, and still carries the chat's folder.
#[tokio::test]
async fn the_chat_history_state_tells_clients_the_chat_is_a_crew_chat() {
    let dir = tempfile::tempdir().unwrap();
    let sessions = sessions_with_member_chat(dir.path(), "listing-ana", "chat-listing-ana").await;
    let homes = crate::crew::installed_for_test();
    let home = std::fs::canonicalize(homes.homes().home_dir(&id("listing-ana"))).unwrap();
    let relay = WsRelaySink::with_persistence(8, Arc::clone(&sessions));

    let state = chat_history_state(&relay, HistoryMode::Server);

    assert_eq!(state[0]["sessionId"], "chat-listing-ana");
    assert_eq!(state[0]["kind"], "crew");
    assert_eq!(state[0].get("projectId"), None);
    assert_eq!(
        state[0]["cwd"],
        json!(crate::path_validation::strip_verbatim_prefix(
            &home.to_string_lossy()
        ))
    );
}

#[tokio::test]
async fn a_let_go_tells_the_chat_lists_once() {
    let dir = tempfile::tempdir().unwrap();
    let relay = Arc::new(WsRelaySink::new());
    let store = CrewStore::open(dir.path());
    hire(&store, "ana");
    record_chat(&store, "ana", "chat-ana");
    crate::crew::attach_watch(&store, Arc::clone(&relay));
    let (out, mut frames) = outbound_channel(16, 15);
    relay
        .watches()
        .subscribe(WatchKind::ChatHistory, "", &out, || json!([]))
        .expect("subscribe");
    let Ok(Outbound::Watch(_)) = frames.try_recv() else {
        panic!("the state frame comes first");
    };

    store.let_go("ana").unwrap();
    hire(&store, "ben");

    let Ok(Outbound::Watch(delta)) = frames.try_recv() else {
        panic!("the let-go is announced");
    };
    assert_eq!(delta.delta_value().unwrap()["changed"], json!(["chat-ana"]));
    assert!(frames.try_recv().is_err(), "a hire changes no chat list");
}
