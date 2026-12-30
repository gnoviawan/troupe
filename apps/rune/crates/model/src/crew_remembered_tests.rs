use serde_json::{Value, json};
use troupe_protocol::ws::{CrewNoteFrom, CrewRemembered};

use super::{Remembered, has_more, kept_origin, kept_words, line_words, origin_of_several, origin_words, several_words, whole_words};

fn change(id: &str, rev: u64, fields: Value) -> Value {
    let mut out = json!({
        "id": id, "rev": rev, "memberId": "raka", "kind": "added", "text": "Invoices go out on Fridays", "secret": false,
        "from": {"by": "member", "at": 1, "chatId": "chat", "turnId": "t1"}, "undone": false, "canUndo": true,
    });
    for (key, value) in fields.as_object().expect("fields") {
        out[key] = value.clone();
    }
    out
}

fn read(value: Value) -> CrewRemembered {
    serde_json::from_value(value).expect("a change")
}

fn of(rows: &[Value]) -> Remembered {
    let mut out = Remembered::default();
    assert!(out.replace(&json!({"changes": rows})));
    out
}

fn ids(found: &[&CrewRemembered]) -> Vec<String> {
    found.iter().map(|change| change.id.clone()).collect()
}

#[test]
fn a_host_that_does_not_know_the_scope_changes_nothing() {
    let mut had = of(&[change("a", 1, json!({}))]);
    assert!(!had.replace(&json!({"members": [], "groups": []})));
    assert!(had.get("a").is_some());
}

#[test]
fn a_kind_of_a_newer_host_is_left_out() {
    let had = of(&[change("a", 1, json!({"kind": "sorted"})), change("b", 2, json!({}))]);
    assert!(had.get("a").is_none() && had.get("b").is_some());
}

#[test]
fn the_newer_of_two_words_about_one_change_counts_in_either_order() {
    let mut had = of(&[change("a", 1, json!({}))]);
    let undone = change("a", 3, json!({"undone": true}));
    assert_eq!(had.add(&json!({"changes": [undone]})), ["raka"]);
    assert!(had.add(&json!({"changes": [change("a", 2, json!({}))]})).is_empty());
    assert!(had.get("a").is_some_and(|change| change.undone));
}

#[test]
fn a_change_stands_under_its_own_turn_and_what_looks_like_a_password_is_first() {
    let from = |turn: &str| json!({"by": "member", "at": 1, "chatId": "chat", "turnId": turn});
    let had = of(&[
        change("a", 1, json!({})),
        change("b", 2, json!({"secret": true, "text": null})),
        change("c", 3, json!({"from": from("t2")})),
        change("d", 4, json!({"from": {"by": "unclear", "at": 1}})),
        change("e", 5, json!({"from": {"by": "user", "at": 1}})),
    ]);
    assert_eq!(ids(&had.of_turn("chat", "t1", |_| false)), ["b", "a"]);
    assert_eq!(ids(&had.of_turn("chat", "t2", |_| false)), ["c"]);
    assert!(had.of_turn("another", "t1", |_| false).is_empty());
}

#[test]
fn work_that_went_on_stands_under_the_turn_it_goes_on_with_unless_it_has_a_place() {
    let had = of(&[change("a", 1, json!({"from": {"by": "member", "at": 1, "chatId": "chat", "turnId": "wake", "goesOnWith": "t1"}}))]);
    assert_eq!(ids(&had.of_turn("chat", "t1", |_| false)), ["a"]);
    assert!(had.of_turn("chat", "t1", |turn| turn == "wake").is_empty());
}

#[test]
fn every_change_is_told_the_same_way() {
    let of = |fields| line_words(&read(change("a", 1, fields)));
    assert_eq!(of(json!({})), "Remembered: “Invoices go out on Fridays”");
    assert_eq!(of(json!({"undone": true})), "Forgotten: “Invoices go out on Fridays”");
    assert_eq!(of(json!({"kind": "removed"})), "Forgot: “Invoices go out on Fridays”");
    assert_eq!(of(json!({"kind": "removed", "undone": true})), "Remembered again: “Invoices go out on Fridays”");
    assert_eq!(of(json!({"kind": "changed", "before": "On Mondays"})), "Changed a note: “Invoices go out on Fridays”");
    assert_eq!(of(json!({"kind": "changed", "before": "On Mondays", "undone": true})), "Changed back: “On Mondays”");
    assert_eq!(of(json!({"secret": true, "text": null})), "Remembered: a note that looks like a password");
}

#[test]
fn words_of_a_secret_are_not_shown_even_when_a_host_sends_them() {
    let secret = read(change("a", 1, json!({"secret": true})));
    assert!(!whole_words(&secret).contains("Invoices") && !has_more(&secret));
}

