//! What a person does to the folders of a teammate, and what comes of it.

use client::link::Status;

use super::*;
use crate::crew;
use crate::crew_routines_tests::{answer, calls};

const ADD: &str = "crew_folder_add";
const REMOVE: &str = "crew_folder_remove";
const LEFT: &str = "Mia no longer looks there";

fn folder(id: &str) -> Value {
    json!({"id": id, "path": format!("/Users/dina/{id}"), "name": id, "addedAt": 1})
}

fn view(s: &State, ids: &[&str]) -> Value {
    let mut members = json!(s.crew.members);
    for member in members.as_array_mut().expect("members") {
        if member["id"] == "mia" {
            member["folders"] = ids.iter().map(|id| folder(id)).collect();
        }
    }
    json!({"members": members, "takesFolders": true})
}

/// Mia's Job tab, with these folders.
fn about(ids: &[&str]) -> State {
    let mut s = State::default();
    crew::simple_scene(&mut s);
    s.session.status = Status::Live;
    s.crew.host = Some(s.crew_computer());
    let view = view(&s, ids);
    s.crew_watched(view);
    s.open_crew_about("mia");
    s
}

fn list(ids: &[&str], folder_id: Option<&str>) -> Value {
    let mut out = json!({"memberId": "mia", "folders": ids.iter().map(|id| folder(id)).collect::<Vec<_>>()});
    if let Some(id) = folder_id {
        out["folderId"] = json!(id);
    }
    out
}

fn shown(s: &State) -> Vec<String> {
    s.folders_of("mia").into_iter().map(|folder| folder.id).collect()
}

fn sent(s: &State, kind: &str) -> Vec<Value> {
    calls(s, kind).into_iter().map(|(_, payload, _)| payload).collect()
}

fn why(s: &State) -> Option<&str> {
    s.crew_ui.folders.refused("mia").map(|refused| refused.words.as_str())
}

fn title(s: &State) -> String {
    s.toasts.visible().last().expect("a notice").title.clone()
}

/// Presses the button of the newest notice.
fn press(s: &mut State, button: &str) {
    let toast = s.toasts.visible().last().expect("a notice");
    assert_eq!(toast.action.as_deref(), Some(button));
    let id = toast.id;
    s.run_folder_undo(id);
}

#[test]
fn a_picked_folder_is_theirs_once_the_computer_says_so() {
    let mut s = about(&["a"]);
    s.teammate_folder_picked("mia", None, "/Users/dina/b");
    assert_eq!(sent(&s, ADD), [json!({"memberId": "mia", "path": "/Users/dina/b"})]);
    assert_eq!(shown(&s), ["a"]);
    assert_eq!(s.folder_coming("mia").map(|coming| coming.path), Some("/Users/dina/b"));
    s.teammate_folder_picked("mia", None, "/Users/dina/c");
    assert_eq!(sent(&s, ADD).len(), 1, "one at a time");

    answer(&mut s, ADD, Ok(list(&["a", "b"], Some("b"))));
    assert_eq!(shown(&s), ["a", "b"]);
    assert!(s.folder_coming("mia").is_none() && !s.crew_ui.folders.found("mia", "b"));
}

#[test]
fn a_list_that_is_faster_than_the_answer_shows_the_folder_once() {
    let mut s = about(&["a"]);
    s.teammate_folder_picked("mia", None, "/Users/dina/b");
    let view = view(&s, &["a", "b"]);
    s.crew_watched(view);
    assert_eq!(shown(&s), ["a", "b"]);
    assert!(s.folder_coming("mia").is_none());
}

#[test]
fn a_folder_they_had_is_pointed_at() {
    let mut s = about(&["a", "b"]);
    s.teammate_folder_picked("mia", None, "/Users/dina/b");
    answer(&mut s, ADD, Ok(list(&["a", "b"], Some("b"))));
    assert!(s.crew_ui.folders.found("mia", "b") && !s.crew_ui.folders.found("mia", "a"));
    s.open_crew_about("mia");
    assert!(!s.crew_ui.folders.found("mia", "b"), "only until the page is opened again");
}

