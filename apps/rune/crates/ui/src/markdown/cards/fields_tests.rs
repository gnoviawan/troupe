use super::*;

#[test]
fn a_date_is_a_real_day_written_year_first() {
    assert_eq!(date("2026-12-24").map(day_of).as_deref(), Some("2026-12-24"));
    assert_eq!(date("2028-02-29").map(day_of).as_deref(), Some("2028-02-29"));
    for other in ["", "2026-02-29", "2026-13-01", "24-12-2026-1", "soon"] {
        assert_eq!(date(other), None, "{other}");
    }
}

#[test]
fn a_timer_reads_as_a_clock() {
    assert_eq!([0.0, 9.0, 90.0, 3700.0, -5.0].map(clock), ["0:00", "0:09", "1:30", "1:01:40", "0:00"]);
}
