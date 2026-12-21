#![allow(clippy::unwrap_used, clippy::expect_used)]
use super::*;
use crate::crew::test_member;

#[test]
fn notes_round_trip_preserving_foreign_lines_and_can_ask() {
    let dir = tempfile::tempdir().unwrap();
    let store = CrewStore::open(dir.path());
    store.upsert_member(test_member("ben"), None).unwrap();
    let mut member = test_member("ana");
    member.can_ask = vec!["ben".into()];
    store.upsert_member(member, None).unwrap();
    assert_eq!(store.state().member("ana").unwrap().can_ask, vec!["ben"]);
    let id = MemberId::parse("ana").unwrap();
    let file = store.homes().home_dir(&id).join(MEMORY_FILE);
    let foreign = "# Notes\r\n\r\nUser edited this.\r\n";
    std::fs::write(&file, foreign).unwrap();
    let before = store.member_memory("ana").unwrap();
    assert_eq!(before.notes.len(), 2);
    assert!(before.notes[0].added_at.is_none());
    let after = store.change_memory("ana", MemoryChange::Add("  remember this  ")).unwrap();
    let added = after.notes.last().unwrap();
    assert_eq!(added.text, "remember this");
    assert!(added.added_at.is_some());
    assert_eq!(before.notes[0].id, after.notes[0].id);
    assert_eq!(store.member_memory("ana").unwrap().notes, after.notes);
    store.change_memory("ana", MemoryChange::Remove(&added.id)).unwrap();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), foreign);
    assert!(store.change_memory("ana", MemoryChange::Remove("missing")).is_err());
    for invalid in ["", "  ", "one\ntwo", "one\rtwo", &"x".repeat(501)] {
        assert!(store.change_memory("ana", MemoryChange::Add(invalid)).is_err());
    }
    store.change_memory("ana", MemoryChange::Remove(&before.notes[0].id)).unwrap();
    assert_eq!(std::fs::read_to_string(file).unwrap(), "\r\nUser edited this.\r\n");
}

#[test]
fn injected_memory_is_capped_and_does_not_require_a_role() {
    let dir = tempfile::tempdir().unwrap();
    let store = CrewStore::open(dir.path());
    store.upsert_member(test_member("ana"), None).unwrap();
    let member = store.state().member("ana").unwrap().clone();
    let id = MemberId::parse("ana").unwrap();
    store.set_member_chat(&id, member.created_at, Some("memory-chat")).unwrap();
    let path = store.homes().home_dir(&id).join(MEMORY_FILE);
    std::fs::write(path, format!("{}SENTINEL", "a".repeat(MAX_MEMORY_BYTES))).unwrap();
    assert!(store.member_memory("ana").unwrap().truncated);
    assert!(store.change_memory("ana", MemoryChange::Add("new")).is_err());
    let admitted = super::super::turns::AdmittedTurn { chat: "memory-chat".into(), member: id, hire: member.created_at };
    let block = store.role_block(&admitted).unwrap();
    assert!(!block.contains("SENTINEL"));
    assert!(block.contains("never store secrets"));
    assert!(block.len() < MAX_MEMORY_BYTES + 1024);
}

#[cfg(unix)]
#[test]
fn memory_links_are_refused_including_broken_links() {
    let dir = tempfile::tempdir().unwrap();
    let store = CrewStore::open(dir.path());
    store.upsert_member(test_member("ana"), None).unwrap();
    let path = store.homes().home_dir(&MemberId::parse("ana").unwrap()).join(MEMORY_FILE);
    std::fs::remove_file(&path).unwrap();
    let outside = dir.path().join("outside");
    for exists in [false, true] {
        if exists { std::fs::write(&outside, "private").unwrap(); }
        std::os::unix::fs::symlink(&outside, &path).unwrap();
        assert!(store.member_memory("ana").is_err());
        assert!(store.change_memory("ana", MemoryChange::Add("new")).is_err());
        std::fs::remove_file(&path).unwrap();
    }
    assert_eq!(std::fs::read_to_string(outside).unwrap(), "private");
}

#[test]
fn agent_file_edits_invalidate_the_crew_watch() {
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(CrewStore::open(dir.path()));
    store.upsert_member(test_member("ana"), None).unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    store.on_change(move |_| { let _ = tx.send(()); });
    store.watch_memory();
    let file = store.homes().home_dir(&MemberId::parse("ana").unwrap()).join(MEMORY_FILE);
    std::fs::write(file, "Agent saved this note.\n").unwrap();
    rx.recv_timeout(std::time::Duration::from_secs(10)).expect("agent edit invalidates Crew");
    assert_eq!(store.member_memory("ana").unwrap().notes[0].text, "Agent saved this note.");
}
