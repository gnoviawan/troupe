use super::{ARM_DELAY, Arming};

fn ids(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| (*s).to_owned()).collect()
}

#[test]
fn a_card_arms_only_after_the_delay_since_it_showed() {
    let mut a = Arming::default();
    assert!(!a.armed("r1", 0.0), "a card never seen is not armed");
    assert_eq!(a.track(ids(&["r1"]), 10.0), (false, Some(10.0 + ARM_DELAY)));
    assert!(!a.armed("r1", 10.5));
    assert_eq!(a.track(ids(&["r1"]), 10.5), (false, Some(10.0 + ARM_DELAY)));
    assert_eq!(a.track(ids(&["r1"]), 10.0 + ARM_DELAY), (true, None), "arming asks for a redraw once");
    assert!(a.armed("r1", 10.0 + ARM_DELAY));
    assert_eq!(a.track(ids(&["r1"]), 11.0), (false, None));
}

#[test]
fn each_request_arms_on_its_own_clock() {
    let mut a = Arming::default();
    a.track(ids(&["r1"]), 1.0);
    let (_, next) = a.track(ids(&["r1", "r2"]), 1.5);
    assert_eq!(next, Some(1.0 + ARM_DELAY));
    let (armed, next) = a.track(ids(&["r1", "r2"]), 1.0 + ARM_DELAY);
    assert!(armed);
    assert_eq!(next, Some(1.5 + ARM_DELAY));
    assert!(a.armed("r1", 1.9));
    assert!(!a.armed("r2", 1.9));
}

#[test]
fn a_card_that_leaves_and_comes_back_waits_again() {
    let mut a = Arming::default();
    a.track(ids(&["r1"]), 0.0);
    a.track(ids(&["r1"]), 1.0);
    assert!(a.armed("r1", 1.0));
    a.track(ids(&[]), 2.0);
    assert!(!a.armed("r1", 2.0), "gone from the screen");
    a.track(ids(&["r1"]), 3.0);
    assert!(!a.armed("r1", 3.5), "shown again: the delay starts over");
    assert!(a.armed("r1", 3.0 + ARM_DELAY));
}
