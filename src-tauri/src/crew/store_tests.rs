#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The Crew store: save/load round trip, home folders, boundary validation,
//! let-go and the change announcements.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use super::*;
use crate::crew::home::{LET_GO_DIR, MEMORY_FILE, ROLE_FILE};
use crate::crew::model::{
    CrewGroup, CrewMember, Initiative, MemberBrain, Notify, PendingMove, MAX_BRIEF_BYTES,
    MAX_CONFIG_VALUE_BYTES, MAX_GROUPS, MAX_ID_CHARS, MAX_KEY_CHARS, MAX_LIST_ENTRIES, MAX_MEMBERS,
    MAX_NAME_CHARS, MAX_ROLE_BYTES,
};

pub(super) fn member(id: &str) -> CrewMember {
    CrewMember {
        id: id.to_string(),
        name: format!("Member {id}"),
        avatar: None,
        picture: None,
        title: "Customer care".to_string(),
        brain: MemberBrain {
            agent_id: "claude-acp".to_string(),
            ..MemberBrain::default()
        },
        approvals: crate::acp::orchestrator::SubagentApprovals::Ask,
        from_profile: None,
        folders: Vec::new(),
        works_in: Vec::new(),
        mcp_servers: Vec::new(),
        can_ask: Vec::new(),
        notify: Notify::default(),
        initiative: Initiative::default(),
        paused: false,
        one_at_a_time: false,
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
        approvals: crate::acp::orchestrator::SubagentApprovals::Ask,
        archived: false,
        keeps_to_itself: false,
        answers: crate::crew::Answers::Everyone,
        revision: 0,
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
    let view = store.view();
    assert!(view.read_only);
    assert!(view.read_only_reason.unwrap().contains("newer Troupe"));
    let error = store.upsert_member(member("ana"), None).unwrap_err();
    assert_eq!(error, CrewError::newer_schema(99));
    assert_eq!(error.code(), "CREW_READ_ONLY");
    assert!(std::fs::read_to_string(&path)
        .unwrap()
        .contains("futureField"));
}

/// Review item 1: a newer record whose shape this build cannot decode is
/// still recognised as newer, and nothing ever writes over it.
#[test]
fn an_undecodable_newer_record_is_read_only_and_kept_byte_for_byte() {
    for raw in [
        r#"{"version":3,"members":[{"id":"ana","name":"Ana","brain":{"agentId":"claude-acp"},"notify":"mentions"}]}"#,
        r#"{"version":3,"members":"moved to members.d"}"#,
    ] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE_NAME);
        std::fs::write(&path, raw).unwrap();
        let store = CrewStore::open(dir.path());
        assert!(store.view().read_only, "{raw}");
        let refusals = [
            store.upsert_member(member("ben"), None).unwrap_err(),
            store.let_go("ana").unwrap_err(),
            store.upsert_group(group("desk", &[])).unwrap_err(),
            store.delete_group("desk").unwrap_err(),
            store.set_paused_until(Some(1)).unwrap_err(),
        ];
        for error in refusals {
            assert!(matches!(error, CrewError::ReadOnly { .. }), "{error:?}");
        }
        assert_eq!(std::fs::read_to_string(&path).unwrap(), raw);
        assert!(!dir.path().join(HOMES_DIR).exists(), "no home was made");
    }
}

/// Review item 3: a corrupt file is copied aside before anything replaces
/// it.
#[test]
fn a_corrupt_record_is_backed_up_then_an_empty_crew_loads() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join(FILE_NAME), "{ not json").unwrap();
    let store = CrewStore::open(dir.path());
    assert_eq!(store.state(), CrewState::default());
    assert!(!store.view().read_only);
    let backups: Vec<_> = std::fs::read_dir(dir.path())
        .unwrap()
        .flatten()
        .filter(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .starts_with("crew.json.corrupt-")
        })
        .collect();
    assert_eq!(backups.len(), 1);
    assert_eq!(
        std::fs::read_to_string(backups[0].path()).unwrap(),
        "{ not json"
    );
    store.upsert_member(member("ana"), None).unwrap();
    assert_eq!(CrewStore::open(dir.path()).state().members.len(), 1);
}

/// Review item 3: a file that exists but cannot be read is never replaced.
#[test]
fn an_unreadable_record_makes_the_store_read_only() {
    let dir = tempfile::tempdir().unwrap();
    // A folder where the file should be: it exists, but reading it fails.
    std::fs::create_dir(dir.path().join(FILE_NAME)).unwrap();
    let store = CrewStore::open(dir.path());
    assert!(store.view().read_only);
    let error = store.set_paused_until(Some(1)).unwrap_err();
    assert_eq!(error.code(), "CREW_READ_ONLY");
    assert!(dir.path().join(FILE_NAME).is_dir());
}

