//! Times of day and days as Crew writes them ("08:05", "Tomorrow 08:00", "Thu 10 Dec"), in the
//! user's local zone on both targets.

use model::crew_room_words::name_list;
use model::crew_routine_when::When;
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
        use chrono::{Datelike, TimeZone, Timelike};
        let at = crate::ids::local_zone().timestamp_millis_opt(ms).single()?;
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
        use chrono::TimeZone;
        crate::ids::local_zone()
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

/// The moment a picked minute names. When the clocks skip it, the nearest minute past the gap in
/// the direction picked from `from`, so a step never gets stuck in front of the gap.
pub(super) fn moment_toward(at: Minute, from: i64) -> Option<i64> {
    // A browser answers a skipped minute with a later one instead of nothing.
    if let Some(ms) = moment_ms(at).filter(|ms| minute(*ms) == at) {
        return Some(ms);
    }
    let order = |m: Minute| (m.year, m.month, m.day, m.hour, m.minute);
    over_gap(at, order(at) > order(minute(from)), moment_ms, minute)
}

/// A minute the clocks skip, read on the clock after the gap (which lands before it) or, when
/// `later`, moved past it by the gap's length. Clocks change at night, so noon tells the offset.
fn over_gap(
    at: Minute,
    later: bool,
    moment: impl Fn(Minute) -> Option<i64>,
    local: impl Fn(i64) -> Minute,
) -> Option<i64> {
    let of_day = |m: Minute| i64::from(m.hour) * 60 + i64::from(m.minute);
    let noon = moment(Minute { hour: 12, minute: 0, ..at })?;
    let before = noon - (12 * 60 - of_day(at)) * 60_000;
    let gap = (of_day(at) - of_day(local(before))).rem_euclid(24 * 60);
    Some(if later { before + gap * 60_000 } else { before })
}

/// The next `n` moments of a schedule that runs at one time on some days, on this device's clock. A
/// time that the clocks skip has no run that day.
pub(super) fn slots(when: &When, now: i64, n: usize) -> Vec<i64> {
    // The longest wait for two 31sts: from the end of August to the end of December.
    const DAYS_AHEAD: i64 = 125;
    let Some(noon) = moment_ms(Minute { hour: 12, minute: 0, ..minute(now) }) else { return Vec::new() };
    (0..DAYS_AHEAD)
        .filter_map(|ahead| local(noon + ahead * DAY_MS as i64))
        .filter(|(day, weekday)| when.runs_on(*weekday as u8, day.day) == Some(true))
        .map(|(day, _)| Minute { hour: when.hour, minute: when.minute, ..day })
        .filter_map(|at| moment_ms(at).filter(|ms| *ms > now && minute(*ms) == at))
        .take(n)
        .collect()
}

/// Whole local days from `now` to `ms`: 0 today, 1 tomorrow, -1 yesterday.
pub(super) fn days_from(ms: i64, now: i64) -> i64 {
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

/// [`date`], with the year when it is not the one `now` is in.
fn dated(at: Minute, now: i64) -> String {
    match local(now) {
        Some((today, _)) if today.year == at.year => date(at),
        _ => format!("{} {}", date(at), at.year),
    }
}

/// "Thu 10 Dec".
pub(super) fn weekday_date(ms: i64) -> String {
    local(ms).map_or_else(String::new, |(at, day)| format!("{} {}", DAYS[day % 7], date(at)))
}

/// The name of a day in a talk: "Today", "Yesterday", "Fri 25 Dec", with the year when it is not the
/// one `now` is in.
pub(super) fn day_name(ms: i64, now: i64) -> String {
    match days_from(ms, now) {
        0 => "Today".to_owned(),
        -1 => "Yesterday".to_owned(),
        _ if minute(ms).year == minute(now).year => weekday_date(ms),
        _ => format!("{} {}", weekday_date(ms), minute(ms).year),
    }
}

/// "Saturday".
pub(super) fn weekday(ms: i64) -> &'static str {
    local(ms).map_or("", |(_, day)| model::crew_routine_when::WEEKDAYS[day % 7])
}

/// "19 Dec", or "19 Dec 2027" in another year, for a day of today and yesterday too.
pub(super) fn day_and_year(ms: i64, now: i64) -> String {
    local(ms).map_or_else(String::new, |(at, _)| dated(at, now))
}

/// "19 Dec".
pub(super) fn day_date(ms: i64) -> String {
    local(ms).map_or_else(String::new, |(at, _)| date(at))
}

