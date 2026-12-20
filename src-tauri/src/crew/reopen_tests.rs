#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Where a stopped crew chat reopens: the member's home, a let-go member's
//! parked folder (before and after a later hire, and after a restart), and
//! nowhere for a chat in the crew folder no member owns or a home swapped
//! for a link. A reopen stays bound to the owner it resolved.

use std::path::Path;
use std::sync::Arc;

use super::path_text;
use crate::crew::home::ROLE_FILE;
use crate::crew::model::MemberId;
use crate::crew::{test_member, CrewStore};
use crate::web::prompt_turn::TurnOrigin;

fn id(raw: &str) -> MemberId {
    MemberId::parse(raw).unwrap()
}

fn real(path: &Path) -> String {
    path_text(&std::fs::canonicalize(path).unwrap())
}

fn open(dir: &tempfile::TempDir) -> Arc<CrewStore> {
    Arc::new(CrewStore::open(dir.path()))
}

/// Where `chat`, recorded in `recorded`, reopens: `Ok(None)` for no crew
/// chat.
async fn home_of(
    store: &Arc<CrewStore>,
    chat: &str,
    recorded: &str,
) -> Result<Option<String>, String> {
    Ok(store
        .reopen_home(chat, recorded)
        .await?
        .map(|reopen| reopen.cwd))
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

#[tokio::test]
async fn a_let_go_members_chat_reopens_in_its_parked_folder_before_and_after_a_later_hire() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    hire(&store, "ana", "First Ana.", "chat-ana-1");
    let recorded = real(&store.homes().home_dir(&id("ana")));
    assert_eq!(
        home_of(&store, "chat-ana-1", &recorded).await,
        Ok(Some(recorded.clone()))
    );

    store.let_go("ana").unwrap();
    let Ok(Some(parked)) = home_of(&store, "chat-ana-1", &recorded).await else {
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
        home_of(&store, "chat-ana-1", &recorded).await,
        Ok(Some(parked.clone())),
        "the old chat never reaches the new hire's home"
    );
    let second = real(&store.homes().home_dir(&id("ana-2")));
    assert_eq!(
        home_of(&store, "chat-ana-2", &second).await,
        Ok(Some(second.clone()))
    );

    let restarted = Arc::new(CrewStore::open(dir.path()));
    assert_eq!(
        home_of(&restarted, "chat-ana-1", &recorded).await,
        Ok(Some(parked)),
        "the parked folder is saved with the record"
    );
}

#[tokio::test]
async fn a_chat_in_the_crew_folder_that_no_member_owns_does_not_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    hire(&store, "ana", "Answer email.", "chat-ana");
    let recorded = real(&store.homes().home_dir(&id("ana")));

    assert!(home_of(&store, "chat-stranger", &recorded).await.is_err());
    let elsewhere = dir.path().join("project");
    std::fs::create_dir_all(&elsewhere).unwrap();
    assert_eq!(
        home_of(&store, "chat-project", &real(&elsewhere)).await,
        Ok(None)
    );
}

#[tokio::test]
async fn a_member_let_go_with_no_folder_keeps_a_chat_that_does_not_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    hire(&store, "ana", "Answer email.", "chat-ana");
    let home = store.homes().home_dir(&id("ana"));
    let recorded = real(&home);
    std::fs::remove_dir_all(&home).unwrap();
    store.let_go("ana").unwrap();

    let refused = home_of(&store, "chat-ana", &recorded).await;
    assert!(
        refused.as_ref().is_err_and(|reason| reason.contains("ana")),
        "{refused:?}"
    );
}

#[cfg(unix)]
#[tokio::test]
async fn a_home_swapped_for_a_link_is_never_written_or_reopened() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    hire(&store, "ana", "Answer email.", "chat-ana");
    let home = store.homes().home_dir(&id("ana"));
    let recorded = real(&home);
    let outside = dir.path().join("outside");
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::remove_dir_all(&home).unwrap();
    std::os::unix::fs::symlink(&outside, &home).unwrap();

    assert!(store.homes().checked_home(&id("ana")).is_err());
    assert!(home_of(&store, "chat-ana", &recorded).await.is_err());
    assert!(store
        .upsert_member(test_member("ana"), Some("Write through the link.".into()))
        .is_err());
    assert!(
        !outside.join(ROLE_FILE).exists(),
        "no file is written through the link"
    );
    let admitted = store
        .admit_turn_at("chat-ana", TurnOrigin::User, 0)
        .unwrap()
        .unwrap();
    assert!(store.role_block(&admitted).is_none());
}

/// A non-member chat is answered from the index and its recorded path
/// alone: with the crew folder gone, a stranger inside it is still refused
/// and a chat elsewhere still reopens where it was.
#[tokio::test]
async fn a_chat_that_is_no_members_needs_no_crew_folder_on_disk() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    hire(&store, "ana", "Answer email.", "chat-ana");
    let recorded = real(&store.homes().home_dir(&id("ana")));
    let elsewhere = real(dir.path());
    std::fs::remove_dir_all(store.homes().root()).unwrap();

    assert!(home_of(&store, "chat-stranger", &recorded).await.is_err());
    assert_eq!(home_of(&store, "chat-project", &elsewhere).await, Ok(None));
}

/// A reopen bound to Ana's hire is refused once she is let go before the
/// launch, though her folder checked out when it was resolved.
#[tokio::test]
async fn a_reopen_is_refused_when_its_member_is_let_go_before_the_launch() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    hire(&store, "ana", "Answer email.", "chat-ana");
    let recorded = real(&store.homes().home_dir(&id("ana")));
    let reopen = store
        .reopen_home("chat-ana", &recorded)
        .await
        .unwrap()
        .expect("a member chat");
    assert_eq!(reopen.cwd, recorded);
    assert!(reopen.verify().is_ok());

    store.let_go("ana").unwrap();
    assert!(reopen.verify().is_err(), "the owner it resolved is gone");
    let parked = store
        .reopen_home("chat-ana", &recorded)
        .await
        .unwrap()
        .expect("the let-go chat reopens again, now parked");
    assert_ne!(parked.cwd, recorded);
    assert!(parked.verify().is_ok());
}
