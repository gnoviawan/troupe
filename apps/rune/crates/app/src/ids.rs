//! Random ids and the wall clock, per target: the browser's `Math.random` and `Date.now`, or
//! the process's seeded hasher and `SystemTime` natively.

/// A UUID v4 in its 8-4-4-4-12 text form, as `crypto.randomUUID` prints it.
pub fn uuid() -> String {
    let mut b = [0u8; 16];
    for chunk in b.chunks_mut(4) {
        chunk.copy_from_slice(&random_u32().to_le_bytes());
    }
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    let hex: String = b.iter().map(|x| format!("{x:02x}")).collect();
    format!(
        "{}-{}-{}-{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32]
    )
}

/// 64 random bits, for picks such as a new teammate's face.
pub fn random_u64() -> u64 {
    (u64::from(random_u32()) << 32) | u64::from(random_u32())
}

#[cfg(target_arch = "wasm32")]
fn random_u32() -> u32 {
    (js_sys::Math::random() * f64::from(u32::MAX)) as u32
}

#[cfg(not(target_arch = "wasm32"))]
fn random_u32() -> u32 {
    use std::hash::{BuildHasher, Hasher};
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u64(COUNTER.fetch_add(1, Ordering::Relaxed));
    h.write_u128(now_ms() as u128);
    h.finish() as u32
}

/// Milliseconds since the epoch.
#[cfg(target_arch = "wasm32")]
pub fn now_ms() -> f64 {
    js_sys::Date::now()
}

#[cfg(not(target_arch = "wasm32"))]
pub fn now_ms() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0.0, |d| d.as_millis() as f64)
}

/// A chat row's age, as `formatRailRelativeTime` prints it: `now`, `5m`, `3h`, `2d`, `4mo`, `1y`.
pub fn age(now_ms: f64, then_ms: f64) -> String {
    match age_parts(now_ms, then_ms) {
        (_, "") => "now".to_owned(),
        (n, unit) => format!("{n}{unit}"),
    }
}

/// The count and unit [`age`] prints (`""` for "now"): equal parts print the same label, so a
/// view keyed by them rebuilds only when a label would change.
pub fn age_parts(now_ms: f64, then_ms: f64) -> (u64, &'static str) {
    let minutes = ((now_ms - then_ms) / 60_000.0).max(0.0).floor() as u64;
    match minutes {
        0 => (0, ""),
        m if m < 60 => (m, "m"),
        m if m < 60 * 24 => (m / 60, "h"),
        m if m < 60 * 24 * 30 => (m / (60 * 24), "d"),
        m if m < 60 * 24 * 360 => (m / (60 * 24 * 30), "mo"),
        m => ((m / (60 * 24 * 365)).max(1), "y"),
    }
}

/// A time of day as the phone's Recents rows print it (`4:30 AM`), in the user's local time
/// zone: the browser's default locale and zone on the web (`toLocaleTimeString(undefined, …)`),
/// the system zone natively.
pub fn clock_time(ms: f64) -> String {
    #[cfg(target_arch = "wasm32")]
    {
        let date = js_sys::Date::new(&wasm_bindgen::JsValue::from_f64(ms));
        let options = js_sys::Object::new();
        let _ = js_sys::Reflect::set(&options, &"hour".into(), &"numeric".into());
        let _ = js_sys::Reflect::set(&options, &"minute".into(), &"2-digit".into());
        default_locale_string(&date, "toLocaleTimeString", &options)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        clock_time_in(ms, &local_zone())
    }
}

/// The midnight that starts the day `ms` falls in, in the user's local time zone.
pub fn day_start(ms: f64) -> f64 {
    #[cfg(target_arch = "wasm32")]
    {
        let date = js_sys::Date::new(&wasm_bindgen::JsValue::from_f64(ms));
        date.set_hours(0);
        date.set_minutes(0);
        date.set_seconds(0);
        date.set_milliseconds(0);
        date.get_time()
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        day_start_in(ms, &local_zone())
    }
}

