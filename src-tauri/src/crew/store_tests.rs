#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The Crew store: save/load round trip, home folders, boundary validation,
//! let-go and the change announcements.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use super::*;
use crate::crew::home::{LET_GO_DIR, MEMORY_FILE, ROLE_FILE};
use crate::crew::model::{Initiative, MemberBrain, Notify};

fn member(id: &str) -> CrewMember {
    CrewMember {
        id: id.to_string(),
        name: format!("Member {id}"),
        avatar: None,
        title: "Customer care".to_string(),
        brain: MemberBrain {
            agent_id: "claude-acp".to_string(),
            ..MemberBrain::default()
        },
        approvals: crate::acp::orchestrator::SubagentApprovals::Ask,
        from_profile: None,
        works_in: Vec::new(),
        mcp_servers: Vec::new(),
        can_ask: Vec::new(),
        notify: Notify::default(),
        initiative: Initiative::default(),
        paused: false,
        chat_id: None,
        created_at: 0,
    }
}

fn group(id: &str, members: &[&str]) -> CrewGroup {
    CrewGroup {
        id: id.to_string(),
        name: format!("Group {id}"),
        members: members.iter().map(ToString::to_string).collect(),
        lead: None,
        brief: String::new(),
        hop_cap: 3,
    }
}

fn counted(store: &CrewStore) -> Arc<AtomicUsize> {
    let count = Arc::new(AtomicUsize::new(0));
    let seen = Arc::clone(&count);
    store.on_change(move |_| {
        seen.fetch_add(1, Ordering::SeqCst);
    });
    count
}

#[test]
fn the_record_survives_a_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let store = CrewStore::open(dir.path());
    store.upsert_member(member("ana"), None).unwrap();
    let mut ben = member("ben");
    ben.can_ask = vec!["ana".to_string()];
    ben.initiative = Initiative::Act;
    ben.notify = Notify::NeedsMe;
    store.upsert_member(ben, None).unwrap();
    let mut desk = group("front-desk", &["ana", "ben"]);
    desk.lead = Some("ana".to_string());
    store.upsert_group(desk).unwrap();
    store.set_paused_until(Some(1_766_106_000_000)).unwrap();

    let reopened = CrewStore::open(dir.path());
    assert_eq!(reopened.state(), store.state());
    let state = reopened.state();
    assert_eq!(state.version, CREW_SCHEMA_VERSION);
    assert_eq!(state.paused_until, Some(1_766_106_000_000));
    assert_eq!(state.member("ben").unwrap().can_ask, vec!["ana"]);
    assert!(state.member("ana").unwrap().created_at > 0);
}

#[test]
fn the_first_upsert_creates_the_home_folder_and_a_role_rewrites_role_md() {
    let dir = tempfile::tempdir().unwrap();
    let store = CrewStore::open(dir.path());
    let view = store
        .upsert_member(member("ana"), Some("Answer email kindly.\n".to_string()))
        .unwrap();
    let home = dir.path().join(HOMES_DIR).join("ana");
    assert_eq!(
        std::fs::read_to_string(home.join(ROLE_FILE)).unwrap(),
        "Answer email kindly.\n"
    );
    assert_eq!(std::fs::read_to_string(home.join(MEMORY_FILE)).unwrap(), "");
    assert_eq!(view.roles["ana"], "Answer email kindly.\n");

    std::fs::write(home.join(MEMORY_FILE), "Likes short replies.\n").unwrap();
    store.upsert_member(member("ana"), None).unwrap();
    assert_eq!(
        std::fs::read_to_string(home.join(ROLE_FILE)).unwrap(),
        "Answer email kindly.\n"
    );
    assert_eq!(
        std::fs::read_to_string(home.join(MEMORY_FILE)).unwrap(),
        "Likes short replies.\n",
        "an upsert never touches MEMORY.md"
    );
}

#[test]
fn an_upsert_keeps_the_stored_created_at_and_chat_id() {
    let dir = tempfile::tempdir().unwrap();
    let store = CrewStore::open(dir.path());
    store.upsert_member(member("ana"), None).unwrap();
    let created = store.state().member("ana").unwrap().created_at;
    let mut edit = member("ana");
    edit.chat_id = Some("chat-from-client".to_string());
    edit.created_at = 7;
    store.upsert_member(edit, None).unwrap();
    let stored = store.state().member("ana").unwrap().clone();
    assert_eq!(stored.created_at, created);
    assert_eq!(stored.chat_id, None, "the chat id is host-owned");
}

#[test]
fn can_ask_must_name_other_existing_members() {
    let dir = tempfile::tempdir().unwrap();
    let store = CrewStore::open(dir.path());
    let mut ana = member("ana");
    ana.can_ask = vec!["nobody".to_string()];
    let error = store.upsert_member(ana, None).unwrap_err();
    assert!(matches!(error, CrewError::Invalid(_)), "{error:?}");
    assert_eq!(error.code(), "VALIDATION_ERROR");

    let mut ana = member("ana");
    ana.can_ask = vec!["ana".to_string()];
    let error = store.upsert_member(ana, None).unwrap_err();
    assert!(error.to_string().contains("itself"), "{error}");
    assert!(
        store.state().members.is_empty(),
        "a refused upsert saves nothing"
    );
    assert!(!dir.path().join(HOMES_DIR).join("ana").exists());
}

