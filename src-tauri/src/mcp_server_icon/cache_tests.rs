use std::fs;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use parking_lot::Mutex;

use super::cache::{key, IconStore, FAILED_TTL, FRESH_TTL};
use super::sources::IconInput;
use super::{IconThemePreference, McpServerIcon, McpServerIconSource};

const DAY: Duration = Duration::from_secs(24 * 60 * 60);

fn icon() -> McpServerIcon {
    McpServerIcon {
        data_uri: "data:image/png;base64,iVBORw0KGgo=".to_string(),
        source: McpServerIconSource::Origin,
    }
}

/// A store whose clock the test moves.
fn store(dir: Option<std::path::PathBuf>) -> (IconStore, Arc<Mutex<SystemTime>>) {
    let now = Arc::new(Mutex::new(SystemTime::now()));
    let clock = Arc::clone(&now);
    (IconStore::new(dir, Arc::new(move || *clock.lock())), now)
}

#[test]
fn a_found_icon_stays_fresh_for_a_week_and_a_miss_for_a_day() {
    let (store, now) = store(None);
    store.put("found", Some(icon()));
    store.put("missed", None);
    assert_eq!(store.get("found"), Some(Some(icon())));
    assert_eq!(store.get("missed"), Some(None));

    *now.lock() += FAILED_TTL + Duration::from_secs(1);
    assert_eq!(store.get("found"), Some(Some(icon())));
    assert_eq!(store.get("missed"), None, "a miss is retried after a day");

    *now.lock() += FRESH_TTL;
    assert_eq!(
        store.get("found"),
        None,
        "a found icon is refreshed after a week"
    );
}

#[test]
fn entries_survive_a_restart_on_disk() {
    let dir = tempfile::tempdir().unwrap();
    let (first, _) = store(Some(dir.path().to_path_buf()));
    first.put("abc", Some(icon()));
    drop(first);
    let (second, _) = store(Some(dir.path().to_path_buf()));
    assert_eq!(second.get("abc"), Some(Some(icon())));
    assert!(dir.path().join("abc.json").exists());
}

#[test]
fn a_file_from_another_format_is_ignored() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("abc.json"),
        r#"{"magic":"something-else","at":4102444800,"icon":null}"#,
    )
    .unwrap();
    let (store, _) = store(Some(dir.path().to_path_buf()));
    assert_eq!(store.get("abc"), None);
    fs::write(dir.path().join("def.json"), "not json").unwrap();
    assert_eq!(store.get("def"), None);
}

#[test]
fn prune_removes_files_untouched_for_a_month() {
    let dir = tempfile::tempdir().unwrap();
    let (store, _) = store(Some(dir.path().to_path_buf()));
    store.put("old", Some(icon()));
    store.put("new", Some(icon()));
    let old = dir.path().join("old.json");
    fs::File::options()
        .write(true)
        .open(&old)
        .unwrap()
        .set_modified(SystemTime::now() - 31 * DAY)
        .unwrap();
    fs::write(dir.path().join("notes.txt"), "kept").unwrap();
    store.prune();
    assert!(!old.exists());
    assert!(dir.path().join("new.json").exists());
    assert!(dir.path().join("notes.txt").exists());
}

#[test]
fn the_key_changes_with_every_lookup_fact_and_names_nothing() {
    let base = |url: &str, theme| IconInput::new(Some("http"), Some(url), None, None, theme);
    let a = key(&base(
        "https://mcp.example.com/mcp",
        IconThemePreference::Dark,
    ));
    assert_eq!(a.len(), 64);
    assert!(a.chars().all(|c| c.is_ascii_hexdigit()));
    assert_eq!(
        a,
        key(&base(
            "https://mcp.example.com/other?token=x",
            IconThemePreference::Dark
        )),
        "only the host counts"
    );
    assert_ne!(
        a,
        key(&base(
            "https://mcp.example.com/mcp",
            IconThemePreference::Light
        ))
    );
    assert_ne!(
        a,
        key(&base(
            "https://mcp.other.com/mcp",
            IconThemePreference::Dark
        ))
    );
}