/// "17 December".
fn long_date(at: Minute) -> String {
    const LONG: [&str; 12] = [
        "January", "February", "March", "April", "May", "June", "July", "August", "September",
        "October", "November", "December",
    ];
    let month = LONG.get(usize::from(at.month).wrapping_sub(1)).unwrap_or(&"");
    format!("{} {month}", at.day)
}

/// "Thursday 17 December".
pub(super) fn long_day(ms: i64) -> String {
    local(ms).map_or_else(String::new, |(at, _)| format!("{} {}", weekday(ms), long_date(at)))
}

/// When something was last said: "08:05" today, "Yesterday", "17 December", with the year when it is
/// not the one `now` is in.
pub(super) fn said_on(ms: i64, now: i64) -> String {
    match (days_from(ms, now), local(ms)) {
        (0, _) | (_, None) => clock(ms),
        (-1, _) => "Yesterday".to_owned(),
        (_, Some((at, _))) if at.year == minute(now).year => long_date(at),
        (_, Some((at, _))) => format!("{} {}", long_date(at), at.year),
    }
}

/// Since when something is new: "14:05" today, "yesterday", "Tuesday" within a week, "17 December".
pub(super) fn since(ms: i64, now: i64) -> String {
    match days_from(ms, now) {
        -1 => "yesterday".to_owned(),
        -6..=-2 => weekday(ms).to_owned(),
        _ => said_on(ms, now),
    }
}

/// "12 Dec at 08:00", or "12 Dec 2027 at 08:00" in another year.
pub(super) fn date_at(ms: i64) -> String {
    date_at_from(ms, crate::ids::now_ms() as i64)
}

fn date_at_from(ms: i64, now: i64) -> String {
    local(ms).map_or_else(String::new, |(at, _)| format!("{} at {}", dated(at, now), clock(ms)))
}

/// Whether `ms` falls on the day after `now`.
pub(super) fn is_tomorrow(ms: i64, now: i64) -> bool {
    days_from(ms, now) == 1
}

/// The day of a slot ahead, and nothing for today: "Tomorrow", "Fri", "19 Dec".
pub(super) fn slot_day(ms: i64, now: i64) -> Option<String> {
    match (days_from(ms, now), local(ms)) {
        (0, _) | (_, None) => None,
        (1, _) => Some("Tomorrow".to_owned()),
        (2..=6, Some((_, day))) => Some(DAYS[day % 7].to_owned()),
        (_, Some((at, _))) => Some(dated(at, now)),
    }
}

/// A slot ahead: "Today 15:00", "Tomorrow 08:00", "Fri 08:00".
pub(super) fn slot(ms: i64, now: i64) -> String {
    let time = clock(ms);
    match slot_day(ms, now) {
        Some(day) => format!("{day} {time}"),
        None if time.is_empty() => time,
        None => format!("Today {time}"),
    }
}

/// Slots ahead inside a sentence, each day named once: "tomorrow at 08:00 and 09:00, then Wed at 08:00".
pub(super) fn slots_ahead(ahead: &[i64], now: i64) -> String {
    let day = |at: i64| match days_from(at, now) {
        1 => "tomorrow".to_owned(),
        _ => slot_day(at, now).unwrap_or_else(|| "today".to_owned()),
    };
    let days = ahead.chunk_by(|a, b| day(*a) == day(*b)).map(|same| {
        let times: Vec<String> = same.iter().map(|at| clock(*at)).collect();
        let times: Vec<&str> = times.iter().map(String::as_str).collect();
        format!("{} at {}", day(same[0]), name_list(&times))
    });
    days.collect::<Vec<_>>().join(", then ")
}

/// When something goes on: "at 08:00" within a day, else as [`slot`] says it.
pub(super) fn soon(ms: i64, now: i64) -> String {
    if ms - now < 24 * 3_600_000 { format!("at {}", clock(ms)) } else { slot(ms, now) }
}

/// When something ended: "08:05" today, "Yesterday", else "12 Dec".
pub(super) fn ended(ms: i64, now: i64) -> String {
    match (days_from(ms, now), local(ms)) {
        (0, _) | (_, None) => clock(ms),
        (-1, _) => "Yesterday".to_owned(),
        (_, Some((at, _))) => dated(at, now),
    }
}

#[cfg(test)]
#[path = "local_time_tests.rs"]
mod tests;
