#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;

#[test]
fn test_compare_versions() {
    assert_eq!(
        compare_versions("1.0.0", "1.0.0"),
        std::cmp::Ordering::Equal
    );
    assert_eq!(compare_versions("1.0.0", "1.0.1"), std::cmp::Ordering::Less);
    assert_eq!(
        compare_versions("1.0.1", "1.0.0"),
        std::cmp::Ordering::Greater
    );
    assert_eq!(
        compare_versions("1.2.0", "1.10.0"),
        std::cmp::Ordering::Less
    );
    assert_eq!(
        compare_versions("2.0.0", "1.9.9"),
        std::cmp::Ordering::Greater
    );
}

#[test]
fn test_version_to_parts() {
    assert_eq!(version_to_parts("1.2.3"), (1, 2, 3));
    assert_eq!(version_to_parts("0.0.0"), (0, 0, 0));
    assert_eq!(version_to_parts("2.10.5"), (2, 10, 5));
}

// ==================== settings.json read directly ====================

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

fn settings(dir: &std::path::Path) -> serde_json::Value {
    serde_json::from_slice(&std::fs::read(dir.join(SETTINGS_FILE)).unwrap()).unwrap()
}

fn counting(manager: &MigrationManager, version: &str, runs: &Arc<AtomicUsize>) {
    let runs = Arc::clone(runs);
    manager.register_migration(
        version.to_string(),
        format!("test migration {version}"),
        move || {
            runs.fetch_add(1, Ordering::SeqCst);
            Ok(())
        },
        None::<fn() -> Result<(), String>>,
    );
}

#[test]
fn startup_with_no_migrations_writes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let manager = MigrationManager::in_dir(dir.path());
    register_default_migrations(&manager);
    assert_eq!(run_startup_migrations(&manager), Ok(()));
    assert!(!dir.path().join(SETTINGS_FILE).exists());
    assert_eq!(
        manager.get_current_schema_version().data.as_deref(),
        Some("0.0.0")
    );
}

#[test]
fn a_migration_runs_once_and_is_recorded_beside_the_other_settings() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join(SETTINGS_FILE),
        r#"{"theme":"dark","schema-version":"0.9.0"}"#,
    )
    .unwrap();
    let runs = Arc::new(AtomicUsize::new(0));

    let manager = MigrationManager::in_dir(dir.path());
    counting(&manager, "0.5.0", &runs); // older than the stored version
    counting(&manager, "1.0.0", &runs);
    assert_eq!(run_startup_migrations(&manager), Ok(()));
    assert_eq!(runs.load(Ordering::SeqCst), 1);

    let stored = settings(dir.path());
    assert_eq!(stored["theme"], "dark");
    assert_eq!(stored["schema-version"], "1.0.0");
    let history = stored["migration-history"].as_array().unwrap();
    assert_eq!(history.len(), 1);
    assert_eq!(history[0]["version"], "1.0.0");
    assert_eq!(history[0]["success"], true);

    // A later start (a fresh manager on the same file) runs nothing again.
    let again = MigrationManager::in_dir(dir.path());
    counting(&again, "1.0.0", &runs);
    assert_eq!(run_startup_migrations(&again), Ok(()));
    assert_eq!(runs.load(Ordering::SeqCst), 1);
}

#[test]
fn a_failed_migration_stops_startup_and_keeps_the_schema_version() {
    let dir = tempfile::tempdir().unwrap();
    let manager = MigrationManager::in_dir(dir.path());
    manager.register_migration(
        "1.0.0".to_string(),
        "fails".to_string(),
        || Err("boom".to_string()),
        None::<fn() -> Result<(), String>>,
    );
    let failure = run_startup_migrations(&manager).unwrap_err();
    assert_eq!(
        failure,
        "Data migration startup failed:\nMigration 1.0.0 failed: boom"
    );
    assert_eq!(
        manager.get_current_schema_version().data.as_deref(),
        Some("0.0.0")
    );
}

#[test]
fn a_corrupt_history_stops_startup() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join(SETTINGS_FILE),
        r#"{"migration-history":42}"#,
    )
    .unwrap();
    let manager = MigrationManager::in_dir(dir.path());
    let failure = run_startup_migrations(&manager).unwrap_err();
    assert!(
        failure.starts_with("Data migration startup failed:\n"),
        "{failure}"
    );
}

#[test]
fn a_settings_file_that_is_not_json_is_an_empty_store_and_startup_continues() {
    // tauri-plugin-store ignores its load error and starts empty; so does the
    // desktop server.
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join(SETTINGS_FILE), "not json").unwrap();
    let manager = MigrationManager::in_dir(dir.path());
    register_default_migrations(&manager);
    assert_eq!(run_startup_migrations(&manager), Ok(()));
    assert_eq!(
        manager.get_current_schema_version().data.as_deref(),
        Some("0.0.0")
    );
    assert_eq!(
        std::fs::read_to_string(dir.path().join(SETTINGS_FILE)).unwrap(),
        "not json",
        "with nothing to migrate the file is left as it is"
    );
}

#[test]
fn a_migration_on_a_settings_file_that_is_not_json_runs_and_rewrites_it() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join(SETTINGS_FILE), "{ truncated").unwrap();
    let runs = Arc::new(AtomicUsize::new(0));
    let manager = MigrationManager::in_dir(dir.path());
    counting(&manager, "1.0.0", &runs);
    assert_eq!(run_startup_migrations(&manager), Ok(()));
    assert_eq!(runs.load(Ordering::SeqCst), 1);
    assert_eq!(settings(dir.path())["schema-version"], "1.0.0");
}

#[test]
fn a_history_stored_as_a_json_string_is_read() {
    let dir = tempfile::tempdir().unwrap();
    let history = r#"[{"version":"1.0.0","timestamp":"2026-01-01T00:00:00Z","success":true}]"#;
    std::fs::write(
        dir.path().join(SETTINGS_FILE),
        serde_json::to_vec(&serde_json::json!({ "migration-history": history })).unwrap(),
    )
    .unwrap();
    let runs = Arc::new(AtomicUsize::new(0));
    let manager = MigrationManager::in_dir(dir.path());
    counting(&manager, "1.0.0", &runs);
    assert_eq!(run_startup_migrations(&manager), Ok(()));
    assert_eq!(runs.load(Ordering::SeqCst), 0, "already in the history");
}
