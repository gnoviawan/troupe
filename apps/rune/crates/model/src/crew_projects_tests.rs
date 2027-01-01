use serde_json::json;

use super::*;
use crate::crew::State;

fn list(ids: &[&str]) -> Vec<String> {
    ids.iter().map(|id| (*id).to_owned()).collect()
}

#[test]
fn the_view_says_which_projects_and_whether_it_keeps_any() {
    let mut crew = State::default();
    for (view, taken, picked) in [
        (json!({"members": []}), false, &[][..]),
        (json!({"members": [], "takesProjects": true, "projects": ["shop", "labels"]}), true, &["shop", "labels"]),
        (json!({"members": [], "takesProjects": true, "projects": ["shop", 7]}), true, &["shop"]),
        (json!({"members": [], "takesProjects": true, "takesFolders": true}), true, &[]),
    ] {
        crew.apply_watch(view).expect("a view");
        assert_eq!((crew.takes.projects.taken, crew.takes.projects.picked.clone()), (taken, list(picked)));
    }
    assert!(crew.takes.folders, "the rest of the view is read beside them");
}

#[test]
fn a_change_is_done_on_the_list_as_it_is_now() {
    let have = list(&["shop", "labels", "books"]);
    let add = Change::Add(list(&["labels", "menu"]));
    let take = Change::Take { id: "labels".into(), at: 1 };
    let back = Change::Back { id: "labels".into(), at: 1 };
    assert_eq!(after(&have, [&add]), list(&["shop", "labels", "books", "menu"]), "nothing is there twice");
    assert_eq!(after(&have, [&take]), list(&["shop", "books"]));
    assert_eq!(after(&have, [&take, &back]), have, "it comes back to its place");
    // Another device took all the others away in between.
    assert_eq!(after(&[], [&back]), list(&["labels"]));
    assert_eq!(after(&have, [&back]), have);
}

#[test]
fn a_chat_that_waits_is_said_first_and_nothing_is_said_of_none() {
    let words = |needs_you, at_work| GoesOn { needs_you, at_work }.words();
    assert_eq!(words(0, 0), None);
    assert_eq!(words(1, 0).as_deref(), Some("1 chat needs you"));
    assert_eq!(words(0, 1).as_deref(), Some("1 chat at work"));
    assert_eq!(words(2, 3).as_deref(), Some("2 chats need you · 3 at work"));
}

#[test]
fn what_it_means_names_those_who_do_not_ask() {
    assert_eq!(what_it_means(&[], false), "Your crew can read there, and asks you before it changes a file.");
    for (who, named) in [(&["Mia"][..], "Mia may"), (&["Mia", "Shop team"], "Mia and Shop team may"), (&["Mia", "Leo", "Raka"], "3 of them may")] {
        let said = what_it_means(who, false);
        assert!(said.contains(&format!("{named} change a file there without asking, the others ask you first.")), "{said}");
    }
    assert!(!what_it_means(&["Mia"], true).contains("asks you"), "nobody is left who asks");
}

#[test]
fn what_was_put_away_on_today_stays_away_after_a_reload() {
    let mut crew = State { projects_put_away: true, ..State::default() };
    let saved = serde_json::to_value(crew.record()).expect("a record");
    crew = State::default();
    crew.hydrate(serde_json::from_value(saved).expect("the same"));
    assert!(crew.projects_put_away);
}