#[test]
fn a_refusal_stands_at_the_row_in_the_computers_words() {
    const HOST: &str = "That is everything on this computer. Pick one folder inside it.";
    let mut s = about(&["a"]);
    s.teammate_folder_picked("mia", None, "/");
    answer(&mut s, ADD, Err(("CREW_FOLDER_EVERYTHING", HOST)));
    assert_eq!((why(&s), shown(&s)), (Some(HOST), vec!["a".to_owned()]));
    assert!(s.toasts.visible().is_empty(), "it is said once");
    s.crew_ui.folders.put_away();
    assert_eq!(why(&s), None);

    // The page is closed by the time the answer comes.
    s.teammate_folder_picked("mia", None, "/Users/dina/Keys");
    s.close_crew_about();
    answer(&mut s, ADD, Err(("CREW_FOLDER_CLOSED", "Pick another one.")));
    assert_eq!((why(&s), title(&s)), (None, "Keys wasn't added".to_owned()));
}

#[test]
fn words_that_are_for_the_log_are_not_for_the_person() {
    for (code, words) in [("VALIDATION_ERROR", "That didn't work. Try again."), ("not_found", "That didn't work. Try again."), (CLOSED, super::super::rooms::NOT_ANSWERED)] {
        let mut s = about(&["a"]);
        s.teammate_folder_picked("mia", None, "/Users/dina/b");
        answer(&mut s, ADD, Err((code, "path must be absolute")));
        assert_eq!(why(&s), Some(words), "{code}");
    }
}

#[test]
fn a_folder_that_came_after_a_lost_link_takes_the_words_away() {
    let mut s = about(&["a"]);
    s.teammate_folder_picked("mia", None, "/Users/dina/b");
    answer(&mut s, ADD, Err((CLOSED, "")));
    assert!(why(&s).is_some());
    let view = view(&s, &["a", "b"]);
    s.crew_watched(view);
    assert_eq!((why(&s), shown(&s)), (None, vec!["a".to_owned(), "b".to_owned()]));
}

#[test]
fn choose_again_takes_the_place_of_the_one_that_is_gone() {
    let mut s = about(&["a", "b"]);
    s.teammate_folder_picked("mia", Some("a".into()), "/Users/dina/c");
    assert_eq!(sent(&s, ADD), [json!({"memberId": "mia", "path": "/Users/dina/c", "insteadOf": "a"})]);
    assert_eq!(s.folder_coming("mia").and_then(|coming| coming.at), Some("a"));
    answer(&mut s, ADD, Err(("CREW_FOLDER_NOT_OPENED", "This computer does not let Troupe open this folder.")));
    let refused = s.crew_ui.folders.refused("mia").expect("the words");
    assert_eq!((refused.at.as_deref(), shown(&s)), (Some("a"), vec!["a".to_owned(), "b".to_owned()]));
}

#[test]
fn a_folder_that_is_taken_away_goes_at_once_and_comes_back() {
    let mut s = about(&["a", "b"]);
    s.take_folder_away("mia", "a");
    assert_eq!(sent(&s, REMOVE), [json!({"memberId": "mia", "folderId": "a"})]);
    assert_eq!(shown(&s), ["b"]);
    assert!(s.toasts.visible().is_empty(), "nothing is said before the computer has done it");
    answer(&mut s, REMOVE, Ok(list(&["b"], None)));
    assert_eq!(title(&s), LEFT);

    press(&mut s, "Undo");
    assert_eq!(sent(&s, REMOVE)[1], json!({"memberId": "mia", "folderId": "a", "undone": true}));
    answer(&mut s, REMOVE, Ok(list(&["a", "b"], Some("a"))));
    assert_eq!(shown(&s), ["a", "b"]);
}

#[test]
fn undo_gives_the_folder_again_when_the_computer_forgot_it() {
    let mut s = about(&["a"]);
    s.take_folder_away("mia", "a");
    answer(&mut s, REMOVE, Ok(list(&[], None)));
    press(&mut s, "Undo");
    answer(&mut s, REMOVE, Err(("not_found", "unknown folder")));
    assert_eq!(sent(&s, ADD), [json!({"memberId": "mia", "path": "/Users/dina/a"})]);
}

