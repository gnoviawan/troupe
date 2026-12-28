#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Regression coverage for durable journals, failed probes, landed roles,
//! bounded recovery and committed snapshots.
use super::store_tests::member;
use super::*;
use crate::acp::atomic_file::sync_fault;
use crate::crew::home::ROLE_FILE;

#[test]
fn visible_journal_failure_keeps_removal_and_skips_move_until_durable_retry() {
    let dir = tempfile::tempdir().unwrap();
    let store = CrewStore::open(dir.path());
    store.upsert_member(member("ana"), None).unwrap();
    let count = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let seen = Arc::clone(&count);
    store.on_change(move |_| {
        seen.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    });
    sync_fault::during(dir.path(), || {
        assert_eq!(store.let_go("ana").unwrap_err().code(), "CREW_WRITE_FAILED");
        assert!(store.state().member("ana").is_none());
        assert_eq!(store.view().state.pending_moves.len(), 1);
        assert!(store.homes().root().join("ana").exists());
        let disk: CrewState =
            serde_json::from_slice(&std::fs::read(dir.path().join(FILE_NAME)).unwrap()).unwrap();
        assert_eq!(
            disk,
            store.state(),
            "visible replacement is never rolled back"
        );
        assert!(store.set_paused_until(Some(1)).is_err());
        assert!(store.homes().root().join("ana").exists());
    });
    assert_eq!(count.load(std::sync::atomic::Ordering::SeqCst), 1);
    store.set_paused_until(Some(1)).unwrap();
    assert!(store.state().pending_moves.is_empty());
    assert!(!store.homes().root().join("ana").exists());
}

#[test]
fn reconciliation_retains_landed_move_until_both_directory_syncs_succeed() {
    for fail_destination in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let homes = CrewHomes::new(dir.path().join(HOMES_DIR));
        let id = MemberId::parse("ana").unwrap();
        homes.ensure(&id, Some("role")).unwrap();
        let mut moves = vec![PendingMove {
            id: "ana".into(),
            from: "ana".into(),
            to: ".let-go/ana-1700000000000".into(),
        }];
        let failing = if fail_destination {
            homes.root().join(LET_GO_DIR)
        } else {
            homes.root().to_path_buf()
        };
        sync_fault::during(&failing, || {
            assert!(!settle_moves(&mut moves, &homes));
            assert!(
                homes.parked_dir("ana-1700000000000").exists(),
                "rename landed"
            );
            assert_eq!(moves.len(), 1);
            assert!(
                !settle_moves(&mut moves, &homes),
                "already-parked retry still needs both syncs"
            );
            assert_eq!(moves.len(), 1);
        });
        assert!(settle_moves(&mut moves, &homes));
        assert!(moves.is_empty());
    }
}

#[test]
#[cfg(unix)]
fn probe_errors_refuse_initial_removal_and_retain_pending_recovery() {
    let dir = tempfile::tempdir().unwrap();
    let store = CrewStore::open(dir.path());
    store.upsert_member(member("ana"), None).unwrap();
    // ENOTDIR is an inspection error, never confirmed absence.
    std::fs::write(store.homes().root().join(LET_GO_DIR), "blocked").unwrap();
    assert_eq!(store.let_go("ana").unwrap_err().code(), "CREW_WRITE_FAILED");
    assert!(store.state().member("ana").is_some());
    assert!(store.homes().root().join("ana").exists());
    let mut moves = vec![PendingMove {
        id: "ana".into(),
        from: "ana".into(),
        to: ".let-go/ana-1700000000000".into(),
    }];
    assert!(!settle_moves(&mut moves, store.homes()));
    assert_eq!(moves.len(), 1);
}

