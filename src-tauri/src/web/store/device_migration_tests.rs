use serde_json::json;

use super::tests::{cleanup, on_disk, open, open_with, put, tempdir_like, who};
use super::*;

#[test]
fn migrates_every_legacy_key_including_acp_history_without_overwriting_v2_and_is_idempotent() {
    let dir = tempdir_like("device-migration");
    let file = dir.join("store.json");
    let store = open(&file);
    let legacy = who("legacy-browser-id", "tab-old");
    let other_legacy = who("another-legacy-id", "tab-other");
    let v2 = who("v2-registry-id", "tab-new");

    // Seed diverse legacy keys including ACP history index, session payload,
    // wipe marker, arbitrary cwd mention-recents, and workspace state.
    put(&store, "device/legacy-browser-id/active-project", json!("proj-a"), &legacy);
    put(&store, "device/legacy-browser-id/shell-layout", json!({ "sidebar": 200 }), &legacy);
    put(&store, "device/legacy-browser-id/acp/sessions/index", json!(["sess-1", "sess-2"]), &legacy);
    put(&store, "device/legacy-browser-id/acp/sessions/sess-1", json!({ "messages": ["hi"] }), &legacy);
    put(&store, "device/legacy-browser-id/acp/sessions/migrated-v2", json!(true), &legacy);
    put(
        &store,
        "device/legacy-browser-id/acp/mention-recents/proj-a%00%2Fcustom%2Fcwd",
        json!(["src/main.rs"]),
        &legacy,
    );
    // Unrelated device partition must never be touched.
    put(&store, "device/another-legacy-id/active-project", json!("proj-other"), &other_legacy);
    // Existing v2 key must NOT be overwritten.
    put(&store, "device/v2-registry-id/shell-layout", json!({ "sidebar": 360 }), &v2);

    let first = store
        .migrate_legacy_device("legacy-browser-id", &v2, 1000)
        .unwrap();
    assert_eq!(
        first,
        DeviceMigrationOutcome {
            already_done: false,
            copied: 5,
            skipped: 1,
            copied_keys: vec![
                "device/v2-registry-id/acp/mention-recents/proj-a%00%2Fcustom%2Fcwd".to_string(),
                "device/v2-registry-id/acp/sessions/index".to_string(),
                "device/v2-registry-id/acp/sessions/migrated-v2".to_string(),
                "device/v2-registry-id/acp/sessions/sess-1".to_string(),
                "device/v2-registry-id/active-project".to_string(),
            ],
        }
    );

    // Every copied key is readable under v2 with exact values.
    assert_eq!(
        store.read("device/v2-registry-id/active-project", &v2, 1001).unwrap().value,
        Some(json!("proj-a"))
    );
    assert_eq!(
        store.read("device/v2-registry-id/acp/sessions/index", &v2, 1001).unwrap().value,
        Some(json!(["sess-1", "sess-2"]))
    );
    assert_eq!(
        store.read("device/v2-registry-id/acp/sessions/sess-1", &v2, 1001).unwrap().value,
        Some(json!({ "messages": ["hi"] }))
    );
    assert_eq!(
        store.read("device/v2-registry-id/acp/sessions/migrated-v2", &v2, 1001).unwrap().value,
        Some(json!(true))
    );
    assert_eq!(
        store
            .read("device/v2-registry-id/acp/mention-recents/proj-a%00%2Fcustom%2Fcwd", &v2, 1001)
            .unwrap()
            .value,
        Some(json!(["src/main.rs"]))
    );
    // Existing v2 key was preserved intact.
    assert_eq!(
        store.read("device/v2-registry-id/shell-layout", &v2, 1001).unwrap().value,
        Some(json!({ "sidebar": 360 }))
    );
    // Legacy keys remain intact and unrelated device partition was not copied.
    assert_eq!(
        store.read("device/legacy-browser-id/active-project", &legacy, 1001).unwrap().value,
        Some(json!("proj-a"))
    );
    assert_eq!(
        store.read("device/another-legacy-id/active-project", &other_legacy, 1001).unwrap().value,
        Some(json!("proj-other"))
    );

    // Durable single-claim completion marker is persisted under host metadata (keyed by legacy id).
    let disk = on_disk(&file);
    assert_eq!(
        disk["host"]["migratedDevicePartitions"]["legacy-browser-id"],
        json!({ "toDeviceId": "v2-registry-id", "atMs": 1000 })
    );

    // Delete a migrated v2 key, reopen store from disk, and re-run migration:
    // second call by the same claiming v2 device must be a no-op and must NEVER resurrect the deleted key.
    assert!(store
        .delete("device/v2-registry-id/active-project", Precondition::default(), &v2, 1002)
        .unwrap());
    let reloaded = open(&file);
    let second = reloaded
        .migrate_legacy_device("legacy-browser-id", &v2, 2000)
        .unwrap();
    assert_eq!(
        second,
        DeviceMigrationOutcome {
            already_done: true,
            copied: 0,
            skipped: 0,
            copied_keys: Vec::new(),
        }
    );
    assert_eq!(
        reloaded.read("device/v2-registry-id/active-project", &v2, 2001).unwrap().value,
        None
    );

    // A second v2 device trying to claim the same legacy partition MUST be refused,
    // leaving its partition empty and the original claim intact.
    let v2_other = who("v2-second-id", "tab-2");
    let third = reloaded
        .migrate_legacy_device("legacy-browser-id", &v2_other, 3000)
        .expect_err("second v2 device claiming same legacy id must be refused");
    assert!(
        matches!(third, StoreError::AlreadyClaimed(_)),
        "expected AlreadyClaimed, got {third:?}"
    );
    assert_eq!(
        reloaded.read("device/v2-second-id/active-project", &v2_other, 3001).unwrap().value,
        None
    );
    let disk_after = on_disk(&file);
    assert_eq!(
        disk_after["host"]["migratedDevicePartitions"]["legacy-browser-id"],
        json!({ "toDeviceId": "v2-registry-id", "atMs": 1000 })
    );

    cleanup(&dir);
}

