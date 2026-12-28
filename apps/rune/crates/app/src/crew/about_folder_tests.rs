use serde_json::json;

use super::{Folder, summary};
use crate::State;

const HOME: &str = "/data/crew/mia";
const DAY: f64 = 86_400_000.0;

fn file(name: &str, changed: f64) -> serde_json::Value {
    json!({"name": name, "path": format!("{HOME}/{name}"), "type": "file", "size": 1, "modifiedAt": changed})
}

fn read(listing: &serde_json::Value) -> State {
    let mut s = State::default();
    s.crew_ui.folder = Folder { path: Some(HOME.into()), asked: true, entries: None };
    s.crew_folder_read(HOME, Ok(listing.clone()));
    s
}

#[test]
fn the_job_and_the_memory_are_not_files_a_member_made() {
    let now = crate::ids::now_ms();
    let s = read(&json!([file("ROLE.md", now), file("MEMORY.md", now), file(".DS_Store", now)]));
    let entries = s.crew_ui.folder.of(HOME).expect("it was read");
    assert!(entries.is_empty());
    assert_eq!(summary(entries, now), "No files yet");
}

#[test]
fn a_folder_says_how_much_is_in_it_and_when_it_changed() {
    let now = crate::ids::now_ms();
    let folder = json!({"name": "Photos", "path": format!("{HOME}/Photos"), "type": "directory", "modifiedAt": now - 40.0 * DAY});
    let s = read(&json!([file("old.csv", now - 30.0 * DAY), file("new.csv", now), folder]));
    let entries = s.crew_ui.folder.of(HOME).expect("it was read");
    assert_eq!(entries.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), ["new.csv", "old.csv", "Photos"]);
    assert_eq!(summary(entries, now), "2 files, 1 folder · changed today");
}

#[test]
fn a_time_nobody_knows_is_left_out() {
    let s = read(&json!([file("a.csv", 0.0)]));
    assert_eq!(summary(s.crew_ui.folder.of(HOME).expect("it was read"), crate::ids::now_ms()), "1 file");
}

#[test]
fn a_folder_of_somebody_else_says_nothing() {
    let mut s = read(&json!([file("a.csv", 1.0)]));
    assert!(s.crew_ui.folder.of("/data/crew/leo").is_none());
    s.crew_folder_read("/data/crew/leo", Ok(json!([])));
    assert_eq!(s.crew_ui.folder.of(HOME).map(<[_]>::len), Some(1), "a late answer changes nothing");
}

#[test]
fn a_day_long_ago_is_said_with_the_day_first() {
    // Noon in UTC on 28 December 2026.
    let now = 1_798_459_200_000.0;
    assert_eq!(super::changed_words(now - 20.0 * DAY, now).as_deref(), Some("changed 8 Dec"));
}
