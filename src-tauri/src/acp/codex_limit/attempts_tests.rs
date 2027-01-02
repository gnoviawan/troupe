use std::time::UNIX_EPOCH;

use super::*;

fn at(secs: u64) -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(secs)
}

#[test]
fn an_attempt_holds_until_its_reset() {
    let mut attempts = Attempts::default();
    attempts.record("s", "a", Some(at(5000)), at(1000));
    assert!(attempts.seen("s", "a", Some(at(5000)), at(2000)));
    assert!(attempts.seen("s", "a", Some(at(5030)), at(2000)));
    assert!(!attempts.seen("s", "a", Some(at(9000)), at(2000)));
    assert!(!attempts.seen("s", "a", None, at(2000)));
    assert!(!attempts.seen("s", "b", Some(at(5000)), at(2000)));
    assert!(!attempts.seen("t", "a", Some(at(5000)), at(2000)));
    assert!(!attempts.seen("s", "a", Some(at(5000)), at(5000)));
}

#[test]
fn an_attempt_without_a_reset_expires() {
    let mut attempts = Attempts::default();
    attempts.record("s", "a", None, at(1000));
    assert!(attempts.seen("s", "a", None, at(2000)));
    assert!(!attempts.seen("s", "a", None, at(1000) + SHORTEST_WINDOW));
}
