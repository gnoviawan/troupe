#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Where a stopped crew chat reopens: the member's home, a let-go member's
//! parked folder (before and after a later hire, and after a restart), and
//! nowhere for a chat in the crew folder no member owns or a home swapped
//! for a link.

use std::path::Path;

use super::{path_text, ChatHome};
use crate::crew::home::ROLE_FILE;
use crate::crew::model::MemberId;
use crate::crew::{test_member, CrewStore};

fn id(raw: &str) -> MemberId {
    MemberId::parse(raw).unwrap()
}

fn real(path: &Path) -> String {
    path_text(&std::fs::canonicalize(path).unwrap())
}

fn hire(store: &CrewStore, member: &str, role: &str, chat: &str) {
    let view = store
        .upsert_member(test_member(member), Some(role.to_string()))
        .unwrap();
    let hired_at = view.state.member(member).unwrap().created_at;
    store
        .set_member_chat(&id(member), hired_at, Some(chat))
        .unwrap();
}

#[test]
fn a_let_go_members_chat_reopens_in_its_parked_folder_before_and_after_a_later_hire() {
    let dir = tempfile::tempdir().unwrap();
    let store = CrewStore::open(dir.path());
    hire(&store, "ana", "First Ana.", "chat-ana-1");
    let recorded = real(&store.homes().home_dir(&id("ana")));
    assert_eq!(
        store.home_of_chat("chat-ana-1", &recorded),
        Ok(ChatHome::At(recorded.clone()))
    );

    store.let_go("ana").unwrap();
    let Ok(ChatHome::At(parked)) = store.home_of_chat("chat-ana-1", &recorded) else {
        panic!("a let-go member's chat reopens in its parked folder");
    };
    assert_ne!(parked, recorded);
    assert!(parked.contains(".let-go"), "{parked}");
    assert_eq!(
        std::fs::read_to_string(Path::new(&parked).join(ROLE_FILE)).unwrap(),
        "First Ana."
    );

    assert!(
        store
            .upsert_member(test_member("ana"), Some("Second Ana.".into()))
            .is_err(),
        "the id stays with the first Ana's chat"
    );
    assert!(
        !Path::new(&recorded).exists(),
        "a launch that resolved the old path before the let-go finds nothing"
    );
    hire(&store, "ana-2", "Second Ana.", "chat-ana-2");
    assert_eq!(
        store.home_of_chat("chat-ana-1", &recorded),
        Ok(ChatHome::At(parked.clone())),
        "the old chat never reaches the new hire's home"
    );
    let second = real(&store.homes().home_dir(&id("ana-2")));
    assert_eq!(
        store.home_of_chat("chat-ana-2", &second),
        Ok(ChatHome::At(second.clone()))
    );

    let restarted = CrewStore::open(dir.path());
    assert_eq!(
        restarted.home_of_chat("chat-ana-1", &recorded),
        Ok(ChatHome::At(parked)),
        "the parked folder is saved with the record"
    );
}

#[test]
fn a_chat_in_the_crew_folder_that_no_member_owns_does_not_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let store = CrewStore::open(dir.path());
    hire(&store, "ana", "Answer email.", "chat-ana");
    let recorded = real(&store.homes().home_dir(&id("ana")));

    assert!(store.home_of_chat("chat-stranger", &recorded).is_err());
    let elsewhere = dir.path().join("project");
    std::fs::create_dir_all(&elsewhere).unwrap();
    assert_eq!(
        store.home_of_chat("chat-project", &real(&elsewhere)),
        Ok(ChatHome::NotCrew)
    );
}

#[test]
fn a_member_let_go_with_no_folder_keeps_a_chat_that_does_not_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let store = CrewStore::open(dir.path());
    hire(&store, "ana", "Answer email.", "chat-ana");
    let home = store.homes().home_dir(&id("ana"));
    let recorded = real(&home);
    std::fs::remove_dir_all(&home).unwrap();
    store.let_go("ana").unwrap();

    let refused = store.home_of_chat("chat-ana", &recorded);
    assert!(
        refused.as_ref().is_err_and(|reason| reason.contains("ana")),
        "{refused:?}"
    );
}

#[cfg(unix)]
#[test]
fn a_home_swapped_for_a_link_is_never_written_or_reopened() {
    let dir = tempfile::tempdir().unwrap();
    let store = CrewStore::open(dir.path());
    hire(&store, "ana", "Answer email.", "chat-ana");
    let home = store.homes().home_dir(&id("ana"));
    let recorded = real(&home);
    let outside = dir.path().join("outside");
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::remove_dir_all(&home).unwrap();
    std::os::unix::fs::symlink(&outside, &home).unwrap();

    assert!(store.homes().checked_home(&id("ana")).is_err());
    assert!(store.home_of_chat("chat-ana", &recorded).is_err());
    assert!(store
        .upsert_member(test_member("ana"), Some("Write through the link.".into()))
        .is_err());
    assert!(
        !outside.join(ROLE_FILE).exists(),
        "no file is written through the link"
    );
    assert!(store.role_block(&id("ana")).is_none());
}
