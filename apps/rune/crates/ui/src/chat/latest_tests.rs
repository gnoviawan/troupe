use super::ping_loop;

#[test]
fn ping_beats_under_normal_motion() {
    assert!(ping_loop(false).is_some());
}

#[test]
fn ping_is_still_under_reduced_motion() {
    assert_eq!(ping_loop(true), None);
}