#[test]
fn ids_groups_and_hop_caps_are_checked_at_the_boundary() {
    let dir = tempfile::tempdir().unwrap();
    let store = CrewStore::open(dir.path());
    for bad in ["", "Ana", "../x", ".let-go", "a--b", "-a", "a b"] {
        let error = store.upsert_member(member(bad), None).unwrap_err();
        assert_eq!(error.code(), "VALIDATION_ERROR", "{bad:?}");
    }
    store.upsert_member(member("ana"), None).unwrap();
    let error = store
        .upsert_group(group("desk", &["ana", "ghost"]))
        .unwrap_err();
    assert_eq!(error.code(), "VALIDATION_ERROR");
    for hop_cap in [0, 11] {
        let mut desk = group("desk", &["ana"]);
        desk.hop_cap = hop_cap;
        assert!(store.upsert_group(desk).is_err(), "hop cap {hop_cap}");
    }
    let mut desk = group("desk", &["ana"]);
    desk.lead = Some("ben".to_string());
    assert!(
        store.upsert_group(desk).is_err(),
        "the lead must be in the group"
    );
    let mut desk = group("desk", &["ana"]);
    desk.hop_cap = 10;
    store.upsert_group(desk).unwrap();
}

#[test]
fn let_go_parks_the_home_and_strips_the_member_everywhere() {
    let dir = tempfile::tempdir().unwrap();
    let store = CrewStore::open(dir.path());
    store
        .upsert_member(member("ana"), Some("Role.\n".to_string()))
        .unwrap();
    let mut ben = member("ben");
    ben.can_ask = vec!["ana".to_string()];
    store.upsert_member(ben, None).unwrap();
    let mut desk = group("desk", &["ana", "ben"]);
    desk.lead = Some("ana".to_string());
    store.upsert_group(desk).unwrap();

    let view = store.let_go("ana").unwrap();
    assert!(view.state.member("ana").is_none());
    assert!(view.state.member("ben").unwrap().can_ask.is_empty());
    let desk = &view.state.groups[0];
    assert_eq!(desk.members, vec!["ben"]);
    assert_eq!(desk.lead, None);
    assert!(!view.roles.contains_key("ana"));

    let homes = dir.path().join(HOMES_DIR);
    assert!(!homes.join("ana").exists());
    let parked: Vec<_> = std::fs::read_dir(homes.join(LET_GO_DIR))
        .unwrap()
        .flatten()
        .map(|entry| entry.path())
        .collect();
    assert_eq!(parked.len(), 1);
    assert!(parked[0]
        .file_name()
        .unwrap()
        .to_string_lossy()
        .starts_with("ana-"));
    assert_eq!(
        std::fs::read_to_string(parked[0].join(ROLE_FILE)).unwrap(),
        "Role.\n"
    );

    let reopened = CrewStore::open(dir.path());
    assert!(reopened.state().member("ana").is_none());
    let error = store.let_go("ana").unwrap_err();
    assert_eq!(error.code(), "not_found");
}

#[test]
fn every_change_is_announced_once_and_a_no_op_is_not() {
    let dir = tempfile::tempdir().unwrap();
    let store = CrewStore::open(dir.path());
    let seen = Arc::new(parking_lot::Mutex::new(Vec::new()));
    let sink = Arc::clone(&seen);
    store.on_change(move |view| {
        sink.lock().push(view.state.members.len());
    });
    let count = counted(&store);

    store.upsert_member(member("ana"), None).unwrap();
    assert_eq!(count.load(Ordering::SeqCst), 1);
    store.upsert_member(member("ana"), None).unwrap();
    assert_eq!(
        count.load(Ordering::SeqCst),
        1,
        "an unchanged upsert is quiet"
    );
    store
        .upsert_member(member("ana"), Some("New role".to_string()))
        .unwrap();
    assert_eq!(count.load(Ordering::SeqCst), 2, "a role change is a change");
    store.delete_group("missing").unwrap();
    assert_eq!(count.load(Ordering::SeqCst), 2);
    store.set_paused_until(Some(1)).unwrap();
    store.let_go("ana").unwrap();
    assert_eq!(count.load(Ordering::SeqCst), 4);
    assert!(store.upsert_member(member("Bad Id"), None).is_err());
    assert_eq!(count.load(Ordering::SeqCst), 4, "a refusal is quiet");
    assert_eq!(*seen.lock(), vec![1, 1, 1, 0]);
}

#[test]
fn a_record_from_a_newer_troupe_loads_read_only() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(FILE_NAME);
    std::fs::write(
        &path,
        r#"{"version": 99, "members": [], "groups": [], "futureField": true}"#,
    )
    .unwrap();
    let store = CrewStore::open(dir.path());
    assert!(store.view().read_only);
    let error = store.upsert_member(member("ana"), None).unwrap_err();
    assert_eq!(error, CrewError::NewerSchema(99));
    assert_eq!(error.code(), "CREW_READ_ONLY");
    assert!(std::fs::read_to_string(&path)
        .unwrap()
        .contains("futureField"));
}

#[test]
fn a_corrupt_record_loads_an_empty_crew() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join(FILE_NAME), "{ not json").unwrap();
    let store = CrewStore::open(dir.path());
    assert_eq!(store.state(), CrewState::default());
    store.upsert_member(member("ana"), None).unwrap();
    assert_eq!(CrewStore::open(dir.path()).state().members.len(), 1);
}
