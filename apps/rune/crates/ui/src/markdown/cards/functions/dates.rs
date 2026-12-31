//! Dates: `YYYY-MM-DD` is a day of the calendar with no time zone; a timestamp or a date with a
//! time is an instant, read on the reader's clock.

use openui_lang::{Value, js};

use super::{Args, World};

const DAY: f64 = 86_400_000.0;
const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
const WEEKDAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];

pub(super) fn call(world: &World, name: &str, args: &Args) -> Result<Option<Value>, String> {
    let day = |name: &str| day_of(world, &args.value(name));
    Ok(Some(match name {
        "Now" => {
            let now = (world.now)();
            let at = (now.rem_euclid(DAY)) as u32;
            let (h, m, s, ms) = (at / 3_600_000, at / 60_000 % 60, at / 1000 % 60, at % 1000);
            Value::Str(format!("{}T{h:02}:{m:02}:{s:02}.{ms:03}Z", iso((now / DAY).floor())?))
        }
        "Today" => Value::Str(iso(local_day(world, (world.now)()))?),
        "FormatDate" => Value::Str(shown(world, &args.value("date"), args.text("style").unwrap_or("date"))?),
        "AddDays" => Value::Str(iso(day("date")? + args.number("days")?.trunc())?),
        "AddMonths" => {
            let (y, m, d) = civil(day("date")?);
            let target = f64::from(m) + args.number("months")?.trunc();
            let last = civil(utc_day(y, target + 1.0, 0.0)?).2;
            Value::Str(iso(utc_day(y, target, f64::from(d.min(last)))?)?)
        }
        "DaysBetween" => Value::Num(day("to")? - day("from")?),
        "MonthsBetween" => {
            let ((y1, m1, d1), (y2, m2, d2)) = (civil(day("from")?), civil(day("to")?));
            let months = (y2 - y1) * 12 + i64::from(m2) - i64::from(m1);
            let short = (months > 0 && d2 < d1) as i64 - (months < 0 && d2 > d1) as i64;
            Value::Num((months - short) as f64)
        }
        "StartOf" => Value::Str(iso(start_of(day("date")?, args.words("unit")?)?)?),
        _ => return Ok(None),
    }))
}

/// The first day of `day`'s week (from Monday), month or year; `day` itself for any other unit.
pub(super) fn start_of(day: f64, unit: &str) -> Result<f64, String> {
    let (y, m, _) = civil(day);
    match unit {
        "week" => Ok(day - f64::from((weekday(day) + 6) % 7)),
        "month" => utc_day(y, f64::from(m), 1.0),
        "year" => utc_day(y, 0.0, 1.0),
        _ => Ok(day),
    }
}

/// The start of the period after the one that starts on `start`.
pub(super) fn next_period(start: f64, unit: &str) -> Result<f64, String> {
    let (y, m, _) = civil(start);
    match unit {
        "week" => Ok(start + 7.0),
        "month" => utc_day(y, f64::from(m) + 1.0, 1.0),
        _ => Ok(start + 1.0),
    }
}

/// `value`'s day on the reader's calendar, in days since 1970-01-01.
pub(super) fn day_of(world: &World, value: &Value) -> Result<f64, String> {
    Ok(match parsed(world, value)? {
        Date::Day(day) => day,
        Date::Instant(at) => local_day(world, at),
    })
}

enum Date {
    /// Days since 1970-01-01.
    Day(f64),
    /// Milliseconds since 1970.
    Instant(f64),
}

fn parsed(world: &World, value: &Value) -> Result<Date, String> {
    let at = match value {
        Value::Num(n) => Some(n.trunc()),
        Value::Str(s) => {
            let text = js::trim(s);
            if let [y, m, d] = text.split('-').collect::<Vec<_>>()[..]
                && let (Some(y), Some(m), Some(d)) = (exactly(y, 4), exactly(m, 2), exactly(d, 2))
            {
                let day = utc_day(y as i64, m - 1.0, d)?;
                let (_, month, date) = civil(day);
                return if (f64::from(month), f64::from(date)) == (m - 1.0, d) { Ok(Date::Day(day)) } else { Err(format!("invalid date \"{s}\"")) };
            }
            iso_instant(world, text).or_else(|| written_instant(world, text))
        }
        _ => None,
    };
    at.filter(|at| at.abs() <= 1e8 * DAY).map(Date::Instant).ok_or_else(|| format!("invalid date \"{}\"", js::to_string(value)))
}

