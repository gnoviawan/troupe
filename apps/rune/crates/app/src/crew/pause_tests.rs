use super::*;

fn at(day: u8, hour: u8, minute: u8) -> i64 {
    moment_ms(Minute { year: 2026, month: 12, day, hour, minute }).expect("a real minute")
}

/// 17 December 2026 is a Thursday.
#[test]
fn a_pause_ends_in_the_morning_of_its_day() {
    let now = at(17, 23, 40);
    assert_eq!(PauseFor::Tomorrow.until(now), at(18, 8, 0) as u64);
    assert_eq!(PauseFor::Monday.until(now), at(21, 8, 0) as u64);
    assert_eq!(PauseFor::Tomorrow.until(at(17, 0, 5)), at(18, 8, 0) as u64, "not the same morning");
    // On a Monday the next one is a week away, not this morning.
    assert_eq!(PauseFor::Monday.until(at(21, 6, 0)), at(28, 8, 0) as u64);
}

#[test]
fn a_pause_until_it_is_turned_back_on_outlasts_any_other() {
    let year = moment_ms(Minute { year: 2090, month: 1, day: 1, hour: 0, minute: 0 }).expect("a real minute");
    assert!(PauseFor::TurnedOn.until(at(17, 9, 0)) > year as u64);
}

#[test]
fn sunday_offers_its_monday_once() {
    assert_eq!(PauseFor::choices(at(17, 9, 0)), [PauseFor::Tomorrow, PauseFor::Monday, PauseFor::TurnedOn]);
    assert_eq!(PauseFor::choices(at(20, 9, 0)), [PauseFor::Tomorrow, PauseFor::TurnedOn]);
}
