//! `TurnActivity`'s open state, `useTurnStepWindow`, `rowReveal` and the step count.

use super::timeline::{Activity, Item, ParentTurn};
use super::turn::{self, STEP_PAGE, STEP_WINDOW};
use super::Reader;

fn turn(active: bool, has_final: bool, attention: bool) -> Activity {
    Activity { items: vec![], active, duration_ms: None, attention, has_final, parent_turn: ParentTurn::Active }
}

#[test]
fn the_reader_can_fold_a_running_turn() {
    let mut r = Reader::default();
    let live = turn(true, false, false);
    assert!(r.is_open("a", &live), "a running turn starts open");
    r.toggle("a", &live);
    assert!(!r.is_open("a", &live), "the reader folds it while it runs");
}

#[test]
fn a_turn_opens_when_it_starts_and_folds_when_it_ends_with_a_reply() {
    let mut r = Reader::default();
    let idle = turn(false, false, false);
    r.toggle("a", &idle);
    assert!(!r.is_open("a", &idle));
    assert!(r.is_open("a", &turn(true, false, false)), "starting to run opens it");
    assert!(!r.is_open("a", &turn(false, true, false)), "ending with a final reply folds it");
    let mut r = Reader::default();
    assert!(r.is_open("b", &turn(true, false, false)));
    assert!(!r.is_open("b", &turn(false, false, true)), "ending on a failure folds it");
    r.toggle("b", &turn(false, false, true));
    assert!(r.is_open("b", &turn(false, false, true)), "then the reader's pick holds");
}

#[test]
fn a_turn_folded_while_running_stays_folded_when_it_ends_with_no_reply() {
    let mut r = Reader::default();
    let live = turn(true, false, false);
    assert!(r.is_open("a", &live));
    r.toggle("a", &live);
    assert!(!r.is_open("a", &turn(false, false, false)));
}

#[test]
fn the_step_window_shows_forty_then_fifty_more_a_press() {
    let mut r = Reader::default();
    assert_eq!(r.step_limit("a"), STEP_WINDOW);
    assert_eq!(super::rows::hidden_steps(91, r.step_limit("a")), 51);
    r.show_earlier("a");
    assert_eq!(r.step_limit("a"), STEP_WINDOW + STEP_PAGE);
    assert_eq!(super::rows::hidden_steps(91, r.step_limit("a")), 1);
    assert_eq!(r.step_limit("b"), STEP_WINDOW, "per turn");
    assert_eq!(turn::show_earlier_label(1), "Show 1 earlier step");
    assert_eq!(turn::show_earlier_label(51), "Show 51 earlier steps");
}

#[test]
fn steps_new_since_the_last_draw_are_counted_from_it() {
    let r = Reader::default();
    assert_eq!(r.note_steps("a", 3), 3, "a turn seen first arrived whole");
    assert_eq!(r.note_steps("a", 3), 3);
    assert_eq!(r.note_steps("a", 5), 3, "two arrived since");
    assert_eq!(r.note_steps("a", 5), 5);
}

#[test]
fn a_step_reveal_staggers_forty_ms_capped_at_three_and_lands_under_reduced_motion() {
    assert_eq!(turn::row_reveal(0, false).1, 0.0);
    assert!((turn::row_reveal(2, false).1 - 0.08).abs() < 1e-6);
    assert!((turn::row_reveal(9, false).1 - 0.12).abs() < 1e-6, "capped at 120 ms");
    let (still, delay) = turn::row_reveal(2, true);
    assert_eq!(still, rune::Transition::none());
    assert_eq!(delay, 0.0);
    let (enter, _) = turn::row_reveal(0, false);
    assert_eq!(enter.removal, rune::Transition::none().removal, "no exit");
}

#[test]
fn a_run_of_thoughts_alone_counts_each_thought_and_a_tool_run_counts_once() {
    let items = vec![Item::Thoughts(vec![0]), Item::Message(1), Item::Tool(0), Item::Thoughts(vec![2]), Item::Tool(1), Item::Message(3)];
    let units = super::rows::units(&items, |_| false);
    assert_eq!(units.len(), 4, "thought, narration, one run, narration: {units:?}");
}