/// Review item 2: the save that removes the member records the move; a
/// crash before the move is finished at the next boot.
#[test]
fn a_let_go_interrupted_before_the_move_finishes_at_boot() {
    let dir = tempfile::tempdir().unwrap();
    let store = CrewStore::open(dir.path());
    store
        .upsert_member(member("ana"), Some("Role.\n".to_string()))
        .unwrap();
    // What the first let-go save writes, with the process gone before the
    // folder moved.
    let mut crashed = store.state();
    crashed.remove_member("ana");
    crashed.pending_moves.push(PendingMove {
        id: "ana".into(),
        from: "ana".into(),
        to: format!("{LET_GO_DIR}/ana-1700000000000"),
    });
    std::fs::write(
        dir.path().join(FILE_NAME),
        serde_json::to_vec(&crashed).unwrap(),
    )
    .unwrap();
    drop(store);

    let reopened = CrewStore::open(dir.path());
    let homes = dir.path().join(HOMES_DIR);
    assert!(!homes.join("ana").exists());
    assert_eq!(
        std::fs::read_to_string(
            homes
                .join(LET_GO_DIR)
                .join("ana-1700000000000")
                .join(ROLE_FILE)
        )
        .unwrap(),
        "Role.\n"
    );
    assert!(reopened.state().pending_moves.is_empty());
    let on_disk: CrewState =
        serde_json::from_slice(&std::fs::read(dir.path().join(FILE_NAME)).unwrap()).unwrap();
    assert!(on_disk.pending_moves.is_empty(), "the entry was cleared");
    assert!(on_disk.member("ana").is_none());
}

/// Review item 2: a failed folder move keeps the intent instead of rolling
/// the record back, and a later boot finishes it.
#[test]
fn a_failed_move_keeps_the_intent_for_the_next_boot() {
    let dir = tempfile::tempdir().unwrap();
    let store = CrewStore::open(dir.path());
    store.upsert_member(member("ana"), None).unwrap();
    let homes = dir.path().join(HOMES_DIR);
    crate::acp::atomic_file::sync_fault::during(&homes, || {
        let view = store.let_go("ana").unwrap();
        assert!(view.state.member("ana").is_none());
        assert_eq!(view.state.pending_moves.len(), 1);
        assert_eq!(
            store.upsert_member(member("ana"), None).unwrap_err().code(),
            "VALIDATION_ERROR",
            "the id waits for its move"
        );
    });
    assert!(!homes.join("ana").exists());
    drop(store);

    let reopened = CrewStore::open(dir.path());
    assert!(reopened.state().pending_moves.is_empty());
    assert!(!homes.join("ana").exists());
    assert_eq!(
        std::fs::read_dir(homes.join(LET_GO_DIR)).unwrap().count(),
        1
    );
}

/// Review item 4: the record saves first; a failed ROLE.md write is
/// reported while watchers still hear the record change that landed.
#[test]
fn a_failed_role_write_reports_the_error_and_still_announces_the_record() {
    let dir = tempfile::tempdir().unwrap();
    let store = CrewStore::open(dir.path());
    store.upsert_member(member("ana"), None).unwrap();
    let role_path = dir.path().join(HOMES_DIR).join("ana").join(ROLE_FILE);
    std::fs::remove_file(&role_path).unwrap();
    // A folder in place of ROLE.md: the rename over it fails.
    std::fs::create_dir(&role_path).unwrap();
    std::fs::write(role_path.join("keep"), "old").unwrap();
    let count = counted(&store);

    let mut renamed = member("ana");
    renamed.name = "Ana Renamed".into();
    let error = store
        .upsert_member(renamed, Some("New role".into()))
        .unwrap_err();
    assert_eq!(error.code(), "CREW_WRITE_FAILED");
    assert_eq!(
        count.load(Ordering::SeqCst),
        1,
        "the record change is announced"
    );
    assert_eq!(store.state().member("ana").unwrap().name, "Ana Renamed");
    assert_eq!(
        CrewStore::open(dir.path())
            .state()
            .member("ana")
            .unwrap()
            .name,
        "Ana Renamed"
    );
    assert_eq!(
        std::fs::read_to_string(role_path.join("keep")).unwrap(),
        "old"
    );
}