#[test]
fn a_long_note_is_cut_and_the_rest_is_a_press_away() {
    let long = "é".repeat(81);
    let cut = read(change("a", 1, json!({"text": long})));
    assert!(line_words(&cut).ends_with("é…”"));
    assert!(whole_words(&cut).contains(&long) && has_more(&cut));
    assert!(!has_more(&read(change("a", 1, json!({"text": "é".repeat(80)})))));
    assert!(has_more(&read(change("a", 1, json!({"kind": "changed", "before": "On Mondays"})))));
}

#[test]
fn several_changes_are_counted_by_note() {
    let rows = |fields: &[Value]| fields.iter().map(|f| read(change("a", 1, f.clone()))).collect::<Vec<_>>();
    let words = |fields: &[Value]| several_words(&rows(fields).iter().collect::<Vec<_>>());
    let added = |text: &str| json!({"text": text});
    let changed = |before: &str, text: &str| json!({"kind": "changed", "before": before, "text": text});
    let removed = |text: &str| json!({"kind": "removed", "text": text});
    let undone = |mut fields: Value| {
        fields["undone"] = json!(true);
        fields
    };
    assert_eq!(words(&[added("a"), added("b"), added("c")]), "Remembered 3 things");
    assert_eq!(words(&[added("a"), added("b"), removed("c")]), "Remembered 2 things, forgot\u{a0}1");
    assert_eq!(words(&[removed("a"), undone(added("b"))]), "Forgot 1 thing, took back\u{a0}1");
    assert_eq!(words(&[undone(added("a")), undone(removed("b"))]), "Took back 2 things");
    assert_eq!(words(&[changed("a", "b"), removed("c"), changed("d", "e"), removed("f")]), "Changed 2 notes, forgot\u{a0}2");

    // Three notes put into one, one at a time.
    let merged = [changed("a", "ab"), removed("b"), changed("ab", "abc"), removed("c")];
    assert_eq!(words(&merged), "Changed 1 note, forgot\u{a0}2");
    assert_eq!(words(&merged.map(undone)), "Took back 3 things");
    assert_eq!(words(&[changed("a", "b"), changed("b", "c"), removed("c")]), "Forgot 1 thing");
    assert_eq!(words(&[changed("a", "b"), undone(changed("b", "c"))]), "Changed 1 note, took back\u{a0}1");
    assert_eq!(words(&[added("a"), changed("a", "b")]), "Remembered 1 thing");
    // What may be a password has no words to tell it by.
    let secret = json!({"kind": "changed", "text": null, "secret": true});
    assert_eq!(words(&[secret.clone(), secret]), "Changed 2 notes");
}

#[test]
fn an_origin_is_said_only_when_it_is_known() {
    let of = |from: Value, group| origin_words(&serde_json::from_value::<CrewNoteFrom>(from).expect("an origin"), "Raka", group, "Tuesday");
    let place = |place: Value| json!({"by": "member", "at": 1, "chatId": "c", "place": place});
    let shop = place(json!({"kind": "group", "id": "shop-team"}));
    assert_eq!(of(shop.clone(), Some("Shop team")).as_deref(), Some("From Shop team, Tuesday"));
    assert_eq!(of(shop, None).as_deref(), Some("From a group that is gone, Tuesday"));
    assert_eq!(of(place(json!({"kind": "personal"})), None).as_deref(), Some("From your chat, Tuesday"));
    assert_eq!(of(place(json!({"kind": "initiative"})), None).as_deref(), Some("From Raka's own ideas, Tuesday"));
    assert_eq!(of(json!({"by": "user", "at": 1}), None).as_deref(), Some("Added by you, Tuesday"));
    assert_eq!(of(json!({"by": "unclear", "at": 1}), None), None);
    assert_eq!(of(json!({"by": "member", "at": 1, "chatId": "c"}), None), None);
}

#[test]
fn a_note_that_a_group_keeps_says_where_it_counts() {
    assert_eq!(kept_words(&[]), None);
    let board = kept_words(&[Some("Board team")]).expect("kept");
    assert_eq!(board, "only for Board team");
    let nowhere = kept_words(&[None]).expect("kept");
    assert_eq!(kept_words(&[Some("Board team"), Some("Shop team")]).as_ref(), Some(&nowhere));

    let from = Some("From Board team, Tuesday");
    assert_eq!(kept_origin(&board, from, true, Some("Tuesday")), "Only for Board team, Tuesday");
    assert_eq!(kept_origin(&board, None, false, None), "Only for Board team");
    let gone = Some("From a group that is gone, Tuesday");
    assert_eq!(kept_origin(&nowhere, gone, false, Some("Tuesday")), "From a group that is gone, Tuesday \u{b7} used nowhere");
}

#[test]
fn notes_that_share_an_origin_say_it_once() {
    assert_eq!(origin_of_several("From Shop team, Tuesday", 3), "3 notes from Shop team, Tuesday");
    assert_eq!(origin_of_several("Added by you, Tuesday", 2), "2 notes added by you, Tuesday");
    assert_eq!(origin_of_several("From Shop team, Tuesday", 1), "From Shop team, Tuesday");
}
