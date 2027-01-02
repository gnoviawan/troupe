use serde_json::{Value, json};

use super::Live;

fn piece(from: u64, text: &str) -> Value {
    json!({"live": [{"turnId": "t", "from": from, "text": text}]})
}

#[test]
fn a_piece_goes_on_or_takes_the_place_of_what_was_there() {
    let mut live = Live::default();
    live.newest(&json!({"live": [{"turnId": "t", "text": "Zwölf 🫘 "}]}));
    // The bean counts as two, as in JavaScript.
    live.changed(&piece(9, "und mehr "));
    assert_eq!(live.of("t"), Some("Zwölf 🫘 und mehr "));
    live.changed(&piece(6, "Bohnen "));
    assert_eq!(live.of("t"), Some("Zwölf Bohnen "));
    live.changed(&piece(0, "All done. "));
    assert_eq!(live.of("t"), Some("All done. "));
}

#[test]
fn words_that_were_taken_back_leave_a_turn_that_spoke() {
    let mut live = Live::default();
    live.changed(&piece(0, "Let me see. "));
    live.changed(&piece(0, ""));
    assert_eq!((live.of("t"), live.spoke("t")), (None, true));
    assert!(!live.spoke("another"));
}

#[test]
fn words_with_a_hole_do_not_show() {
    for from in [2, 100] {
        let mut live = Live::default();
        live.changed(&piece(0, "a🫘"));
        live.changed(&piece(from, "behind"));
        assert_eq!(live.of("t"), None, "{from}");
    }
}

#[test]
fn a_new_state_has_all_words_there_are() {
    let mut live = Live::default();
    live.changed(&piece(0, "Half of "));
    live.newest(&json!({"entries": []}));
    assert_eq!(live, Live::default());
}

#[test]
fn words_that_stand_still_go_on_with_all_that_came() {
    let mut live = Live::default();
    live.changed(&piece(0, "Two "));
    assert!(!live.stand_still(true) && live.stands_still());
    live.changed(&piece(4, "bags "));
    live.changed(&json!({"live": [{"turnId": "another", "from": 0, "text": "Hello "}]}));
    assert!(!live.stand_still(true), "still the words of the first time");
    assert_eq!(live.of("t"), Some("Two "));
    assert_eq!((live.of("another"), live.spoke("another"), live.came("another")), (None, false, true));
    assert!(live.holds("t") && live.holds("another") && !live.holds("a third"));

    assert!(live.stand_still(false));
    assert_eq!((live.of("t"), live.of("another")), (Some("Two bags "), Some("Hello ")));
    assert!(!live.stand_still(false), "nothing else shows");
    assert!(!live.holds("t") && !live.holds("another"));
}

#[test]
fn a_turn_that_ends_takes_the_words_that_stand_still_with_it() {
    let mut live = Live::default();
    live.changed(&piece(0, "Two "));
    live.stand_still(true);
    live.keep(|_| false);
    assert_eq!((live.of("t"), live.spoke("t")), (None, false));
}

#[test]
fn words_that_were_taken_back_stay_while_they_stand_still() {
    let mut live = Live::default();
    live.changed(&piece(0, "Let me see. "));
    live.stand_still(true);
    live.changed(&piece(0, ""));
    assert_eq!((live.of("t"), live.came("t")), (Some("Let me see. "), false));
}

fn said_by(turn: &str, text: &str) -> Value {
    json!({"live": [{"turnId": turn, "from": 0, "text": text}]})
}

/// The host takes the words back at each tool, and sends the next ones from the start.
#[test]
fn who_writes_again_after_a_tool_begins_anew() {
    let mut live = Live::default();
    live.changed(&said_by("a", "Let me see. "));
    live.changed(&said_by("a", ""));
    live.changed(&said_by("c", "It is done. "));
    live.changed(&said_by("a", "I saw it. "));
    assert!(live.began("c") < live.began("a"));
    // All at once, when the piece without words was not sent apart.
    live.changed(&said_by("c", "And one more. "));
    assert!(live.began("a") < live.began("c"));
    live.changed(&json!({"live": [{"turnId": "a", "from": 10, "text": "All of it. "}]}));
    assert!(live.began("a") < live.began("c"), "more words are no new ones");
}

#[test]
fn a_new_state_keeps_the_order_in_which_they_began() {
    let mut live = Live::default();
    live.changed(&said_by("c", "It is "));
    live.changed(&said_by("a", "I saw "));
    live.newest(&json!({"live": [{"turnId": "a", "text": "I saw it. "}, {"turnId": "c", "text": "It is done. "}]}));
    assert!(live.began("c") < live.began("a"));
}

#[test]
fn nobody_changes_places_while_the_words_stand_still() {
    let mut live = Live::default();
    live.changed(&said_by("a", "Let me see. "));
    live.changed(&said_by("c", "It is done. "));
    live.stand_still(true);
    live.changed(&said_by("a", ""));
    live.changed(&said_by("a", "I saw it. "));
    assert!(live.began("a") < live.began("c"));
    live.stand_still(false);
    assert!(live.began("c") < live.began("a"));
}
