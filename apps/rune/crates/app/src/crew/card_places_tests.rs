//! Where a card stands, in each list that has it.

use model::crew::CrewPage;
use rune::Runtime;

use super::{Places, Side};
use crate::crew_approval_guard_tests::look;
use crate::tests::runtime_with;
use crate::{State, crew};

const TODAY: &str = "today";
const TALK: &str = "group:shop-team";
const CARD: &str = "perm-raka";

/// Two lists of 600 points, with the same card in view in both since 1.
fn both() -> Places {
    let mut places = Places::default();
    for list in [TODAY, TALK] {
        places.laid(list, [0.0, 100.0, 400.0, 600.0]);
        places.drawn(list, CARD, [0.0, 200.0, 400.0, 150.0], 1.0);
    }
    places
}

#[test]
fn a_card_that_moves_in_one_list_stands_still_in_the_other() {
    let mut places = both();
    places.drawn(TALK, CARD, [0.0, 260.0, 400.0, 150.0], 5.0);
    assert_eq!((places.stands_since(TALK, CARD), places.stands_since(TODAY, CARD)), (Some(5.0), Some(1.0)));
}

#[test]
fn a_list_that_is_gone_says_nothing_about_its_cards() {
    let mut places = both();
    places.drawn(TODAY, CARD, [0.0, 2000.0, 400.0, 150.0], 2.0);
    assert!(places.is_far(TODAY, CARD) && !places.is_far(TALK, CARD));
    assert!(places.forget(TODAY) && !places.forget("another"));
    assert!(!places.is_far(TODAY, CARD) && places.stands_since(TODAY, CARD).is_none());
    assert_eq!(places.stands_since(TALK, CARD), Some(1.0));
}

#[test]
fn a_card_has_a_side_only_while_nothing_of_it_shows() {
    let mut places = both();
    let mut side = |top: f32| {
        places.drawn(TALK, CARD, [0.0, top, 400.0, 150.0], 2.0);
        places.side(TALK, CARD)
    };
    assert_eq!([-200.0, 0.0, 200.0, 650.0, 720.0].map(&mut side), [Some(Side::Above), None, None, None, Some(Side::Below)]);
}

/// The hand moves the talk, or the rows of who is at work in it. Another move is one of the button.
#[test]
fn a_button_that_the_person_scrolls_stands_still() {
    let (mut places, rows, button) = (both(), super::inside(TALK), "skip");
    places.lists.entry(rows.clone()).or_default();
    places.button_drawn(TALK, button, [0.0, 500.0, 48.0, 28.0], 1.0);
    for (list, top, at) in [(TALK, 470.0, 2.0), (rows.as_str(), 440.0, 3.0)] {
        places.lists.get_mut(list).expect("a list").by_hand = 30.0;
        places.button_drawn(TALK, button, [0.0, top, 48.0, 28.0], at);
        assert_eq!(places.button_since(TALK, button), Some(1.0), "{list}");
    }
    places.button_drawn(TALK, button, [0.0, 412.0, 48.0, 28.0], 4.0);
    assert_eq!(places.button_since(TALK, button), Some(4.0));
}

/// Today had the card in view when its page was left. In the group it can be far away, and then
/// nothing holds the words of the others.
#[test]
fn a_page_that_was_left_does_not_say_where_a_card_is() {
    let mut s = State::default();
    crew::group_approval_scene(&mut s);
    s.open_crew_page(CrewPage::Today);
    let mut rt = runtime_with(s, (1440.0, 900.0));
    let lists = |rt: &Runtime<State>| -> Vec<String> {
        let places = &rt.state.crew_ui.approval.stood.places;
        places.cards.keys().filter(|(_, id)| id == CARD).map(|(list, _)| list.clone()).collect()
    };
    look(&mut rt);
    look(&mut rt);
    assert_eq!(lists(&rt), [TODAY]);
    rt.update(|s, _| s.open_crew_page(CrewPage::Group { id: "shop-team".into() }));
    rt.settle_all();
    look(&mut rt);
    look(&mut rt);
    assert_eq!(lists(&rt), [TALK]);
}