#[test]
fn undo_waits_for_room_when_a_fifth_came_meanwhile() {
    let mut s = about(&["a"]);
    s.take_folder_away("mia", "a");
    answer(&mut s, REMOVE, Ok(list(&[], None)));
    press(&mut s, "Undo");
    answer(&mut s, REMOVE, Err(("CREW_FOLDER_LIMIT", folders::FULL)));
    let toast = s.toasts.visible().last().expect("a notice").clone();
    assert_eq!((toast.title.as_str(), toast.description.as_deref()), (NOT_BACK, Some(folders::FULL)));
    press(&mut s, "Try again");
    assert_eq!(sent(&s, REMOVE).len(), 3);
}

#[test]
fn a_folder_that_could_not_be_taken_away_is_back_with_the_reason() {
    let mut s = about(&["a"]);
    s.take_folder_away("mia", "a");
    answer(&mut s, REMOVE, Err(("CREW_WRITE_FAILED", "disk")));
    assert_eq!(shown(&s), ["a"]);
    assert_eq!(why(&s), Some("Your computer couldn't save it. Its disk may be full."));
}

#[test]
fn a_device_that_may_not_approve_takes_away_for_good() {
    let mut s = about(&["a"]);
    assert_eq!(s.folders_from_elsewhere(), None);
    s.teammate_folder_picked("mia", None, "/Users/dina/b");
    answer(&mut s, ADD, Err((APPROVE_NOT_ALLOWED, "no")));
    assert_eq!((why(&s), s.folders_from_elsewhere()), (Some(CANNOT_APPROVE), Some(CANNOT_APPROVE)));

    s.take_folder_away("mia", "a");
    answer(&mut s, REMOVE, Ok(list(&[], None)));
    let toast = s.toasts.visible().last().expect("a notice").clone();
    assert_eq!((toast.title.as_str(), toast.action), (LEFT, None));

    s.device_trust.list.current_device_access = Some(DeviceAccess::ViewOnly);
    assert_eq!(s.folders_from_elsewhere(), Some(ONLY_WATCHES));
    assert!(s.folders_locked());
}

#[test]
fn the_folders_of_a_hire_go_out_one_after_the_other() {
    let mut s = about(&[]);
    s.close_crew_about();
    s.folders_after_hire("mia", vec!["/Users/dina/a".into(), "/Users/dina/b".into()]);
    assert_eq!(sent(&s, ADD).len(), 1);
    answer(&mut s, ADD, Err((CLOSED, "")));
    assert_eq!(sent(&s, ADD).len(), 1, "there is no link to send it on");
    assert!(s.toasts.visible().is_empty() && s.crew_ui.folders.unanswered());

    let again = view(&s, &[]);
    s.crew_watched(again);
    assert_eq!(sent(&s, ADD).len(), 2);
    let first = sent(&s, ADD)[1]["path"].as_str().expect("a path").rsplit('/').next().expect("a name").to_owned();
    answer(&mut s, ADD, Ok(list(&[first.as_str()], Some(first.as_str()))));
    let paths: std::collections::BTreeSet<String> = sent(&s, ADD).iter().map(|sent| sent["path"].to_string()).collect();
    assert_eq!((sent(&s, ADD).len(), paths.len()), (3, 2), "both, and the first of them twice");
    answer(&mut s, ADD, Err(("CREW_FOLDER_NOT_THERE", "This folder is not there right now.")));
    assert!(title(&s).ends_with("wasn't added"));
    assert!(!s.crew_ui.folders.unanswered());
}

#[test]
fn a_project_that_is_taken_away_can_come_back() {
    let mut s = about(&[]);
    for mia in s.crew.members.iter_mut().filter(|m| m.id == "mia") {
        mia.rest.insert("worksIn".into(), json!(["shop"]));
    }
    s.take_project_away("mia", "shop");
    crate::crew_about_tests::settle_last_upsert(&mut s);
    assert_eq!(title(&s), LEFT);
    press(&mut s, "Undo");
    let last = crate::crew_about_tests::upserts(&s).pop().expect("a change");
    assert_eq!(last["member"]["worksIn"], json!(["shop"]));
}

#[test]
fn another_computer_gets_nothing_of_it() {
    let mut s = about(&["a"]);
    s.take_folder_away("mia", "a");
    answer(&mut s, REMOVE, Ok(list(&[], None)));
    let toast = s.toasts.visible().last().expect("a notice").id;
    s.open_picker(PickFor::TeammateFolder { member: "mia".into(), instead: None });
    s.leave_crew();
    assert!(!s.toasts.contains(toast) && !s.overlays.is_open(PICKER));
}