/// Review item 6: every bound is refused with a typed error.
#[test]
fn over_limit_input_is_refused_with_a_typed_error() {
    let dir = tempfile::tempdir().unwrap();
    let store = CrewStore::open(dir.path());
    let too_large = |error: CrewError| {
        assert!(matches!(error, CrewError::TooLarge { .. }), "{error:?}");
        assert_eq!(error.code(), "VALIDATION_ERROR");
    };
    let mut big = member("ana");
    big.avatar = Some("a".repeat(MAX_KEY_CHARS + 1));
    too_large(store.upsert_member(big, None).unwrap_err());
    let mut big = member("ana");
    big.brain
        .config_options
        .insert("effort".into(), "x".repeat(MAX_CONFIG_VALUE_BYTES + 1));
    too_large(store.upsert_member(big, None).unwrap_err());
    let mut big = member("ana");
    big.works_in = (0..=MAX_LIST_ENTRIES).map(|n| format!("p{n}")).collect();
    too_large(store.upsert_member(big, None).unwrap_err());
    let mut big = member("ana");
    big.brain.model = Some("m".repeat(MAX_KEY_CHARS + 1));
    too_large(store.upsert_member(big, None).unwrap_err());
    too_large(
        store
            .upsert_member(member("ana"), Some("r".repeat(MAX_ROLE_BYTES + 1)))
            .unwrap_err(),
    );
    let mut long_name = member("ana");
    long_name.name = "n".repeat(MAX_NAME_CHARS + 1);
    assert_eq!(
        store.upsert_member(long_name, None).unwrap_err().code(),
        "VALIDATION_ERROR"
    );
    assert!(store
        .upsert_member(member(&"a".repeat(MAX_ID_CHARS + 1)), None)
        .is_err());

    store.upsert_member(member("ana"), None).unwrap();
    let mut desk = group("desk", &["ana"]);
    desk.brief = "b".repeat(MAX_BRIEF_BYTES + 1);
    too_large(store.upsert_group(desk).unwrap_err());
    for n in 0..MAX_GROUPS {
        store.upsert_group(group(&format!("g{n}"), &[])).unwrap();
    }
    too_large(store.upsert_group(group("one-more", &[])).unwrap_err());
    store.upsert_group(group("g0", &["ana"])).unwrap();
    assert!(store.state().members.len() == 1 && store.state().groups.len() == MAX_GROUPS);
    assert!(
        std::fs::read_dir(dir.path().join(HOMES_DIR))
            .unwrap()
            .count()
            == 1
    );
}

/// Review item 6: the member cap.
#[test]
fn the_crew_holds_at_most_the_member_cap() {
    let dir = tempfile::tempdir().unwrap();
    let store = CrewStore::open(dir.path());
    for n in 0..MAX_MEMBERS {
        store.upsert_member(member(&format!("m{n}")), None).unwrap();
    }
    let error = store.upsert_member(member("one-more"), None).unwrap_err();
    assert!(matches!(error, CrewError::TooLarge { .. }), "{error:?}");
    store.upsert_member(member("m0"), None).unwrap();
}

/// Review item 6: a locally edited ROLE.md is read up to the cap and
/// flagged.
#[test]
fn a_huge_role_md_is_read_up_to_the_cap_and_flagged() {
    let dir = tempfile::tempdir().unwrap();
    let store = CrewStore::open(dir.path());
    store.upsert_member(member("ana"), None).unwrap();
    let role_path = dir.path().join(HOMES_DIR).join("ana").join(ROLE_FILE);
    // A two-byte character straddles the cap.
    let mut text = "r".repeat(MAX_ROLE_BYTES - 1);
    text.push('é');
    text.push_str(&"r".repeat(1000));
    std::fs::write(role_path, text).unwrap();
    let view = CrewStore::open(dir.path()).view();
    assert_eq!(view.truncated_roles, vec!["ana"]);
    assert_eq!(view.roles["ana"].len(), MAX_ROLE_BYTES - 1);
    let json = crate::crew::view_value(&view);
    assert_eq!(json["truncatedRoles"][0], "ana");
}

#[test]
fn an_empty_home_is_removed_only_when_no_member_owns_the_id() {
    let dir = tempfile::tempdir().unwrap();
    let store = CrewStore::open(dir.path());
    let ana = crate::crew::model::MemberId::parse("ana").unwrap();
    let home = dir.path().join(HOMES_DIR).join("ana");

    std::fs::create_dir_all(&home).unwrap();
    store.remove_unowned_empty_home(&ana);
    assert!(!home.exists(), "an empty unowned home is removed");

    std::fs::create_dir_all(&home).unwrap();
    std::fs::write(home.join("keep"), "not empty").unwrap();
    store.remove_unowned_empty_home(&ana);
    assert!(home.exists(), "remove_dir never removes contents");
    std::fs::remove_file(home.join("keep")).unwrap();

    store.upsert_member(member("ana"), None).unwrap();
    std::fs::remove_file(home.join(ROLE_FILE)).unwrap();
    std::fs::remove_file(home.join(MEMORY_FILE)).unwrap();
    store.remove_unowned_empty_home(&ana);
    assert!(home.exists(), "an empty home a member owns stays");
}

