//! When a routine runs, in plain words: the picker's modes, their round trip to the host's
//! `Schedule` JSON, and the sentence a stored schedule reads as. A schedule the picker cannot
//! say (a hand-written cron, or an event routine) is kept as the host sent it.

use std::collections::BTreeSet;

use serde_json::Value;

use crate::automations::Schedule;

/// The weekdays as cron numbers them: Sunday is 0.
pub const WEEKDAYS: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];

/// The order the picker lists weekdays in: Monday first.
pub const WEEK: [u8; 7] = [1, 2, 3, 4, 5, 6, 0];

const MINUTE_MS: u64 = 60_000;
const HOUR_MS: u64 = 60 * MINUTE_MS;

/// How often a routine repeats, as the picker offers it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Repeat {
    Day,
    Weekdays,
    Week,
    Month,
    Every,
    Once,
    /// A schedule the picker cannot say. Shown read-only and saved back unchanged.
    Custom,
}

impl Repeat {
    /// The modes a person can pick.
    pub const PICKS: [Repeat; 6] = [
        Repeat::Day,
        Repeat::Weekdays,
        Repeat::Week,
        Repeat::Month,
        Repeat::Every,
        Repeat::Once,
    ];

    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Repeat::Day => "Every day",
            Repeat::Weekdays => "Weekdays",
            Repeat::Week => "Every week",
            Repeat::Month => "Every month",
            Repeat::Every => "Every few minutes or hours",
            Repeat::Once => "Once",
            Repeat::Custom => "Custom",
        }
    }
}

/// The picker's state. Fields a mode does not use keep their last value, so switching modes
/// back and forth loses nothing.
#[derive(Clone, Debug, PartialEq)]
pub struct When {
    pub repeat: Repeat,
    pub hour: u8,
    pub minute: u8,
    /// Weekdays for [`Repeat::Week`], Sunday 0.
    pub days: BTreeSet<u8>,
    /// Days of the month for [`Repeat::Month`], 1 to 31.
    pub dates: BTreeSet<u8>,
    pub every: u32,
    pub every_hours: bool,
    /// The moment for [`Repeat::Once`], epoch ms.
    pub at: i64,
    /// The zone a stored cron runs in. A new routine takes this device's.
    zone: Option<String>,
    /// The first slot a stored interval counts from.
    anchor: Option<i64>,
    /// What the host sent, for [`Repeat::Custom`].
    kept: Option<Value>,
}

impl Default for When {
    /// Every day at 08:00.
    fn default() -> Self {
        Self {
            repeat: Repeat::Day,
            hour: 8,
            minute: 0,
            days: BTreeSet::from([1]),
            dates: BTreeSet::from([1]),
            every: 30,
            every_hours: false,
            at: 0,
            zone: None,
            anchor: None,
            kept: None,
        }
    }
}

impl When {
    /// The picker state of a stored `when`.
    #[must_use]
    pub fn parse(value: &Value) -> When {
        let mut out = When {
            kept: Some(value.clone()),
            ..When::default()
        };
        out.repeat = match serde_json::from_value::<Schedule>(value.clone()) {
            Ok(Schedule::Cron { expr, timezone }) => {
                out.zone = Some(timezone);
                out.read_cron(&expr).unwrap_or(Repeat::Custom)
            }
            Ok(Schedule::Every { every_ms, anchor_ms }) => {
                out.anchor = Some(anchor_ms);
                out.read_every(every_ms).unwrap_or(Repeat::Custom)
            }
            Ok(Schedule::At { at }) => {
                out.at = at;
                Repeat::Once
            }
            Err(_) => Repeat::Custom,
        };
        out
    }

    fn read_every(&mut self, every_ms: u64) -> Option<Repeat> {
        if every_ms == 0 || !every_ms.is_multiple_of(MINUTE_MS) {
            return None;
        }
        self.every_hours = every_ms.is_multiple_of(HOUR_MS);
        let unit = if self.every_hours { HOUR_MS } else { MINUTE_MS };
        self.every = u32::try_from(every_ms / unit).ok()?;
        Some(Repeat::Every)
    }

    fn read_cron(&mut self, expr: &str) -> Option<Repeat> {
        let fields: Vec<&str> = expr.split_whitespace().collect();
        let [minute, hour, dom, month, dow] = fields.as_slice() else {
            return None;
        };
        let (minute, hour) = (number(minute, 0, 59)?, number(hour, 0, 23)?);
        if *month != "*" {
            return None;
        }
        let repeat = match (*dom, *dow) {
            ("*", "*") => Repeat::Day,
            ("*", dow) => {
                let days = day_list(dow)?;
                if days == BTreeSet::from([1, 2, 3, 4, 5]) {
                    Repeat::Weekdays
                } else if days.len() == 7 {
                    Repeat::Day
                } else {
                    self.days = days;
                    Repeat::Week
                }
            }
            (dom, "*") => {
                self.dates = number_list(dom, 1, 31)?;
                Repeat::Month
            }
            _ => return None,
        };
        (self.minute, self.hour) = (minute, hour);
        Some(repeat)
    }

