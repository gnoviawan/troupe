use super::*;

const BESIDE: f32 = 52.0;

/// A talk with 1000 px of rows, where a card of 300 px has stood under them.
fn asked() -> Rows {
    let mut rows = Rows::default();
    assert_eq!(rows.build(now(1, 1300.0, &[Stand::card("q")])), 0.0);
    rows.card = 300.0;
    rows
}

fn now(commit: u64, height: f32, stands: &[Stand]) -> Now<'static> {
    Now { stands: stands.to_vec(), at: "m1", size: [680.0, height], window: 900.0, view: 900.0, talk: TALK, commit, beside: BESIDE }
}

/// The builds of one commit in which the rows come to be `high`: the first reads what was there before.
fn commit(rows: &mut Rows, n: u64, high: f32, stands: &[Stand]) -> f32 {
    let before = rows.keeps.map_or(1300.0, |keeps| keeps.height);
    rows.build(now(n, before, stands));
    let room = rows.room;
    rows.build(now(n, high + room, stands));
    let room = rows.room;
    rows.build(now(n, high + room, stands))
}

#[test]
fn the_room_of_a_card_goes_as_words_fill_it() {
    let mut rows = asked();
    assert_eq!(commit(&mut rows, 2, 1036.0, &[]), 264.0);
    assert_eq!(commit(&mut rows, 3, 1100.0, &[]), 200.0);
    assert_eq!(commit(&mut rows, 4, 1290.0, &[]), 10.0);
    assert_eq!(commit(&mut rows, 5, 1320.0, &[]), 0.0);
    // Filled once, it does not come back.
    assert_eq!(rows.build(now(6, 1200.0, &[])), 0.0);
}

#[test]
fn it_is_never_more_than_the_card_and_its_name() {
    let mut rows = asked();
    assert_eq!(commit(&mut rows, 2, 200.0, &[]), 300.0 + BESIDE);
}

/// 1000 px of rows with a card of 700 px, in a view of 468.
#[test]
fn after_a_card_taller_than_the_view_the_talk_comes_down_to_what_came_of_it() {
    let small = |commit: u64, view: f32, height: f32, stands: &[Stand]| Now { view, talk: TALK_PHONE, ..now(commit, height, stands) };
    let mut rows = Rows::default();
    rows.build(small(1, 468.0, 1700.0, &[Stand::card("q")]));
    rows.card = 700.0;
    assert_eq!(rows.build(small(2, 468.0, 1700.0, &[])), 0.0);
    assert_eq!(rows.build(small(2, 468.0, 1060.0, &[])), 108.0);
    assert_eq!(rows.build(small(2, 468.0, 1168.0, &[])), 108.0);
    // Words fill it, what goes again gives its room back, and a view that gets smaller takes of it.
    assert_eq!(rows.build(small(3, 468.0, 1198.0, &[])), 78.0);
    assert_eq!(rows.build(small(4, 468.0, 1128.0, &[])), 118.0);
    assert_eq!(rows.build(small(5, 400.0, 1168.0, &[])), 40.0);
    assert_eq!(rows.build(small(6, 300.0, 1090.0, &[])), 0.0);
}

#[test]
fn the_next_message_and_another_size_take_it_away() {
    let changes: [fn(&mut Now<'static>); 3] = [|now| now.at = "m2", |now| now.window = 700.0, |now| now.size[0] = 500.0];
    for change in changes {
        let mut rows = asked();
        assert_eq!(commit(&mut rows, 2, 1036.0, &[]), 264.0);
        let mut next = now(3, 1300.0, &[]);
        change(&mut next);
        assert_eq!(rows.build(next), 0.0);
    }
}

#[test]
fn what_is_out_of_view_goes() {
    let mut rows = asked();
    assert_eq!(commit(&mut rows, 2, 1036.0, &[]), 264.0);
    rows.hidden = 200.0;
    assert_eq!(rows.build(now(3, 1300.0, &[])), 264.0, "a part of it is still in view");
    rows.hidden = 264.0;
    assert_eq!(rows.build(now(4, 1300.0, &[])), 0.0);
}

/// Of two cards the lower one stays where it is pressed.
#[test]
fn a_card_that_waits_below_does_not_move() {
    let both = [Stand::card("q"), Stand::card("r")];
    let mut rows = Rows::default();
    rows.build(now(1, 1300.0, &both));
    rows.build(now(2, 1300.0, &both[1..]));
    assert_eq!(rows.keeps, None);
    let mut rows = Rows::default();
    rows.build(now(1, 1300.0, &both));
    rows.build(now(2, 1300.0, &both[..1]));
    assert!(rows.keeps.is_some());
}