#[test]
fn a_parked_folder_with_a_short_stamp_blocks_hiring_its_id() {
    let dir = tempfile::tempdir().unwrap();
    let store = CrewStore::open(dir.path());
    let homes = store.homes();
    std::fs::create_dir_all(homes.parked_dir("ana-17")).unwrap();
    std::fs::create_dir_all(homes.parked_dir("bob-old")).unwrap();

    for id in ["ana", "bob"] {
        let error = store.upsert_member(member(id), None).unwrap_err();
        assert!(error.to_string().contains("was let go"), "{id}: {error}");
    }
    store.upsert_member(member("cat"), None).unwrap();
}

#[cfg(unix)]
#[test]
fn cleanup_never_removes_a_folder_through_a_linked_crew_root() {
    let dir = tempfile::tempdir().unwrap();
    let store = CrewStore::open(dir.path());
    let ana = crate::crew::model::MemberId::parse("ana").unwrap();
    let root = dir.path().join(HOMES_DIR);
    std::fs::create_dir_all(&root).unwrap();
    std::fs::rename(&root, dir.path().join("crew-moved")).unwrap();
    let outside = dir.path().join("outside");
    std::fs::create_dir_all(outside.join("ana")).unwrap();
    std::os::unix::fs::symlink(&outside, &root).unwrap();

    store.remove_unowned_empty_home(&ana);
    assert!(
        outside.join("ana").exists(),
        "an empty folder outside Crew is left in place"
    );
}

/// The group `desk` as stored.
fn desk(store: &CrewStore) -> CrewGroup {
    store.state().group("desk").cloned().unwrap()
}

/// `desk` under another name, made over `base`.
fn renamed(name: &str, base: Option<u64>) -> CrewGroupEdit {
    let mut desk = group("desk", &[]);
    desk.name = name.to_string();
    CrewGroupEdit {
        base_revision: base,
        ..desk.into()
    }
}

#[test]
fn an_edit_of_a_group_changed_since_is_refused_and_saves_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let store = CrewStore::open(dir.path());
    store.upsert_group(group("desk", &[])).unwrap();
    let read = desk(&store).revision;

    store.upsert_group(renamed("Phone", Some(read))).unwrap();
    let phone = desk(&store);
    assert!(phone.revision > read);

    let conflict: Result<CrewView, _> = Err(CrewError::RevisionConflict {
        current: phone.revision,
    });
    let count = counted(&store);
    assert_eq!(
        store.upsert_group(renamed("Laptop", Some(read))),
        conflict.clone()
    );
    let mut stale = renamed("Laptop", Some(read));
    stale.group.members = vec!["let-go-since".to_string()];
    assert_eq!(
        store.upsert_group(stale),
        conflict,
        "also when it no longer fits the crew"
    );
    assert_eq!(desk(&store), phone);

    let again = store.upsert_group(renamed("Phone", Some(read)));
    assert!(again.is_ok(), "the stored edit sent again is no conflict");
    assert_eq!(desk(&store), phone);
    assert_eq!(count.load(Ordering::SeqCst), 0);

    let over_it = renamed("Laptop", Some(phone.revision));
    store.upsert_group(over_it).unwrap();
    assert_eq!(desk(&store).name, "Laptop");
    store.upsert_group(renamed("Old client", None)).unwrap();
    assert_eq!(desk(&store).name, "Old client");
}

/// A client from before the switch does not flip it.
#[test]
fn a_group_keeps_to_itself_until_an_edit_says_otherwise() {
    let dir = tempfile::tempdir().unwrap();
    let store = CrewStore::open(dir.path());
    let edit = |more: serde_json::Value| -> CrewGroupEdit {
        let mut group = serde_json::json!({ "id": "desk", "name": "Desk" });
        let fields = more.as_object().unwrap().clone();
        group.as_object_mut().unwrap().extend(fields);
        serde_json::from_value(group).unwrap()
    };
    store.upsert_group(edit(serde_json::json!({}))).unwrap();
    assert!(!desk(&store).keeps_to_itself);
    let on = edit(serde_json::json!({ "keepsToItself": true }));
    store.upsert_group(on).unwrap();
    store.upsert_group(edit(serde_json::json!({}))).unwrap();
    assert!(desk(&CrewStore::open(dir.path())).keeps_to_itself);
    let off = edit(serde_json::json!({ "keepsToItself": false }));
    store.upsert_group(off).unwrap();
    assert!(!desk(&store).keeps_to_itself);
}