    /// The `when` to save. `zone` is this device's IANA zone, `now` its clock, and `anchor` the
    /// moment a new interval counts from. The error is the line to show under the field.
    pub fn compile(&self, zone: &str, now: i64, anchor: i64) -> Result<Value, &'static str> {
        let zone = self.zone.as_deref().unwrap_or(zone);
        let cron = |dom: &str, dow: &str| Schedule::Cron {
            expr: format!("{} {} {dom} * {dow}", self.minute, self.hour),
            timezone: zone.to_owned(),
        };
        let schedule = match self.repeat {
            Repeat::Custom => return self.kept.clone().ok_or("Choose when it runs."),
            Repeat::Day => cron("*", "*"),
            Repeat::Weekdays => cron("*", "1-5"),
            Repeat::Week if self.days.is_empty() => return Err("Choose at least one day."),
            Repeat::Week => cron("*", &join(&self.days)),
            Repeat::Month if self.dates.is_empty() => {
                return Err("Enter at least one date, like 1, 15.");
            }
            Repeat::Month => cron(&join(&self.dates), "*"),
            Repeat::Every if self.every == 0 => return Err("Enter a number above 0."),
            Repeat::Every => {
                let unit = if self.every_hours { HOUR_MS } else { MINUTE_MS };
                Schedule::Every {
                    every_ms: u64::from(self.every) * unit,
                    anchor_ms: self.anchor.unwrap_or(anchor),
                }
            }
            Repeat::Once if self.at <= now => return Err("Choose a time that hasn't passed."),
            Repeat::Once => Schedule::At { at: self.at },
        };
        serde_json::to_value(schedule).map_err(|_| "Choose when it runs.")
    }

    /// The schedule in plain words, or None for one only the host can describe. `at` prints a
    /// moment ("12 Dec at 08:00"). A cron in another zone than this device's names it.
    #[must_use]
    pub fn words(&self, zone: &str, at: impl Fn(i64) -> String) -> Option<String> {
        let time = format!("{:02}:{:02}", self.hour, self.minute);
        let words = match self.repeat {
            Repeat::Day => format!("Every day at {time}"),
            Repeat::Weekdays => format!("Weekdays at {time}"),
            Repeat::Week => {
                let days: Vec<String> = WEEK
                    .iter()
                    .filter(|day| self.days.contains(*day))
                    .map(|day| format!("{}s", WEEKDAYS[usize::from(*day)]))
                    .collect();
                format!("{} at {time}", and_list(&days)?)
            }
            Repeat::Month => {
                let dates: Vec<String> = self.dates.iter().map(|d| ordinal(*d)).collect();
                format!("The {} at {time}", and_list(&dates)?)
            }
            Repeat::Every => {
                return Some(match (self.every, self.every_hours) {
                    (1, true) => "Every hour".to_owned(),
                    (1, false) => "Every minute".to_owned(),
                    (n, true) => format!("Every {n} hours"),
                    (n, false) => format!("Every {n} minutes"),
                });
            }
            Repeat::Once => return Some(format!("Once, {}", at(self.at))),
            Repeat::Custom => return None,
        };
        Some(match self.zone.as_deref().filter(|own| *own != zone) {
            Some(own) => format!("{words} ({own})"),
            None => words,
        })
    }
}

/// `HH:MM` or `H:MM` on a 24-hour clock.
#[must_use]
pub fn parse_time(text: &str) -> Option<(u8, u8)> {
    let (hour, minute) = text.trim().split_once(':')?;
    if minute.len() != 2 {
        return None;
    }
    Some((number(hour, 0, 23)?, number(minute, 0, 59)?))
}

/// The dates a person typed: "1, 15" or "1 15".
#[must_use]
pub fn parse_dates(text: &str) -> Option<BTreeSet<u8>> {
    let dates: Option<BTreeSet<u8>> = text
        .split([',', ' '])
        .filter(|part| !part.is_empty())
        .map(|part| number(part, 1, 31))
        .collect();
    dates.filter(|dates| !dates.is_empty())
}

/// The date field's text for a set of dates.
#[must_use]
pub fn dates_text(dates: &BTreeSet<u8>) -> String {
    let dates: Vec<String> = dates.iter().map(u8::to_string).collect();
    dates.join(", ")
}

fn number(text: &str, low: u8, high: u8) -> Option<u8> {
    if text.is_empty() || !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    text.parse().ok().filter(|n| (low..=high).contains(n))
}

fn number_list(text: &str, low: u8, high: u8) -> Option<BTreeSet<u8>> {
    text.split(',').map(|part| number(part, low, high)).collect()
}

/// A cron day-of-week field of plain days and ranges: `5`, `1,4`, `1-5`, `MON-FRI`. Sunday
/// may be 0 or 7.
fn day_list(text: &str) -> Option<BTreeSet<u8>> {
    let mut out = BTreeSet::new();
    for part in text.split(',') {
        let (from, to) = part.split_once('-').unwrap_or((part, part));
        let (from, to) = (day_number(from)?, day_number(to)?);
        if from > to {
            return None;
        }
        out.extend((from..=to).map(|day| day % 7));
    }
    Some(out)
}

fn day_number(text: &str) -> Option<u8> {
    number(text, 0, 7).or_else(|| {
        let text = text.to_ascii_lowercase();
        WEEKDAYS
            .iter()
            .position(|day| day[..3].eq_ignore_ascii_case(&text))
            .and_then(|at| u8::try_from(at).ok())
    })
}

fn join(set: &BTreeSet<u8>) -> String {
    let parts: Vec<String> = set.iter().map(u8::to_string).collect();
    parts.join(",")
}

fn and_list(parts: &[String]) -> Option<String> {
    let (last, rest) = parts.split_last()?;
    Some(if rest.is_empty() {
        last.clone()
    } else {
        format!("{} and {last}", rest.join(", "))
    })
}

fn ordinal(n: u8) -> String {
    let suffix = match (n % 10, n % 100) {
        (_, 11..=13) => "th",
        (1, _) => "st",
        (2, _) => "nd",
        (3, _) => "rd",
        _ => "th",
    };
    format!("{n}{suffix}")
}

#[cfg(test)]
#[path = "crew_routine_when_tests.rs"]
mod tests;
