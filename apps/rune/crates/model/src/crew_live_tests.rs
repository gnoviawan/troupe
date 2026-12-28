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
