use std::sync::Arc;

use super::*;

fn recorder() -> (ApplyHidden, Arc<Mutex<Vec<bool>>>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = Arc::clone(&seen);
    (Arc::new(move |hidden| log.lock().push(hidden)), seen)
}

#[test]
fn a_new_connection_is_visible_and_one_hidden_vote_hides_a_host_of_one() {
    let host = HostVisibility::default();
    let (apply, seen) = recorder();
    let vote = host.register(apply);
    assert!(!host.is_hidden());
    assert!(seen.lock().is_empty(), "registering changes nothing");
    vote.set_visible(false);
    assert!(host.is_hidden());
    vote.set_visible(false);
    vote.set_visible(true);
    assert_eq!(*seen.lock(), [true, false], "only changes are applied");
}

#[test]
fn one_client_hiding_does_not_hide_the_host_from_the_others() {
    let host = HostVisibility::default();
    let (apply, seen) = recorder();
    let rune = host.register(Arc::clone(&apply));
    // A browser tab that never reports visibility stays visible.
    let _tab = host.register(Arc::clone(&apply));
    rune.set_visible(false);
    assert!(!host.is_hidden(), "the silent tab counts as visible");
    assert!(seen.lock().is_empty());
}

#[test]
fn the_host_hides_only_when_every_connection_is_hidden_and_follows_the_last_to_change() {
    let host = HostVisibility::default();
    let (apply, seen) = recorder();
    let a = host.register(Arc::clone(&apply));
    let b = host.register(Arc::clone(&apply));
    a.set_visible(false);
    b.set_visible(false);
    assert!(host.is_hidden());
    a.set_visible(true);
    assert!(!host.is_hidden(), "any visible client shows the host");
    assert_eq!(*seen.lock(), [true, false]);
}

#[test]
fn a_connection_that_closes_while_hidden_cannot_leave_the_host_paused() {
    let host = HostVisibility::default();
    let (apply, seen) = recorder();
    let a = host.register(Arc::clone(&apply));
    let b = host.register(Arc::clone(&apply));
    a.set_visible(false);
    drop(b); // the visible one leaves: all that remain are hidden
    assert!(host.is_hidden());
    drop(a); // nobody is left: the host is visible again
    assert!(!host.is_hidden());
    assert_eq!(*seen.lock(), [true, false]);
}

#[test]
fn a_connection_opening_while_the_others_are_hidden_shows_the_host() {
    let host = HostVisibility::default();
    let (apply, seen) = recorder();
    let a = host.register(Arc::clone(&apply));
    a.set_visible(false);
    assert!(host.is_hidden());
    // A new client counts as visible from the start, without a vote of its own.
    let _b = host.register(Arc::clone(&apply));
    assert!(!host.is_hidden());
    assert_eq!(*seen.lock(), [true, false]);
}

#[test]
fn concurrent_votes_leave_the_host_told_the_state_it_ends_in() {
    for _ in 0..50 {
        let host = HostVisibility::default();
        let (apply, seen) = recorder();
        let votes: Vec<_> = (0..4)
            .map(|_| Arc::new(host.register(Arc::clone(&apply))))
            .collect();
        let threads: Vec<_> = votes
            .iter()
            .enumerate()
            .map(|(i, vote)| {
                let vote = Arc::clone(vote);
                std::thread::spawn(move || {
                    for n in 0..200 {
                        vote.set_visible((n + i) % 3 == 0);
                    }
                })
            })
            .collect();
        for t in threads {
            t.join().unwrap();
        }
        // What the host was told last is what the votes say now.
        let last = seen.lock().last().copied().unwrap_or(false);
        assert_eq!(last, host.is_hidden());
    }
}

#[test]
fn the_applier_sets_the_pty_manager_and_both_trackers() {
    let state = crate::web::terminal_ws::tests::gate_test_state(None);
    let host_applier = host_applier(&state);
    host_applier(true);
    assert!(state.pty.is_hidden());
    host_applier(false);
    assert!(!state.pty.is_hidden());
}
