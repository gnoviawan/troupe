#![allow(clippy::unwrap_used, clippy::expect_used)]
//! A let-go member's id is never hired again while its chat or folder
//! remains, the let-go chats are capped, and parking never follows a link.

use super::store_tests::member;
use super::*;
use crate::crew::model::MAX_RETAINED_CHATS;
use crate::crew::RetainedChat;

fn id(raw: &str) -> MemberId {
    MemberId::parse(raw).unwrap()
}

fn hire_with_chat(store: &CrewStore, member_id: &str, chat: &str) {
    let view = store.upsert_member(member(member_id), None).unwrap();
    let hired_at = view.state.member(member_id).unwrap().created_at;
    store
        .set_member_chat(&id(member_id), hired_at, Some(chat))
        .unwrap();
}

#[test]
fn a_let_go_id_is_not_hired_again_while_its_chat_or_folder_remains() {
    let dir = tempfile::tempdir().unwrap();
    let store = CrewStore::open(dir.path());
    hire_with_chat(&store, "ana", "chat-ana");
    store.let_go("ana").unwrap();

    let refused = store.upsert_member(member("ana"), None).unwrap_err();
    assert_eq!(refused.code(), "VALIDATION_ERROR");
    assert!(refused.to_string().contains("hire as ana-2"), "{refused}");
    assert!(
        !store.homes().home_dir(&id("ana")).exists(),
        "the old path is the parked folder or nothing"
    );
    store.upsert_member(member("ana-2"), None).unwrap();
    let restarted = CrewStore::open(dir.path());
    assert_eq!(
        restarted
            .upsert_member(member("ana"), None)
            .unwrap_err()
            .code(),
        "VALIDATION_ERROR",
        "the refusal survives a restart"
    );

    // A parked folder alone keeps the id: a chat forgotten past the cap
    // may still hold the old path.
    store.upsert_member(member("ben"), None).unwrap();
    store.let_go("ben").unwrap();
    assert!(store.upsert_member(member("ben"), None).is_err());
    let let_go_dir = store.homes().root().join(LET_GO_DIR);
    for name in store.homes().parked_names().unwrap() {
        if name.starts_with("ben-") {
            std::fs::remove_dir_all(let_go_dir.join(name)).unwrap();
        }
    }
    store.upsert_member(member("ben"), None).unwrap();
}

#[test]
fn the_oldest_let_go_chat_is_forgotten_past_the_cap() {
    let dir = tempfile::tempdir().unwrap();
    let mut state = CrewState {
        version: CREW_SCHEMA_VERSION,
        ..CrewState::default()
    };
    state.retained_chats = (0..MAX_RETAINED_CHATS)
        .map(|n| RetainedChat {
            chat_id: format!("chat-old-{n}"),
            member_id: format!("old-{n}"),
            ..RetainedChat::default()
        })
        .collect();
    std::fs::write(
        dir.path().join(FILE_NAME),
        serde_json::to_vec(&state).unwrap(),
    )
    .unwrap();
    let store = CrewStore::open(dir.path());
    assert_eq!(store.state().retained_chats.len(), MAX_RETAINED_CHATS);

    hire_with_chat(&store, "ana", "chat-ana");
    let kept = store.let_go("ana").unwrap().state.retained_chats;
    assert_eq!(
        kept.len(),
        MAX_RETAINED_CHATS,
        "the 1001st entry evicts one"
    );
    assert_eq!(kept[0].chat_id, "chat-old-1", "the oldest went");
    assert_eq!(kept.last().unwrap().chat_id, "chat-ana");
    assert!(store
        .upsert_member(member("old-0"), None)
        .is_ok_and(|view| view.state.member("old-0").is_some()));
}

#[test]
fn letting_go_a_numeric_suffixed_id_reserves_its_prefix_too() {
    let dir = tempfile::tempdir().unwrap();
    let store = CrewStore::open(dir.path());
    store.upsert_member(member("ana-2"), None).unwrap();
    store.let_go("ana-2").unwrap();

    for reserved in ["ana-2", "ana"] {
        assert!(
            store.upsert_member(member(reserved), None).is_err(),
            "ana-2-<stamp> could be ana's folder, so {reserved} stays reserved"
        );
    }
    store.upsert_member(member("ana-3"), None).unwrap();
}

#[cfg(unix)]
#[test]
fn parking_refuses_a_let_go_folder_that_is_a_link() {
    let dir = tempfile::tempdir().unwrap();
    let store = CrewStore::open(dir.path());
    store
        .upsert_member(member("ana"), Some("Private role.".into()))
        .unwrap();
    let outside = dir.path().join("outside");
    std::fs::create_dir_all(&outside).unwrap();
    std::os::unix::fs::symlink(&outside, store.homes().root().join(LET_GO_DIR)).unwrap();

    let view = store.let_go("ana").unwrap();
    assert!(view.state.member("ana").is_none());
    assert_eq!(view.state.pending_moves.len(), 1, "the move stays pending");
    assert_eq!(
        std::fs::read_dir(&outside).unwrap().count(),
        0,
        "no file leaves the crew folder"
    );
    assert!(store
        .homes()
        .home_dir(&id("ana"))
        .join(crate::crew::home::ROLE_FILE)
        .exists());
    assert!(
        store.upsert_member(member("ana"), None).is_err(),
        "the id waits for its move"
    );
}

#[test]
fn only_a_let_go_that_happened_is_dated() {
    let dir = tempfile::tempdir().unwrap();
    let store = CrewStore::open(dir.path());
    for name in ["writer", "writer-2"] {
        store.upsert_member(member(name), None).unwrap();
    }
    // Reopened, so that the record was there when it loaded.
    let store = CrewStore::open(dir.path());
    let started = now_ms();
    let (result, ended) = store.let_go_dated("writer-2");
    assert!(result.is_ok());
    assert!(ended.is_some_and(|at| at >= started));

    // Again: refused, but the first one did let the member go.
    let (result, ended) = store.let_go_dated("writer-2");
    assert_eq!(result.unwrap_err().code(), "not_found");
    assert!(ended.is_some_and(|at| at >= started));
    let (result, ended) = store.let_go_dated("nobody");
    assert_eq!(result.unwrap_err().code(), "not_found");
    assert_eq!(ended, None);
    assert_eq!(store.let_go_at(&id("writer")), None, "still on the crew");

    // A record of a newer Troupe: the let-go of `writer` is refused.
    let path = dir.path().join(FILE_NAME);
    let mut record: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    record["version"] = serde_json::json!(CREW_SCHEMA_VERSION + 1);
    std::fs::write(&path, record.to_string()).unwrap();
    let store = CrewStore::open(dir.path());
    for name in ["writer", "writer-2"] {
        let (result, ended) = store.let_go_dated(name);
        assert_eq!(result.unwrap_err().code(), "CREW_READ_ONLY");
        assert_eq!(ended, None, "{name}: nothing is certain when read-only");
    }
}
