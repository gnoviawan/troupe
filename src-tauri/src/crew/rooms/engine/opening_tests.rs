//! What a host that starts makes of what the one before it left.

use super::*;
use crate::crew::rooms::files::RoomFile;
use crate::crew::rooms::store::{GroupFile, Works};
use crate::crew::rooms::works::tests::{by_words, new_work, told};

/// A group whose record is gone and whose entries are not.
const LOST: &str = "lost";

/// Two groups with a message each, and a file that Ana has a copy of in the
/// second one.
fn left(dir: &std::path::Path) -> (RoomStore, RoomFile) {
    let store = RoomStore::open(&dir.join(DB_FILE_NAME)).unwrap();
    let file = RoomFile {
        id: uuid::Uuid::new_v4().to_string(),
        name: "a.txt".to_string(),
        mime_type: "text/plain".to_string(),
        size: 7,
    };
    store.files().write(&file.id, b"as sent").unwrap();
    let waits = GroupFile {
        group: LOST.to_string(),
        file: file.clone(),
    };
    store.add_file(&waits, now()).unwrap();
    store
        .note_copy(&file.id, "ana", &group_chat_of("ana"))
        .unwrap();
    for group in [GROUP, LOST] {
        store.post(group, "Hi", &[], vec![], None, now()).unwrap();
    }
    (store, file)
}

fn entries(store: &RoomStore, group: &str) -> usize {
    store.page(group, None, 10).unwrap().entries.len()
}

#[tokio::test]
async fn a_group_whose_record_is_gone_leaves_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let crew = crew(dir.path(), &["ana"], Some("ana"));
    let (_, file) = left(dir.path());
    let host = start(dir, crew, None);
    let store = &host.engine.store;
    assert_eq!((entries(store, GROUP), entries(store, LOST)), (1, 0));
    assert_eq!(store.group_ids().unwrap(), [GROUP]);
    host.engine.remove_files();
    assert!(!store.files().has(&file.id));
    assert!(store.copies_for("ana").unwrap().is_empty());
}

/// The user may put the record back that was copied aside.
#[tokio::test]
async fn a_crew_that_could_not_be_read_loses_no_conversation_and_no_file() {
    let dir = tempfile::tempdir().unwrap();
    drop(crew(dir.path(), &["ana"], Some("ana")));
    let (_, file) = left(dir.path());
    std::fs::write(dir.path().join("crew.json"), b"{ half").unwrap();
    let is_kept = |host: &Host| {
        host.engine.remove_files();
        let store = &host.engine.store;
        assert!(host.crew.state().members.is_empty());
        assert_eq!((entries(store, GROUP), entries(store, LOST)), (1, 1));
        assert!(store.files().has(&file.id));
        assert_eq!(store.copies_for("ana").unwrap().len(), 1);
    };
    let first = start_again(dir);
    is_kept(&first);
    // Saved anew, the record reads well at the next start.
    first.crew.set_paused_until(Some(1)).unwrap();
    let Host { dir, .. } = first;
    is_kept(&start_again(dir));
}

#[tokio::test]
async fn a_crew_that_could_not_be_read_loses_no_job() {
    let dir = tempfile::tempdir().unwrap();
    drop(crew(dir.path(), &["ana"], Some("ana")));
    let store = RoomStore::open(&dir.path().join(DB_FILE_NAME)).unwrap();
    let chat = chat_of("ana");
    let job = new_work(told(&chat, "answer", by_words()));
    let added = store.change_works(Works::Chat(&chat), 1, |works| {
        works.push(job);
        Ok::<_, rusqlite::Error>(Some(0))
    });
    added.unwrap();
    drop(store);
    std::fs::write(dir.path().join("crew.json"), b"{ half").unwrap();

    let host = start_again(dir);
    assert!(host.engine.end_works_left());
    let jobs = host.engine.store.open_works().unwrap();
    assert_eq!(jobs.len(), 1, "the record can be put back");
}

fn start_again(dir: tempfile::TempDir) -> Host {
    let crew = Arc::new(CrewStore::open(dir.path()));
    start(dir, crew, None)
}