#[test]
fn landed_role_sync_failure_is_announced_even_for_role_only_edits() {
    let dir = tempfile::tempdir().unwrap();
    let store = CrewStore::open(dir.path());
    store
        .upsert_member(member("ana"), Some("old".into()))
        .unwrap();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&seen);
    store.on_change(move |view| {
        sink.lock().push(view.clone());
    });
    // ROLE.md is written below the home's real path (see `checked_home`),
    // which differs from the root as given on macOS (/private/var) and
    // Windows (\\?\ prefix), so the fault must name the real path.
    let home = std::fs::canonicalize(store.homes().root().join("ana")).unwrap();
    sync_fault::during(&home, || {
        assert_eq!(
            store
                .upsert_member(member("ana"), Some("new".into()))
                .unwrap_err()
                .code(),
            "CREW_WRITE_FAILED"
        );
    });
    assert_eq!(seen.lock().len(), 1);
    assert_eq!(seen.lock()[0].roles["ana"], "new");
    assert_eq!(store.view().roles["ana"], "new");
    assert_eq!(
        std::fs::read_to_string(store.homes().root().join("ana").join(ROLE_FILE)).unwrap(),
        "new"
    );
}

#[test]
fn a_hire_whose_record_landed_unsynced_keeps_the_typed_role() {
    let dir = tempfile::tempdir().unwrap();
    let store = CrewStore::open(dir.path());
    let seen = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&seen);
    store.on_change(move |view| {
        sink.lock().push(view.clone());
    });
    let refused = sync_fault::during(dir.path(), || {
        store.upsert_member(member("ana"), Some("Typed role.".into()))
    });
    assert_eq!(refused.unwrap_err().code(), "CREW_WRITE_FAILED");
    assert!(store.state().member("ana").is_some());
    assert_eq!(seen.lock().len(), 1);
    assert_eq!(seen.lock()[0].roles["ana"], "Typed role.");
    drop(store);
    assert_eq!(
        CrewStore::open(dir.path()).view().roles["ana"],
        "Typed role."
    );
}

#[test]
fn a_member_without_a_home_gets_one_at_start_and_a_kept_role_stays() {
    let dir = tempfile::tempdir().unwrap();
    let store = CrewStore::open(dir.path());
    store.upsert_member(member("ana"), None).unwrap();
    store
        .upsert_member(member("ben"), Some("Kept.".into()))
        .unwrap();
    // As a crash between the record and the folder leaves it.
    let home = store.homes().root().join("ana");
    std::fs::remove_dir_all(&home).unwrap();
    drop(store);

    let store = CrewStore::open(dir.path());
    assert!(home.join(ROLE_FILE).is_file());
    assert!(home.join(crate::crew::home::MEMORY_FILE).is_file());
    assert_eq!(store.view().roles["ben"], "Kept.");
}

/// A journal that is full of moves no boot can finish: their targets are no
/// let-go names of these members.
fn fill_the_journal(store: &CrewStore) {
    let mut state = store.state();
    state.pending_moves = (0..MAX_PENDING_MOVES)
        .map(|n| PendingMove {
            id: format!("m{n}"),
            from: format!("m{n}"),
            to: format!(".let-go/m{n}"),
        })
        .collect();
    persist(&store.path, &state).unwrap();
    *store.state.lock() = state;
}

#[test]
fn full_pending_journal_refuses_removal_before_changing_member() {
    let dir = tempfile::tempdir().unwrap();
    let store = CrewStore::open(dir.path());
    store.upsert_member(member("ana"), None).unwrap();
    fill_the_journal(&store);
    let error = store.let_go("ana").unwrap_err();
    assert!(matches!(
        error,
        CrewError::TooLarge {
            limit: MAX_PENDING_MOVES,
            ..
        }
    ));
    assert_eq!(error.code(), "VALIDATION_ERROR");
    assert!(store.state().member("ana").is_some());
    assert_eq!(store.state().pending_moves.len(), MAX_PENDING_MOVES);

    // Without a folder there is no move to note.
    std::fs::remove_dir_all(store.homes().root().join("ana")).unwrap();
    store.let_go("ana").unwrap();
    assert!(store.state().member("ana").is_none());
    assert_eq!(store.state().pending_moves.len(), MAX_PENDING_MOVES);
}

