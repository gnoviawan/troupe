use super::*;

#[test]
fn a_read_waits_its_turn_and_for_the_one_before_it() {
    let mut fresh = Fresh::default();
    assert!(!fresh.due(false, 0.0), "nobody looks at it");
    assert!(fresh.due(true, 0.0), "it came on screen");
    fresh.stale = true;
    assert!(!fresh.due(true, 9.0), "the last one has not answered");
    fresh.answered(false);
    assert_eq!(fresh.wake(), Some(EVERY));
    assert!(fresh.due(true, 9.0) && !fresh.stale);
    fresh.answered(false);
    fresh.stale = true;
    assert!(!fresh.due(true, 9.0 + EVERY - 0.1), "too soon");
    assert!(fresh.due(true, 9.0 + EVERY));
}

#[test]
fn a_read_the_link_lost_is_sent_again_on_the_next_one() {
    let mut fresh = Fresh::default();
    assert!(fresh.due(true, 0.0));
    fresh.answered(true);
    fresh.relink();
    assert!(fresh.due(true, 0.1), "a new link does not wait");
    assert!(fresh.wake().is_none());
}

#[test]
fn coming_back_to_it_reads_it_again() {
    let mut fresh = Fresh::default();
    assert!(fresh.due(true, 0.0));
    fresh.answered(false);
    assert!(!fresh.due(true, 9.0), "nothing changed");
    assert!(!fresh.due(false, 9.0));
    assert!(fresh.due(true, 10.0));
}
