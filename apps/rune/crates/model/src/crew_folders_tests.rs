use serde_json::json;

use super::*;

fn member(folders: Value) -> CrewMemberView {
    serde_json::from_value(json!({"id": "bima", "name": "Bima", "folders": folders})).expect("a member")
}

fn folder(id: &str) -> Value {
    json!({"id": id, "path": format!("/Users/dina/Documents/{id}"), "name": id, "addedAt": 5})
}

#[test]
fn a_folder_this_build_cannot_read_hides_no_other() {
    let gone = json!({"id": "b", "path": "/b", "name": "b", "addedAt": 5, "missing": true, "later": 1});
    let bima = member(json!([folder("a"), {"id": "x"}, gone]));
    let seen: Vec<(String, bool)> = folders(&bima).into_iter().map(|f| (f.id, f.missing)).collect();
    assert_eq!(seen, [("a".to_owned(), false), ("b".to_owned(), true)]);
    let none: CrewMemberView = serde_json::from_value(json!({"id": "bima", "name": "Bima"})).expect("a member");
    assert!(folders(&none).is_empty());
}

#[test]
fn the_list_of_a_reply_takes_the_place_of_the_old_one() {
    let mut bima = member(json!([folder("a"), folder("b")]));
    let left = folders(&bima).split_off(1);
    set_folders(&mut bima, &left);
    assert_eq!(folders(&bima), left);
}

#[test]
fn a_path_starts_at_the_persons_home() {
    for path in ["/Users/dina/Documents/Invoices 2026", "/home/dina/Documents/Invoices 2026", r"C:\Users\dina\Documents\Invoices 2026"] {
        assert_eq!(short_path(path, 60), "Documents/Invoices 2026", "{path}");
    }
    assert_eq!(short_path("/srv/shop", 60), "/srv/shop");
    assert_eq!(short_path("/Users/dina", 60), "/Users/dina", "the home itself");
}

#[test]
fn a_long_path_loses_its_middle_and_never_its_end() {
    let long = "/Users/dina/Documents/Kopi Arunika/Bookkeeping/2026/Quarter four/Invoices to be paid";
    assert_eq!(short_path(long, 50), "Documents/Kopi Arunika/…/Invoices to be paid");
    assert_eq!(short_path(long, 34), "Documents/…/Invoices to be paid");
    assert_eq!(short_path(long, 10), "…/Invoices to be paid", "the last one is whole, whatever the room");
    assert_eq!(short_path("/srv/a-very-long-name-of-a-folder", 10), "…/a-very-long-name-of-a-folder");
}

#[test]
fn a_folder_is_called_by_its_last_name() {
    assert_eq!(folder_name("/Users/dina/Invoices 2026/"), "Invoices 2026");
    assert_eq!(folder_name(r"D:\Work\Shop"), "Shop");
    assert_eq!(folder_name("/"), "/");
}

#[test]
fn every_sentence_says_that_it_is_no_lock() {
    let lock = "This is no lock: for a job, Bima can read other files on this computer too.";
    for given in [false, true] {
        for changes in [FileChanges::AskedFirst, FileChanges::AsYouChose, FileChanges::Unasked] {
            let said = what_it_means("Bima", given, changes, "this computer");
            assert!(said.ends_with(lock), "{said}");
        }
    }
    assert_eq!(
        what_it_means("Bima", true, FileChanges::AskedFirst, "this computer"),
        format!("Bima knows these folders and looks there first. Bima still asks you before changing a file there. {lock}")
    );
    let chosen = what_it_means("Bima", true, FileChanges::AsYouChose, "this computer");
    assert!(chosen.contains("Bima changes files there without asking, as you chose.") && !chosen.contains("still asks"));
}

#[test]
fn an_older_host_does_not_say_that_it_takes_folders() {
    let mut crew = crate::crew::State::default();
    for (view, takes) in [(json!({"members": []}), false), (json!({"members": [], "takesFolders": true}), true), (json!({"members": []}), false)] {
        crew.apply_watch(view).expect("a view");
        assert_eq!(crew.takes.folders, takes);
    }
}