/// `text` as a number of exactly `len` digits.
fn exactly(text: &str, len: usize) -> Option<f64> {
    (text.len() == len).then(|| digits(text))?
}

fn digits(text: &str) -> Option<f64> {
    (!text.is_empty() && text.bytes().all(|b| b.is_ascii_digit())).then(|| text.parse().ok())?
}

/// `2026-10-09T21:30:00Z` and its shorter forms: to the minute or the month, with an offset, or
/// with none for the reader's clock.
fn iso_instant(world: &World, text: &str) -> Option<f64> {
    let (date, time) = text.split_once(['T', 't', ' ']).map_or((text, None), |(date, time)| (date, Some(time)));
    let mut parts = date.split('-');
    let year = exactly(parts.next()?, 4)?;
    let month = parts.next().map_or(Some(1.0), |m| exactly(m, 2)).filter(|m| (1.0..=12.0).contains(m))?;
    let day = parts.next().map_or(Some(1.0), |d| exactly(d, 2)).filter(|d| (1.0..=31.0).contains(d))?;
    if parts.next().is_some() {
        return None;
    }
    let midnight = (days_from(year as i64, month as u32 - 1) + day - 1.0) * DAY;
    let Some(time) = time else { return Some(midnight) };
    let (clock, offset) = match time.strip_suffix(['Z', 'z']) {
        Some(clock) => (clock, Some(0.0)),
        None => match time.rfind(['+', '-']) {
            Some(at) => {
                let (h, m) = time[at + 1..].split_once(':')?;
                let minutes = exactly(h, 2)? * 60.0 + exactly(m, 2)?;
                (&time[..at], Some(if time.as_bytes()[at] == b'-' { -minutes } else { minutes }))
            }
            None => (time, None),
        },
    };
    let at = midnight + clock_time(clock)?;
    Some(match offset {
        Some(minutes) => at - minutes * 60_000.0,
        None => local_instant(world, at),
    })
}

/// `21:30`, `21:30:00` or `21:30:59.987`, in milliseconds. 24:00 ends the day.
fn clock_time(text: &str) -> Option<f64> {
    let mut parts = text.split(':');
    let hours = digits(parts.next()?).filter(|h| *h <= 24.0)?;
    let minutes = exactly(parts.next()?, 2).filter(|m| *m < 60.0)?;
    let seconds = match parts.next() {
        None => 0.0,
        Some(s) => {
            let (whole, rest) = s.split_once('.').unwrap_or((s, "0"));
            digits(rest)?;
            exactly(whole, 2).filter(|s| *s < 60.0)? * 1000.0 + format!("0.{rest}").parse::<f64>().ok()?.mul_add(1000.0, 1e-6).floor()
        }
    };
    let at = hours * 3_600_000.0 + minutes * 60_000.0 + seconds;
    (parts.next().is_none() && at <= DAY).then_some(at)
}

/// The dates people write: `Oct 9, 2026`, `October 9, 2026 9:30 PM`, `Fri, 09 Oct 2026 21:30:00
/// GMT`, `10/09/2026` and `2026/10/09`.
fn written_instant(world: &World, text: &str) -> Option<f64> {
    let (mut month, mut numbers, mut time, mut half, mut utc) = (None, Vec::new(), 0.0, None, false);
    for word in text.split(|c: char| js::is_space(c) || c == ',').filter(|word| !word.is_empty()) {
        let lower = word.trim_end_matches('.').to_lowercase();
        let named = |names: &[&str]| (lower.len() >= 3).then(|| names.iter().position(|name| name.to_lowercase().starts_with(&lower)))?;
        if let Some(n) = named(&MONTHS) {
            month = Some(n as f64);
        } else if matches!(lower.as_str(), "am" | "pm") {
            half = Some(lower == "pm");
        } else if matches!(lower.as_str(), "gmt" | "utc" | "z") {
            utc = true;
        } else if word.contains(':') {
            time = clock_time(word)?;
        } else if let [a, b, c] = word.split('/').collect::<Vec<_>>()[..] {
            let year_first = a.len() == 4;
            let (y, m, d) = if year_first { (a, b, c) } else { (c, a, b) };
            exactly(y, 4)?;
            month = Some(digits(m)? - 1.0);
            numbers = vec![digits(d)?, digits(y)?];
        } else if named(&WEEKDAYS).is_none() {
            numbers.push(digits(word)?);
        }
    }
    let (&[day, year], Some(month)) = (&numbers[..], month) else { return None };
    if !(1.0..=31.0).contains(&day) || !(0.0..12.0).contains(&month) || year < 1000.0 {
        return None;
    }
    if let Some(afternoon) = half {
        let hour = (time / 3_600_000.0).floor();
        if !(1.0..=12.0).contains(&hour) {
            return None;
        }
        time += 3_600_000.0 * (if afternoon { 12.0 } else { 0.0 } - if hour == 12.0 { 12.0 } else { 0.0 });
    }
    let at = (days_from(year as i64, month as u32) + day - 1.0) * DAY + time;
    Some(if utc { at } else { local_instant(world, at) })
}

