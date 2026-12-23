//! How often a routine that an app starts is checked, between which hours, and the words it reads
//! as. What it checks is in `crew_app_source`.

use serde::Deserialize;
use serde_json::Value;

use crate::crew_app_source::readable;

const MINUTE: u64 = 60_000;
const HOUR: u64 = 60 * MINUTE;

/// The choices of "Check every". The host takes 5 minutes to 24 hours.
pub const CADENCES: [u64; 9] =
    [5 * MINUTE, 10 * MINUTE, 15 * MINUTE, 30 * MINUTE, HOUR, 3 * HOUR, 6 * HOUR, 12 * HOUR, DAY];
const DAY: u64 = 24 * HOUR;
pub const DEFAULT_CADENCE: u64 = 10 * MINUTE;

/// The hours an app is checked in, as the host stores them.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct ActiveHours {
    /// `HH:MM`
    pub from: String,
    pub to: String,
    pub timezone: String,
}

impl ActiveHours {
    /// "08:00 to 20:00", with their zone where the device is in another.
    #[must_use]
    pub fn words(&self, zone: &str) -> String {
        let hours = format!("{} to {}", self.from, self.to);
        if self.timezone == zone { hours } else { format!("{hours} ({})", self.timezone) }
    }
}

#[must_use]
pub fn active_hours(when: &Value) -> Option<ActiveHours> {
    ActiveHours::deserialize(when.get("active_hours")?).ok()
}

#[must_use]
pub fn every_ms(when: &Value) -> Option<u64> {
    when.get("every_ms").and_then(Value::as_u64)
}

/// "10 minutes", "an hour" when `short`, else "1 hour".
fn span(ms: u64, short: bool) -> String {
    let count = |n: u64, unit: &str| match n {
        1 if short => format!("{} {unit}", if unit == "hour" { "an" } else { "a" }),
        1 => format!("1 {unit}"),
        n => format!("{n} {unit}s"),
    };
    if short && ms == DAY {
        count(1, "day")
    } else if ms >= HOUR && ms.is_multiple_of(HOUR) {
        count(ms / HOUR, "hour")
    } else if ms >= MINUTE && ms.is_multiple_of(MINUTE) {
        count(ms / MINUTE, "minute")
    } else {
        count(ms / 1000, "second")
    }
}

/// A choice of "Check every": "10 minutes", "1 hour", "24 hours".
#[must_use]
pub fn every_words(ms: u64) -> String {
    span(ms, false)
}

/// How soon after something arrives a routine starts: "within 10 minutes", "within an hour".
#[must_use]
pub fn within_words(ms: u64) -> String {
    format!("within {}", span(ms, true))
}

/// The name the host gave the app in its label of an event routine.
#[must_use]
pub fn app_name<'a>(when: &Value, label: &'a str) -> Option<&'a str> {
    let tool = when.get("tool").and_then(Value::as_str)?;
    let rest = label.strip_prefix("When ")?;
    let end = rest.rfind(&format!(" has something new ({tool})"))?;
    Some(&rest[..end])
}

/// The host's label in plain words: "When Mail has something new (Search mail), within 10
/// minutes, 08:00 to 20:00". None when the label or the trigger is not one this client knows.
pub(crate) fn row_words(when: &Value, label: &str, zone: &str) -> Option<String> {
    let app = app_name(when, label)?;
    let tool = readable(when.get("tool")?.as_str()?);
    let within = within_words(every_ms(when)?);
    let hours = active_hours(when).map_or_else(String::new, |hours| format!(", {}", hours.words(zone)));
    Some(format!("When {app} has something new ({tool}), {within}{hours}"))
}

#[cfg(test)]
#[path = "crew_routine_event_tests.rs"]
mod tests;
