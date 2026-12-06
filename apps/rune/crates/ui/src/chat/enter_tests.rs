//! `useEnterTracker`: history never animates, live arrivals do once, within their window.

use super::enter::{ENTER_WINDOW_MS, Tracker};

fn ids(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| (*s).to_owned()).collect()
}

#[test]
fn history_never_animates_and_live_arrivals_do_with_their_burst_index() {
    let mut t = Tracker::baseline(&ids(&["a", "b"]));
    assert_eq!(t.arrival("a", 0.0), None, "restored history");
    t.track(&ids(&["a", "b", "c", "d"]), 100.0);
    assert_eq!(t.arrival("c", 100.0), Some(0));
    assert_eq!(t.arrival("d", 100.0), Some(1), "second in its burst");
    t.track(&ids(&["a", "b", "c", "d", "e"]), 200.0);
    assert_eq!(t.arrival("e", 200.0), Some(0), "a new burst starts at 0");
}

#[test]
fn a_row_mounted_again_after_its_window_does_not_replay() {
    let mut t = Tracker::baseline(&[]);
    t.track(&ids(&["a"]), 0.0);
    assert_eq!(t.arrival("a", ENTER_WINDOW_MS - 1.0), Some(0));
    assert_eq!(t.arrival("a", ENTER_WINDOW_MS + 500.0), None, "reopened 1.5 s later: it mounts in place");
    t.track(&ids(&["a"]), ENTER_WINDOW_MS + 500.0);
    assert_eq!(t.arrival("a", ENTER_WINDOW_MS + 500.0), None, "and a later draw forgets it");
}

#[test]
fn older_history_paged_in_before_seen_rows_never_animates() {
    let mut t = Tracker::baseline(&ids(&["c", "d"]));
    t.track(&ids(&["a", "b", "c", "d", "e"]), 0.0);
    assert_eq!(t.arrival("a", 0.0), None);
    assert_eq!(t.arrival("b", 0.0), None);
    assert_eq!(t.arrival("e", 0.0), Some(0), "only the one past the live edge");
}