/// The instant the reader's clock shows `at` (milliseconds as if it were UTC). A time the clock
/// skips or shows twice counts by the offset from before the change.
fn local_instant(world: &World, at: f64) -> f64 {
    let (before, after) = ((world.offset)(at - DAY), (world.offset)(at + DAY));
    if (world.offset)(at - before) != before && (world.offset)(at - after) == after { at - after } else { at - before }
}

fn local_day(world: &World, at: f64) -> f64 {
    ((at + (world.offset)(at)) / DAY).floor()
}

fn shown(world: &World, value: &Value, style: &str) -> Result<String, String> {
    let at = match parsed(world, value)? {
        Date::Day(day) => day * DAY,
        Date::Instant(at) => at + (world.offset)(at),
    };
    let day = (at / DAY).floor();
    let (y, m, d) = civil(day);
    let (month, weekday) = (MONTHS[m as usize], WEEKDAYS[weekday(day) as usize]);
    let minute = (at.rem_euclid(DAY) / 60_000.0) as u32;
    let time = format!("{}:{:02} {}", (minute / 60 + 11) % 12 + 1, minute % 60, if minute < 720 { "AM" } else { "PM" });
    Ok(match style {
        "short" => format!("{} {d}", &month[..3]),
        "long" => format!("{weekday}, {month} {d}, {y}"),
        "weekday" => weekday[..3].to_owned(),
        "month" => format!("{} {y}", &month[..3]),
        "time" => time,
        "datetime" => format!("{} {d}, {time}", &month[..3]),
        "iso" => iso(day)?,
        _ => format!("{} {d}, {y}", &month[..3]),
    })
}

/// 0 for Sunday.
fn weekday(day: f64) -> u32 {
    (day + 4.0).rem_euclid(7.0) as u32
}

/// `YYYY-MM-DD`, for a day JavaScript can hold and write in four digits.
pub(super) fn iso(day: f64) -> Result<String, String> {
    match civil(day) {
        (y @ 0..=9999, m, d) if day.abs() <= 1e8 => Ok(format!("{y:04}-{:02}-{d:02}", m + 1)),
        _ => Err("the date is out of range".to_owned()),
    }
}

/// The day `date` of a month counted from January of `year`, which may be past the year's or the
/// month's end. As in JavaScript, years 0 to 99 are 1900 to 1999.
fn utc_day(year: i64, month: f64, date: f64) -> Result<f64, String> {
    if month.abs() > 1e7 {
        return Err("the date is out of range".to_owned());
    }
    let year = if (0..100).contains(&year) { year + 1900 } else { year } + (month / 12.0).floor() as i64;
    Ok(days_from(year, month.rem_euclid(12.0) as u32) + date - 1.0)
}

/// Days from 1970-01-01 to the first of a month (0 for January).
fn days_from(year: i64, month: u32) -> f64 {
    // Years from March, so that a leap day is a year's last.
    let (y, m) = if month < 2 { (year - 1, i64::from(month) + 10) } else { (year, i64::from(month) - 2) };
    (365 * y + y.div_euclid(4) - y.div_euclid(100) + y.div_euclid(400) + (153 * m + 2) / 5 - 719_468) as f64
}

/// Year, month (0 for January) and day of a day since 1970-01-01.
fn civil(day: f64) -> (i64, u32, u32) {
    let z = day.clamp(-1.1e8, 1.1e8) as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let m = (5 * doy + 2) / 153;
    let (year, month) = if m < 10 { (0, m + 2) } else { (1, m - 10) };
    (yoe + era * 400 + year, month as u32, (doy - (153 * m + 2) / 5 + 1) as u32)
}
