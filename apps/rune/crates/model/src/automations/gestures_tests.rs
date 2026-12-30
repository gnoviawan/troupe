use std::collections::BTreeMap;

use super::*;

fn at(x: f64, y: f64) -> NodePosition {
    NodePosition { x, y }
}

#[test]
fn a_free_spot_stays_put_when_no_card_covers_it() {
    let cards = BTreeMap::from([("a".to_owned(), at(0.0, 0.0))]);
    assert_eq!(free_spot(at(400.0, 0.0), &cards), at(400.0, 0.0));
}

#[test]
fn a_covered_spot_steps_down_past_each_card_and_its_slots() {
    // `freeSpot`: within a card's width plus 16 across and its height plus a slot down.
    let cards = BTreeMap::from([
        ("a".to_owned(), at(272.0, 0.0)),
        ("b".to_owned(), at(300.0, 120.0)),
    ]);
    assert_eq!(free_spot(at(272.0, 10.0), &cards), at(272.0, 250.0));
}
