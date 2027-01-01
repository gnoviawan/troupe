use ui::overlay::Minute;

use super::*;
use crate::crew::local_time::moment_ms;

fn at(day: u8, hour: u8) -> i64 {
    moment_ms(Minute { year: 2026, month: 12, day, hour, minute: 0 }).expect("a real minute")
}

/// 20 December 2026 is a Sunday.
#[test]
fn a_skipped_routine_says_when_it_would_have_run() {
    let now = at(20, 12);
    let said = |times: &[i64]| when(times, now);
    assert_eq!(said(&[at(20, 10)]), None, "its time is enough");
    assert_eq!(said(&[at(19, 10)]).as_deref(), Some("Sat"));
    assert_eq!(said(&[at(10, 10)]).as_deref(), Some("10 Dec"));
    assert_eq!(said(&[at(20, 8), at(19, 8), at(18, 8)]).as_deref(), Some("Fri, Sat, Today"));
    assert_eq!(said(&[at(20, 8), at(19, 8), at(18, 8), at(17, 8)]).as_deref(), Some("4 times"));
    assert_eq!(said(&[at(20, 9), at(20, 8)]).as_deref(), Some("2 times"), "twice in one day");
}
