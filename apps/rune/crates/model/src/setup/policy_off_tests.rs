use super::{CODE, PolicyOff, Retry, UNREACHABLE, retry_outcome};
use crate::setup::{AuthGate, auth_verdict};

#[test]
fn the_policy_off_code_has_its_own_verdict_and_is_not_a_network_error() {
    assert_eq!(CODE, "REMOTE_POLICY_OFF");
    assert_eq!(auth_verdict(Err(Some("REMOTE_POLICY_OFF"))), AuthGate::PolicyOff);
    assert_eq!(auth_verdict(Err(Some("NOT_FOUND"))), AuthGate::NetworkError);
}

#[test]
fn a_retry_outcome_follows_the_probe_like_retry_web_auth_gate() {
    assert_eq!(retry_outcome(AuthGate::Ok, false), Retry::Ok);
    assert_eq!(retry_outcome(AuthGate::PolicyOff, false), Retry::PolicyOff);
    assert_eq!(retry_outcome(AuthGate::Unauthorized, false), Retry::Unauthorized);
    assert_eq!(retry_outcome(AuthGate::NetworkError, true), Retry::Device);
    assert_eq!(retry_outcome(AuthGate::NetworkError, false), Retry::Error);
}

#[test]
fn try_again_checks_once_and_a_failed_check_shows_the_unreachable_line() {
    let mut screen = PolicyOff::default();
    assert!(screen.begin());
    assert!(screen.checking);
    assert!(!screen.begin(), "a second press while checking does nothing");
    screen.settle(Retry::Error);
    assert!(!screen.checking);
    assert_eq!(screen.error, Some(UNREACHABLE));
    assert!(screen.begin());
    assert_eq!(screen.error, None, "a new check clears the line");
    screen.settle(Retry::PolicyOff);
    assert_eq!(screen, PolicyOff::default(), "still off is not an error");
}
