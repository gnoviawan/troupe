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
    let minutes = ((now_ms - then_ms) / 60_000.0).max(0.0).floor() as u64;
    match minutes {
        0 => "now".to_owned(),
        m if m < 60 => format!("{m}m"),
        m if m < 60 * 24 => format!("{}h", m / 60),
        m if m < 60 * 24 * 30 => format!("{}d", m / (60 * 24)),
        m if m < 60 * 24 * 360 => format!("{}mo", m / (60 * 24 * 30)),
        m => format!("{}y", (m / (60 * 24 * 365)).max(1)),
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
        clock_time_in(ms, &chrono::Local)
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
        day_start_in(ms, &chrono::Local)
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
        short_date_in(ms, now_ms, &chrono::Local)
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
        short_date_with_year_in(ms, &chrono::Local)
    }
}

/// A date and time as `toLocaleString(undefined, { year: 'numeric', month: 'short',
/// day: 'numeric', hour: '2-digit', minute: '2-digit' })` prints it
/// (`Dec 10, 2026, 02:16 PM`), in the user's local time zone.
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
        long_datetime_in(ms, &chrono::Local)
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

/// [`long_datetime`] in the zone `tz` (`Dec 10, 2026, 02:16 PM`, the en-US form).
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn long_datetime_in<Tz: chrono::TimeZone>(ms: f64, tz: &Tz) -> String {
    use chrono::{Datelike, Timelike};
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let Some(at) = local(ms, tz) else { return String::new() };
    let (pm, h12) = at.hour12();
    format!(
        "{} {}, {}, {h12:02}:{:02} {}",
        MONTHS[at.month0() as usize],
        at.day(),
        at.year(),
        at.minute(),
        if pm { "PM" } else { "AM" }
    )
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "ids_tests.rs"]
mod tests;
