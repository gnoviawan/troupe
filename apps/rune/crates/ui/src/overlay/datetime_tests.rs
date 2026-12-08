use super::{Minute, add_months, field_text, month_cells};

#[test]
fn the_closed_field_matches_the_en_us_datetime_local_text() {
    let night = Minute {
        year: 2026,
        month: 12,
        day: 8,
        hour: 22,
        minute: 13,
    };
    assert_eq!(field_text(night), "12/08/2026, 10:13 PM");
    assert_eq!(
        field_text(Minute {
            hour: 0,
            minute: 5,
            ..night
        }),
        "12/08/2026, 12:05 AM"
    );
    assert_eq!(
        field_text(Minute {
            hour: 12,
            minute: 0,
            ..night
        }),
        "12/08/2026, 12:00 PM"
    );
}

#[test]
fn january_1970_starts_on_thursday() {
    let cells = month_cells(1970, 1);
    assert_eq!(cells[4], Some(1));
    assert_eq!(cells[34], Some(31));
    assert_eq!(cells[0], None);
    assert_eq!(cells[35], None);
}

#[test]
fn december_2026_starts_on_tuesday_and_has_31_days() {
    let cells = month_cells(2026, 12);
    assert_eq!(cells[2], Some(1));
    assert_eq!(cells[9], Some(8));
    assert_eq!(cells[32], Some(31));
    assert_eq!(cells[33], None);
}

#[test]
fn months_wrap_the_year() {
    assert_eq!(add_months(2026, 12, 1), (2027, 1));
    assert_eq!(add_months(2026, 1, -1), (2025, 12));
}
