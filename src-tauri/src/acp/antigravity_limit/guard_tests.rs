use std::time::UNIX_EPOCH;

use super::*;

fn at(secs: u64) -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(1_000 + secs)
}

fn attempt(session: &str) -> Attempt {
    Attempt {
        session_id: session.to_string(),
        resets_at: None,
        account_id: "a".to_string(),
        group: None,
    }
}

fn continue_once(guard: &mut Guard, session: &str) {
    guard.continuing(session);
    guard.turn_started(session);
}

#[test]
fn a_repeat_is_refused_until_it_expires() {
    let mut guard = Guard::default();
    assert!(guard.admit(&attempt("s1"), at(0)));
    assert!(!guard.admit(&attempt("s1"), at(59)));
    assert!(guard.admit(&attempt("s2"), at(59)));
    assert!(guard.admit(&attempt("s1"), at(60)));
    guard.withdraw(&attempt("s1"));
    assert!(guard.admit(&attempt("s1"), at(61)));
}

#[test]
fn forgetting_a_chat_admits_its_limit_again() {
    let mut guard = Guard::default();
    assert!(guard.admit(&attempt("s1"), at(0)));
    assert!(guard.admit(&attempt("s2"), at(0)));
    guard.forget("s1");
    assert!(guard.admit(&attempt("s1"), at(1)));
    assert!(!guard.admit(&attempt("s2"), at(1)));
}

#[test]
fn continuations_in_a_row_stop_at_the_cap() {
    let mut guard = Guard::default();
    for _ in 0..MAX_AUTO_CONTINUATIONS {
        assert!(guard.may_continue("s1"));
        continue_once(&mut guard, "s1");
    }
    assert!(!guard.may_continue("s1"));
    assert!(guard.may_continue("s2"));
    guard.turn_started("s1");
    assert!(guard.may_continue("s1"), "a turn of the user starts over");
}

#[test]
fn a_limit_of_the_continuation_is_new() {
    let mut guard = Guard::default();
    assert!(guard.admit(&attempt("s1"), at(0)));
    continue_once(&mut guard, "s1");
    assert!(guard.admit(&attempt("s1"), at(1)));
    guard.end_streak("s1");
    assert!(!guard.admit(&attempt("s1"), at(2)));
}
