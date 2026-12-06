//! Dropping a selection on the Notes panel lands it between the cards, as `indexAt` does.

use super::drop_index;

const LIST: [f32; 4] = [800.0, 100.0, 300.0, 500.0];

#[test]
fn a_drop_lands_one_past_every_card_whose_middle_is_above_it() {
    let cards = [[808.0, 108.0, 284.0, 60.0], [808.0, 176.0, 284.0, 60.0]];
    assert_eq!(drop_index([900.0, 120.0], LIST, &cards), Some(0), "above the first card's middle");
    assert_eq!(drop_index([900.0, 150.0], LIST, &cards), Some(1));
    assert_eq!(drop_index([900.0, 400.0], LIST, &cards), Some(2), "under every card");
    assert_eq!(drop_index([900.0, 300.0], LIST, &[]), Some(0), "an empty list takes it first");
}

#[test]
fn a_drop_outside_the_list_goes_nowhere() {
    assert_eq!(drop_index([700.0, 300.0], LIST, &[]), None);
    assert_eq!(drop_index([900.0, 650.0], LIST, &[]), None);
}