/// A group of an older record hears everything, and the record always says it:
/// a client sees by that whether this host knows the setting.
#[test]
fn everyone_in_a_group_answers_until_an_edit_says_the_lead_does() {
    let dir = tempfile::tempdir().unwrap();
    let store = CrewStore::open(dir.path());
    let saves = |more: &str| {
        let group = format!(r#"{{ "id": "desk", "name": "Desk"{more} }}"#);
        let edit: CrewGroupEdit = serde_json::from_str(&group).unwrap();
        store.upsert_group(edit).unwrap();
        let kept = desk(&CrewStore::open(dir.path()));
        serde_json::to_value(kept).unwrap()["answers"].clone()
    };
    assert_eq!(saves(""), "everyone");
    assert_eq!(saves(r#", "answers": "lead""#), "lead");
    assert_eq!(saves(""), "lead", "an older client does not know it");
    assert_eq!(saves(r#", "answers": "everyone""#), "everyone");
    assert_eq!(saves(r#", "answers": "two of them""#), "everyone");
}

#[test]
fn an_edit_never_brings_back_or_replaces_a_group_made_under_the_same_id() {
    let dir = tempfile::tempdir().unwrap();
    let store = CrewStore::open(dir.path());
    store.upsert_group(group("desk", &[])).unwrap();
    let read = desk(&store).revision;
    store.delete_group("desk").unwrap();
    let gone = store.upsert_group(renamed("Edited", Some(read)));
    assert_eq!(gone.unwrap_err().code(), "not_found");
    assert!(store.state().groups.is_empty());

    store.upsert_group(renamed("Made again", None)).unwrap();
    let stale = store.upsert_group(renamed("Edited", Some(read)));
    assert_eq!(stale.unwrap_err().code(), "REVISION_CONFLICT");
    assert_eq!(desk(&store).name, "Made again");
}

#[test]
fn letting_a_member_go_changes_only_the_groups_it_was_in() {
    let dir = tempfile::tempdir().unwrap();
    let store = CrewStore::open(dir.path());
    store.upsert_member(member("ana"), None).unwrap();
    store.upsert_group(group("desk", &["ana"])).unwrap();
    store.upsert_group(group("other", &[])).unwrap();
    let before = store.state();
    store.let_go("ana").unwrap();
    let after = store.state();
    assert!(after.groups[0].revision > before.groups[0].revision);
    assert_eq!(after.groups[1], before.groups[1]);
}

#[test]
fn a_group_saved_without_a_revision_is_at_zero() {
    let dir = tempfile::tempdir().unwrap();
    CrewStore::open(dir.path())
        .upsert_group(group("desk", &[]))
        .unwrap();
    let path = dir.path().join(FILE_NAME);
    let mut saved: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    let old = saved["groups"][0].as_object_mut().unwrap();
    assert!(old.remove("revision").is_some());
    std::fs::write(&path, saved.to_string()).unwrap();

    let store = CrewStore::open(dir.path());
    assert_eq!(desk(&store).revision, 0);
    store.upsert_group(renamed("Edited", Some(0))).unwrap();
    assert!(desk(&store).revision > 0);
    let stale = store.upsert_group(renamed("Late", Some(0)));
    assert_eq!(stale.unwrap_err().code(), "REVISION_CONFLICT");
}

#[test]
fn of_two_devices_editing_the_same_revision_one_wins() {
    let dir = tempfile::tempdir().unwrap();
    let store = CrewStore::open(dir.path());
    store.upsert_group(group("desk", &[])).unwrap();
    let read = desk(&store).revision;
    let edits = ["Phone", "Laptop"].map(|name| renamed(name, Some(read)));
    let shared = &store;
    let saved: Vec<bool> = std::thread::scope(|scope| {
        let writers = edits.map(|edit| scope.spawn(move || shared.upsert_group(edit).is_ok()));
        writers.map(|writer| writer.join().unwrap()).to_vec()
    });
    assert_eq!(saved.iter().filter(|saved| **saved).count(), 1);
    let winner = if saved[0] { "Phone" } else { "Laptop" };
    assert_eq!(desk(&store).name, winner);
}
