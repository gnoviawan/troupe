#![allow(clippy::unwrap_used, clippy::expect_used)]
use serde_json::json;

use super::*;

/// A crew with these groups, each with whether it keeps to itself.
fn crew(groups: &[(&str, bool)]) -> CrewState {
    let groups = groups.iter().map(
        |(id, keeps)| json!({ "id": id, "name": id, "members": ["ana"], "keepsToItself": keeps }),
    );
    let groups: Vec<_> = groups.collect();
    serde_json::from_value(json!({ "version": 1, "groups": groups })).unwrap()
}

fn group(id: &str) -> Place {
    Place::Group { id: id.into() }
}

/// Where what was learned in `learned_in` may be told: in the member's own
/// chat, in `board`, and in `shop`.
fn told(groups: &Groups, learned_in: &[&str]) -> [bool; 3] {
    let learned_in: Vec<String> = learned_in.iter().map(ToString::to_string).collect();
    [Place::Personal, group("board"), group("shop")]
        .map(|place| groups.may_tell(&learned_in, &place))
}

#[test]
fn what_is_learned_in_a_group_that_keeps_to_itself_is_told_there_alone() {
    let mut groups = Groups::default();
    groups.follow(&crew(&[("board", true), ("shop", false), ("law", true)]));
    assert_eq!(told(&groups, &[]), [true, true, true]);
    assert_eq!(told(&groups, &["shop"]), [true, true, true]);
    assert_eq!(told(&groups, &["board"]), [false, true, false]);
    assert_eq!(told(&groups, &["board", "shop"]), [false, true, false]);
    assert_eq!(told(&groups, &["board", "law"]), [false, false, false]);

    groups.follow(&crew(&[("board", false), ("shop", true)]));
    assert_eq!(told(&groups, &["board"]), [true, true, true]);
    assert_eq!(told(&groups, &["shop"]), [false, false, true]);
}

/// An older Troupe reads it too, and drops an id that is none.
#[test]
fn what_is_left_of_a_group_gets_an_id_of_its_own() {
    for id in ["board", &"b".repeat(MAX_ID_CHARS), &"ab-".repeat(20)] {
        let new = Retired::new(id).now;
        crate::crew::model::validate_slug("group", &new).unwrap();
        assert!(new.starts_with(&id[..5]));
        assert_ne!(new, Retired::new(id).now, "each time another one");
    }
}

#[test]
fn a_deleted_group_stays_as_open_as_it_was() {
    let mut groups = Groups::default();
    groups.follow(&crew(&[("board", true), ("shop", false)]));
    groups.follow(&crew(&[]));
    // A host that started again.
    let saved = serde_json::to_string(&groups).unwrap();
    let mut groups: Groups = serde_json::from_str(&saved).unwrap();
    groups.follow(&crew(&[]));
    assert_eq!(told(&groups, &["shop"]), [true, true, true]);
    assert!(!told(&groups, &["board"])[0]);
    assert!(!told(&groups, &["nobody knows it"])[0]);
}
