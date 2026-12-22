//! Times of day and days as Crew writes them ("08:05", "Tomorrow 08:00", "Thu 10 Dec"), in the
//! user's local zone on both targets.

use ui::overlay::Minute;

const DAY_MS: f64 = 86_400_000.0;
const DAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// The local minute of `ms`, and its weekday with Sunday 0.
fn local(ms: i64) -> Option<(Minute, usize)> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        use chrono::{Datelike, Local, TimeZone, Timelike};
        let at = Local.timestamp_millis_opt(ms).single()?;
        let minute = Minute {
            year: i64::from(at.year()),
            month: at.month() as u8,
            day: at.day() as u8,
            hour: at.hour() as u8,
            minute: at.minute() as u8,
        };
        Some((minute, at.weekday().num_days_from_sunday() as usize))
    }
    #[cfg(target_arch = "wasm32")]
    {
        let at = js_sys::Date::new(&wasm_bindgen::JsValue::from_f64(ms as f64));
        if at.get_time().is_nan() {
            return None;
        }
        let minute = Minute {
            year: i64::from(at.get_full_year()),
            month: at.get_month() as u8 + 1,
            day: at.get_date() as u8,
            hour: at.get_hours() as u8,
            minute: at.get_minutes() as u8,
        };
        Some((minute, at.get_day() as usize))
    }
}

/// The local minute of `ms`, for a date and time field.
pub(super) fn minute(ms: i64) -> Minute {
    local(ms).map_or(Minute { year: 1970, month: 1, day: 1, hour: 0, minute: 0 }, |(at, _)| at)
}

/// The moment a local minute names. None for one the clocks skip.
pub(super) fn moment_ms(at: Minute) -> Option<i64> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        use chrono::{Local, TimeZone};
        Local
            .with_ymd_and_hms(
                i32::try_from(at.year).ok()?,
                u32::from(at.month),
                u32::from(at.day),
                u32::from(at.hour),
                u32::from(at.minute),
                0,
            )
            .earliest()
            .map(|at| at.timestamp_millis())
    }
    #[cfg(target_arch = "wasm32")]
    {
        let date = js_sys::Date::new_with_year_month_day_hr_min(
            u32::try_from(at.year).ok()?,
            i32::from(at.month) - 1,
            i32::from(at.day),
            i32::from(at.hour),
            i32::from(at.minute),
        );
        let ms = date.get_time();
        (!ms.is_nan()).then_some(ms as i64)
    }
}

/// Whole local days from `now` to `ms`: 0 today, 1 tomorrow, -1 yesterday.
fn days_from(ms: i64, now: i64) -> i64 {
    let start = |at: i64| crate::ids::day_start(at as f64);
    ((start(ms) - start(now)) / DAY_MS).round() as i64
}

/// "08:05".
pub(super) fn clock(ms: i64) -> String {
    local(ms).map_or_else(String::new, |(at, _)| format!("{:02}:{:02}", at.hour, at.minute))
}

/// "12 Dec".
fn date(at: Minute) -> String {
    let month = MONTHS.get(usize::from(at.month).wrapping_sub(1)).unwrap_or(&"");
    format!("{} {month}", at.day)
}

/// "Thu 10 Dec".
pub(super) fn weekday_date(ms: i64) -> String {
    local(ms).map_or_else(String::new, |(at, day)| format!("{} {}", DAYS[day % 7], date(at)))
}

/// "12 Dec at 08:00".
pub(super) fn date_at(ms: i64) -> String {
    local(ms).map_or_else(String::new, |(at, _)| format!("{} at {}", date(at), clock(ms)))
}

/// A slot ahead: "Today 15:00", "Tomorrow 08:00", "Fri 08:00".
pub(super) fn slot(ms: i64, now: i64) -> String {
    let time = clock(ms);
    match (days_from(ms, now), local(ms)) {
        (0, _) => format!("Today {time}"),
        (1, _) => format!("Tomorrow {time}"),
        (2..=6, Some((_, day))) => format!("{} {time}", DAYS[day % 7]),
        (_, Some((at, _))) => format!("{} {time}", date(at)),
        (_, None) => time,
    }
}

/// When something ended: "08:05" today, "Yesterday", else "12 Dec".
pub(super) fn ended(ms: i64, now: i64) -> String {
    match (days_from(ms, now), local(ms)) {
        (0, _) | (_, None) => clock(ms),
        (-1, _) => "Yesterday".to_owned(),
        (_, Some((at, _))) => date(at),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: i64 = 86_400_000;

    fn noon() -> i64 {
        moment_ms(Minute { year: 2026, month: 12, day: 17, hour: 12, minute: 0 }).expect("a real minute")
    }

    #[test]
    fn a_minute_survives_the_round_trip() {
        let at = minute(noon());
        assert_eq!((at.year, at.month, at.day, at.hour, at.minute), (2026, 12, 17, 12, 0));
        assert_eq!(moment_ms(at), Some(noon()));
    }

    #[test]
    fn slots_and_endings_name_their_day() {
        let now = noon();
        assert_eq!(slot(now + 3 * 3_600_000, now), "Today 15:00");
        assert_eq!(slot(now + DAY, now), "Tomorrow 12:00");
        assert_eq!(slot(now + 2 * DAY, now), "Sat 12:00");
        assert_eq!(slot(now + 8 * DAY, now), "25 Dec 12:00");
        assert_eq!(ended(now, now), "12:00");
        assert_eq!(ended(now - DAY, now), "Yesterday");
        assert_eq!(ended(now - 3 * DAY, now), "14 Dec");
        assert_eq!(weekday_date(now), "Thu 17 Dec");
        assert_eq!(date_at(now), "17 Dec at 12:00");
    }
}
