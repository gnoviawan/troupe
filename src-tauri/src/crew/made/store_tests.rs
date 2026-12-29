#![allow(clippy::unwrap_used)]
//! Which rows are kept and sent, and what becomes of a file that is of no use.

use std::fs;

use troupe_protocol::ws::{CrewNoteBy, CrewNoteFrom};

use super::super::record::Many;
use super::*;
use crate::crew::remembered::plain;
use crate::crew::CrewStore;

/// Makes `count` rows of `member`, each with a folder of the name `below`.
fn rows(store: &CrewStore, member: &str, count: usize, below: &str) {
    let hire = (member.to_string(), 1);
    let made = (0..count).map(|n| Record {
        id: format!("{member}-{n}"),
        rev: 0,
        member_id: member.to_string(),
        hire: 1,
        from: CrewNoteFrom {
            chat_id: Some(member.to_string()),
            ..plain(CrewNoteBy::Member, 0)
        },
        group: None,
        request: None,
        what: What::Folder {
            below: below.to_string(),
            state: CrewMadeState::Here,
            many: Many {
                count: 4,
                size: 4,
                files: Vec::new(),
            },
        },
    });
    let home = home_of(store.homes(), &store.state(), &hire);
    store.made.commit(None, |held| {
        held.is_at(hire, home);
        held.records.extend(made);
        held.prune();
        Vec::new()
    });
}

fn sent(store: &CrewStore) -> CrewMade {
    serde_json::from_value(store.made.value()).unwrap()
}

fn count(made: &CrewMade, member: &str) -> usize {
    let rows = made.files.iter();
    rows.filter(|row| row.member_id == member).count()
}

/// Bima makes twenty files an hour, and Ana one a week.
#[test]
fn who_makes_much_leaves_the_rows_of_the_others() {
    let dir = tempfile::tempdir().unwrap();
    let store = CrewStore::open(dir.path());
    rows(&store, "ana", 5, "June");
    rows(&store, "bima", MAX_OF_MEMBER + 50, "June");
    let made = sent(&store);
    assert_eq!(count(&made, "ana"), 5);
    assert_eq!(count(&made, "bima"), MAX_OF_MEMBER);
    let last = made.files.last().unwrap();
    assert_eq!(last.id, format!("bima-{}", MAX_OF_MEMBER + 49));
    assert_eq!(sent(&CrewStore::open(dir.path())).files, made.files);
}

/// Read from the right, `offer[mark]fdp.exe` looks like a PDF.
#[test]
fn a_name_has_no_marks_that_nobody_sees() {
    let dir = tempfile::tempdir().unwrap();
    let store = CrewStore::open(dir.path());
    rows(&store, "bima", 1, "June/offer\u{202e}fdp.exe");
    assert_eq!(sent(&store).files[0].name, "offerfdp.exe");
}

#[test]
fn a_watcher_gets_the_newest_rows_and_some_of_each_member() {
    let dir = tempfile::tempdir().unwrap();
    let store = CrewStore::open(dir.path());
    let members = ["ana", "bima", "citra", "dewi", "eka"];
    for member in members {
        rows(&store, member, 100, "June");
    }
    let made = sent(&store);
    assert_eq!(made.files.len(), MAX_SENT);
    let counts = members.map(|member| count(&made, member));
    assert_eq!(counts, [40, 40, 40, 80, 100]);
    let revs: Vec<u64> = made.files.iter().map(|row| row.rev).collect();
    assert!(revs.is_sorted(), "the oldest first");
}

#[test]
fn the_file_never_grows_without_an_end() {
    let dir = tempfile::tempdir().unwrap();
    let store = CrewStore::open(dir.path());
    rows(&store, "bima", 100, &"a".repeat(20_000));
    let made = sent(&store);
    assert!((40..60).contains(&made.files.len()), "{}", made.files.len());
    assert_eq!(made.files.last().unwrap().id, "bima-99");
    let saved = fs::metadata(dir.path().join(FILE_NAME)).unwrap().len();
    assert!(saved < MAX_SAVED as u64 + 1_000, "{saved}");
}

#[test]
fn a_row_that_falls_out_still_says_for_whom_its_files_were() {
    let dir = tempfile::tempdir().unwrap();
    let store = CrewStore::open(dir.path());
    rows(&store, "bima", 1, "Books");
    let home = home_of(store.homes(), &store.state(), &("bima".to_string(), 1));
    let year = home.join("Books/year.txt");
    assert!(!store.made.keeps(&year));
    // Of a group that nobody knows any more, which counts as one that kept to
    // itself.
    store.made.commit(None, |held| {
        held.records[0].group = Some("books".to_string());
        Vec::new()
    });
    assert!(store.made.keeps(&year));
    rows(&store, "bima", MAX_OF_MEMBER, "June");
    assert!(sent(&store).files.iter().all(|row| row.name == "June"));
    assert!(store.made.keeps(&year));
    assert!(!store.made.keeps(&home.join("June/menu.txt")));
}

#[test]
fn a_damaged_file_is_copied_aside_and_the_rows_start_anew() {
    for damaged in ["{\"version\":1,\"rec", "[]", "{\"version\":0}", ""] {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join(FILE_NAME), damaged).unwrap();
        let store = CrewStore::open(dir.path());
        assert!(sent(&store).files.is_empty());
        let names = fs::read_dir(dir.path()).unwrap().flatten();
        let copy = names
            .map(|entry| entry.path())
            .find(|path| path.to_string_lossy().contains("crew-made.json.corrupt"));
        assert_eq!(fs::read_to_string(copy.unwrap()).unwrap(), damaged);
        rows(&store, "bima", 1, "June");
        let again = CrewStore::open(dir.path());
        assert_eq!(sent(&again).files.len(), 1, "{damaged}");
    }
}

#[test]
fn a_file_of_a_newer_troupe_stays_as_it_is() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(FILE_NAME);
    let newer = r#"{"version":2,"records":{"by":"day"}}"#;
    fs::write(&path, newer).unwrap();
    let store = CrewStore::open(dir.path());
    rows(&store, "bima", 1, "June");
    assert_eq!(sent(&store).files.len(), 1);
    assert_eq!(fs::read_to_string(&path).unwrap(), newer);
}

/// The name of a member is that of a folder too.
#[test]
fn a_row_of_somebody_who_can_be_no_member_is_left_out() {
    let dir = tempfile::tempdir().unwrap();
    rows(&CrewStore::open(dir.path()), "bima", 1, "June");
    let path = dir.path().join(FILE_NAME);
    let saved = fs::read_to_string(&path).unwrap();
    let is = r#""memberId":"bima""#;
    assert!(saved.contains(is));
    fs::write(&path, saved.replace(is, r#""memberId":"../bima""#)).unwrap();
    assert!(sent(&CrewStore::open(dir.path())).files.is_empty());
}