/// Minutes east of UTC of the user's local time zone at `ms`.
pub fn utc_offset_minutes(ms: f64) -> i32 {
    #[cfg(target_arch = "wasm32")]
    {
        // JavaScript counts the minutes west.
        -(js_sys::Date::new(&wasm_bindgen::JsValue::from_f64(ms)).get_timezone_offset() as i32)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        local(ms, &chrono::Local).map_or(0, |at| at.offset().local_minus_utc() / 60)
    }
}

/// The midnights of today and yesterday, for the Recents groups (`startOfToday`,
/// `startOfYesterday`).
pub fn days(now_ms: f64) -> model::phone_shell::Days {
    let today = day_start(now_ms);
    model::phone_shell::Days { today, yesterday: day_start(today - 1.0) }
}

/// A date as `toLocaleDateString(undefined, { month: 'short', day: 'numeric' })` prints it
/// (`Nov 3`), with the year (`Nov 3, 2025`) when it is not `now`'s; local time zone.
pub fn short_date(ms: f64, now_ms: f64) -> String {
    #[cfg(target_arch = "wasm32")]
    {
        let date = js_sys::Date::new(&wasm_bindgen::JsValue::from_f64(ms));
        let now = js_sys::Date::new(&wasm_bindgen::JsValue::from_f64(now_ms));
        let options = js_sys::Object::new();
        let _ = js_sys::Reflect::set(&options, &"month".into(), &"short".into());
        let _ = js_sys::Reflect::set(&options, &"day".into(), &"numeric".into());
        if date.get_full_year() != now.get_full_year() {
            let _ = js_sys::Reflect::set(&options, &"year".into(), &"numeric".into());
        }
        default_locale_string(&date, "toLocaleDateString", &options)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        short_date_in(ms, now_ms, &local_zone())
    }
}

/// A date as `toLocaleDateString(undefined, { month: 'short', day: 'numeric', year: 'numeric' })`
/// prints it (`Nov 3, 2025`), in the local time zone.
pub fn short_date_with_year(ms: f64) -> String {
    #[cfg(target_arch = "wasm32")]
    {
        let date = js_sys::Date::new(&wasm_bindgen::JsValue::from_f64(ms));
        let options = js_sys::Object::new();
        let _ = js_sys::Reflect::set(&options, &"month".into(), &"short".into());
        let _ = js_sys::Reflect::set(&options, &"day".into(), &"numeric".into());
        let _ = js_sys::Reflect::set(&options, &"year".into(), &"numeric".into());
        default_locale_string(&date, "toLocaleDateString", &options)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        short_date_with_year_in(ms, &local_zone())
    }
}

/// A date and time as `toLocaleString(undefined, { year: 'numeric', month: 'short',
/// day: 'numeric', hour: '2-digit', minute: '2-digit' })` prints it, in the user's local time
/// zone and the system's locale (`Dec 10, 2026, 02:16 PM` in en-US).
pub fn long_datetime(ms: f64) -> String {
    #[cfg(target_arch = "wasm32")]
    {
        let date = js_sys::Date::new(&wasm_bindgen::JsValue::from_f64(ms));
        let options = js_sys::Object::new();
        let _ = js_sys::Reflect::set(&options, &"year".into(), &"numeric".into());
        let _ = js_sys::Reflect::set(&options, &"month".into(), &"short".into());
        let _ = js_sys::Reflect::set(&options, &"day".into(), &"numeric".into());
        let _ = js_sys::Reflect::set(&options, &"hour".into(), &"2-digit".into());
        let _ = js_sys::Reflect::set(&options, &"minute".into(), &"2-digit".into());
        default_locale_string(&date, "toLocaleString", &options)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        long_datetime_in(ms, &local_zone())
    }
}

/// `date[method](undefined, options)`: the browser's default locale, as React passes no
/// locale. js-sys's typed bindings only take a locale string, so the call goes through
/// `Reflect`.
#[cfg(target_arch = "wasm32")]
fn default_locale_string(date: &js_sys::Date, method: &str, options: &js_sys::Object) -> String {
    use wasm_bindgen::JsCast;
    let Some(f) = js_sys::Reflect::get(date, &method.into()).ok().and_then(|f| f.dyn_into::<js_sys::Function>().ok()) else {
        return String::new();
    };
    f.call2(date, &wasm_bindgen::JsValue::UNDEFINED, options).ok().and_then(|v| v.as_string()).unwrap_or_default()
}