#[test]
fn partition_budget_overflow_rolls_back_atomically_without_recording_marker() {
    let dir = tempdir_like("device-migration-budget");
    let file = dir.join("store.json");
    let policy = StorePolicy {
        partition_gc_age_secs: u64::MAX,
        partition_byte_budget: 240,
    };
    let store = open_with(&file, policy);
    let legacy = who("legacy-id", "tab-1");
    let v2 = who("v2-id", "tab-2");

    put(&store, "device/legacy-id/k1", json!("a".repeat(80)), &legacy);
    put(&store, "device/v2-id/existing", json!("b".repeat(120)), &v2);

    let err = store
        .migrate_legacy_device("legacy-id", &v2, 500)
        .expect_err("combined partition exceeds budget");
    assert!(matches!(err, StoreError::PartitionFull { .. }), "got {err:?}");

    // Store state and marker must be completely untouched.
    assert_eq!(store.read("device/v2-id/k1", &v2, 501).unwrap().value, None);
    let disk = on_disk(&file);
    assert!(disk["host"].get("migratedDevicePartitions").is_none());

    cleanup(&dir);
}

#[test]
fn rejects_invalid_legacy_device_ids() {
    let dir = tempdir_like("device-migration-invalid");
    let file = dir.join("store.json");
    let store = open(&file);
    let v2 = who("v2-id", "tab-1");

    for bad in ["", "a/b", "bad\nid", &"x".repeat(crate::web::ws::MAX_CLIENT_ID_LEN + 1)] {
        let err = store
            .migrate_legacy_device(bad, &v2, 10)
            .expect_err(&format!("must reject {bad:?}"));
        assert!(matches!(err, StoreError::Invalid(_)), "for {bad:?} got {err:?}");
    }

    cleanup(&dir);
}