/// Something wrote to the home after it was parked. Both folders are kept,
/// and the let-go ends.
#[test]
fn a_home_that_came_back_is_parked_beside_the_first() {
    let dir = tempfile::tempdir().unwrap();
    let store = CrewStore::open(dir.path());
    store.upsert_member(member("ana"), None).unwrap();
    let first = store.homes().parked_dir("ana-1700000000000");
    std::fs::create_dir_all(&first).unwrap();
    std::fs::write(first.join("notes"), "first").unwrap();
    let home = store.homes().root().join("ana");
    std::fs::write(home.join("notes"), "second").unwrap();
    let mut state = store.state();
    state.members.clear();
    state.pending_moves = vec![PendingMove {
        id: "ana".into(),
        from: "ana".into(),
        to: ".let-go/ana-1700000000000".into(),
    }];
    persist(&store.path, &state).unwrap();
    drop(store);

    let store = CrewStore::open(dir.path());
    assert!(store.state().pending_moves.is_empty());
    assert!(!home.exists());
    let second = store.homes().parked_dir("ana-1700000000000-1");
    let notes = |folder: &Path| std::fs::read_to_string(folder.join("notes")).unwrap();
    assert_eq!(notes(&first), "first");
    assert_eq!(notes(&second), "second");
    let id = MemberId::parse("ana").unwrap();
    assert_eq!(store.let_go_at(&id), Some(1_700_000_000_000));
}

#[test]
fn snapshots_remain_committed_while_a_writer_is_between_record_and_role() {
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(CrewStore::open(dir.path()));
    store
        .upsert_member(member("ana"), Some("old role".into()))
        .unwrap();
    let before = store.view();
    let writer = store.writer.lock();
    let mut next = store.state();
    next.members[0].name = "New name".into();
    store.save(next).unwrap();
    std::fs::write(store.homes().root().join("ana").join(ROLE_FILE), "new role").unwrap();
    let reader = Arc::clone(&store);
    assert_eq!(
        std::thread::spawn(move || reader.view()).join().unwrap(),
        before
    );
    // A listener can take a watch snapshot under the hub lock without
    // reacquiring writer or doing file I/O.
    let reader = Arc::clone(&store);
    store.on_change(move |view| {
        assert_eq!(reader.view(), *view);
    });
    let after = store.announce();
    drop(writer);
    assert_eq!(after.state.members[0].name, "New name");
    assert_eq!(after.roles["ana"], "new role");
    std::fs::remove_file(store.homes().root().join("ana").join(ROLE_FILE)).unwrap();
    assert_eq!(store.view(), after, "view does no filesystem reads");
}

use std::sync::Arc;

#[test]
fn absent_folders_do_not_clear_intent_without_directory_syncs() {
    let dir = tempfile::tempdir().unwrap();
    let homes = CrewHomes::new(dir.path().join(HOMES_DIR));
    std::fs::create_dir_all(homes.root().join(LET_GO_DIR)).unwrap();
    let mut moves = vec![PendingMove {
        id: "ana".into(),
        from: "ana".into(),
        to: ".let-go/ana-1700000000000".into(),
    }];
    sync_fault::during(homes.root(), || {
        assert!(!settle_moves(&mut moves, &homes));
        assert_eq!(moves.len(), 1);
    });
    assert!(settle_moves(&mut moves, &homes));
    assert!(moves.is_empty());
}

#[test]
fn recreating_a_missing_role_refreshes_and_announces_the_cache() {
    let dir = tempfile::tempdir().unwrap();
    let store = CrewStore::open(dir.path());
    store
        .upsert_member(member("ana"), Some("old".into()))
        .unwrap();
    std::fs::remove_file(store.homes().root().join("ana").join(ROLE_FILE)).unwrap();
    let count = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let seen = Arc::clone(&count);
    store.on_change(move |_| {
        seen.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    });
    assert_eq!(
        store.upsert_member(member("ana"), None).unwrap().roles["ana"],
        ""
    );
    assert_eq!(count.load(std::sync::atomic::Ordering::SeqCst), 1);
}