/// The zone every day and hour of the app is told in.
#[cfg(all(not(target_arch = "wasm32"), not(test)))]
pub(crate) fn local_zone() -> chrono::Local {
    chrono::Local
}

/// A test run that begins near midnight takes a zone six hours away. "Twelve minutes ago" is yesterday
/// just after midnight, and a scene then has a line for another day in it. It is a zone that exists:
/// from twelve hours ahead on, noon in Greenwich is the next day, and tests have days that are fixed.
#[cfg(all(not(target_arch = "wasm32"), test))]
pub(crate) fn local_zone() -> chrono::FixedOffset {
    use chrono::Timelike;
    static ZONE: std::sync::OnceLock<chrono::FixedOffset> = std::sync::OnceLock::new();
    *ZONE.get_or_init(|| {
        let now = chrono::Local::now();
        let (here, away) = (now.offset().local_minus_utc(), 6 * 3_600);
        let zone = match now.hour() {
            4..22 => here,
            _ if here < away => here + away,
            _ => here - away,
        };
        chrono::FixedOffset::east_opt(zone).expect("under a day")
    })
}

#[cfg(not(target_arch = "wasm32"))]
fn local<Tz: chrono::TimeZone>(ms: f64, tz: &Tz) -> Option<chrono::DateTime<Tz>> {
    tz.timestamp_millis_opt(ms as i64).single()
}

/// [`clock_time`] in the zone `tz` (`4:30 AM`, the en-US 12-hour form).
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn clock_time_in<Tz: chrono::TimeZone>(ms: f64, tz: &Tz) -> String {
    use chrono::Timelike;
    let Some(at) = local(ms, tz) else { return String::new() };
    let (pm, h12) = at.hour12();
    format!("{h12}:{:02} {}", at.minute(), if pm { "PM" } else { "AM" })
}

/// [`day_start`] in the zone `tz`. A midnight a clock change skips starts at the earliest time
/// that day has.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn day_start_in<Tz: chrono::TimeZone>(ms: f64, tz: &Tz) -> f64 {
    let Some(at) = local(ms, tz) else { return ms };
    let date = at.date_naive();
    let start = (0..24)
        .filter_map(|h| date.and_hms_opt(h, 0, 0))
        .find_map(|naive| tz.from_local_datetime(&naive).earliest());
    start.map_or(ms, |start| start.timestamp_millis() as f64)
}

/// [`short_date`] in the zone `tz`.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn short_date_in<Tz: chrono::TimeZone>(ms: f64, now_ms: f64, tz: &Tz) -> String {
    use chrono::Datelike;
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let (Some(at), Some(now)) = (local(ms, tz), local(now_ms, tz)) else { return String::new() };
    let name = MONTHS[at.month0() as usize];
    if at.year() == now.year() { format!("{name} {}", at.day()) } else { format!("{name} {}, {}", at.day(), at.year()) }
}

/// [`short_date_with_year`] in the zone `tz`.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn short_date_with_year_in<Tz: chrono::TimeZone>(ms: f64, tz: &Tz) -> String {
    use chrono::Datelike;
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let Some(at) = local(ms, tz) else { return String::new() };
    let name = MONTHS[at.month0() as usize];
    format!("{name} {}, {}", at.day(), at.year())
}

/// Where a locale puts a date's parts, as CLDR's `short` date patterns do.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DateOrder {
    MonthDayYear,
    DayMonthYear,
    YearMonthDay,
}

/// The two things [`long_datetime_in`] takes from the system locale: the date's order and
/// whether the clock is 24-hour (`toLocaleString` follows both; en-US is month-first, 12-hour).
#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct DateStyle {
    pub order: DateOrder,
    pub hour24: bool,
}

#[cfg(not(target_arch = "wasm32"))]
impl DateStyle {
    /// en-US: `Nov 14, 2023, 02:13 PM`, the form every native date printed before the locale
    /// was read.
    pub(crate) const EN_US: DateStyle = DateStyle { order: DateOrder::MonthDayYear, hour24: false };

    /// The layout a BCP 47 tag asks for, approximating CLDR's common short patterns: US-style
    /// month-first 12-hour only where CLDR has it, year-first where those locales do, day-first
    /// elsewhere. An empty, `C`/`POSIX` or unknown tag is en-US.
    pub(crate) fn for_locale(tag: &str) -> DateStyle {
        let tag = tag.replace('_', "-");
        let mut parts = tag.split('-');
        let lang = parts.next().unwrap_or_default().to_ascii_lowercase();
        if lang.is_empty() || lang == "c" || lang == "posix" {
            return DateStyle::EN_US;
        }
        // The region is the first 2-letter or 3-digit subtag after the language (script tags
        // are 4 letters); a tag with none is judged by its language.
        let region = parts
            .find(|p| p.len() == 2 || (p.len() == 3 && p.chars().all(|c| c.is_ascii_digit())))
            .unwrap_or_default()
            .to_ascii_uppercase();
        if region.is_empty() && lang == "en" {
            // A browser resolves bare `en` to en-US patterns.
            return DateStyle::EN_US;
        }
        let is = |list: &[&str]| list.contains(&region.as_str());
        let says = |list: &[&str]| is(list) || list.contains(&lang.as_str());

        if says(&["US", "PH", "BZ", "FM", "MH", "PW"]) {
            return DateStyle { order: DateOrder::MonthDayYear, hour24: false };
        }
        let order = if says(&["CN", "TW", "HK", "MO", "JP", "KR", "KP", "HU", "LT", "SE", "IR", "BT", "MN", "ja", "zh", "ko"]) {
            DateOrder::YearMonthDay
        } else {
            DateOrder::DayMonthYear
        };
        // CLDR's common `h12` regions; every other locale reads a 24-hour clock.
        let hour24 = !is(&["CA", "AU", "NZ", "IN", "EG", "SA", "YE", "CO", "MX", "PR", "DO", "KR", "TW", "HK", "MO"]);
        DateStyle { order, hour24 }
    }
}

/// [`long_datetime`] in the zone `tz` (`Dec 10, 2026, 02:16 PM`, the en-US form), laid out
/// for `style`.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn long_datetime_styled_in<Tz: chrono::TimeZone>(ms: f64, tz: &Tz, style: DateStyle) -> String {
    use chrono::{Datelike, Timelike};
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let Some(at) = local(ms, tz) else { return String::new() };
    let (pm, h12) = at.hour12();
    let month = MONTHS[at.month0() as usize];
    let (day, year, minute) = (at.day(), at.year(), at.minute());
    if style == DateStyle::EN_US {
        return format!("{month} {day}, {year}, {h12:02}:{minute:02} {}", if pm { "PM" } else { "AM" });
    }
    let clock = if style.hour24 {
        format!("{:02}:{minute:02}", at.hour())
    } else {
        format!("{h12}:{minute:02} {}", if pm { "PM" } else { "AM" })
    };
    match style.order {
        DateOrder::DayMonthYear => format!("{day} {month} {year}, {clock}"),
        DateOrder::YearMonthDay => format!("{year}-{:02}-{day:02} {clock}", at.month()),
        DateOrder::MonthDayYear => format!("{month} {day}, {year}, {clock}"),
    }
}

/// [`long_datetime`] in the zone `tz`, laid out for the system locale.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn long_datetime_in<Tz: chrono::TimeZone>(ms: f64, tz: &Tz) -> String {
    long_datetime_styled_in(ms, tz, DateStyle::for_locale(&system_locale()))
}

/// The system's BCP 47 locale tag (`en-US`, `de-DE`), empty when the platform gives none.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn system_locale() -> String {
    sys_locale::get_locale().unwrap_or_default()
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "ids_tests.rs"]
mod tests;
