//! The dates and times in a line of a page. A time of day is never news. A date
//! is, such as that of an exam that moves, unless it only says that the page was
//! made today.

use std::sync::LazyLock;

use chrono::{DateTime, Datelike, NaiveDate};
use regex::{Captures, Regex};

const MONTHS: &str =
    "jan(?:uary|uari)?|feb(?:ruary|ruari)?|mar(?:ch|et)?|apr(?:il)?|m(?:a[yi]|ei)|\
    jun[ei]?|jul[yi]?|aug(?:ust)?|agu(?:stus|s)?|sep(?:tember|t)?|o[ck]t(?:ober)?|nov(?:ember)?|\
    de[cs](?:ember)?";
const DAYS: &str = "mon(?:day)?|tue(?:s|sday)?|wed(?:nesday)?|thu(?:rs|rsday)?|fri(?:day)?|\
    sat(?:urday)?|sun(?:day)?|senin|selasa|rabu|kamis|jum'?at|sabtu|minggu|ahad";
const UNITS: &str = "seconds?|minutes?|mins?|hours?|days?|weeks?|months?|years?|\
    detik|menit|jam|hari|minggu|bulan|tahun";
/// A year outside these is some other number behind a month.
const YEARS: std::ops::RangeInclusive<i32> = 1900..=2100;
/// Has a 29 February.
const LEAP_YEAR: i32 = 2000;
/// Stands for a date or a time.
pub(super) const WHEN_SIGN: &str = "\u{1}";

/// A date, a time of day or "3 minutes ago", in English and Indonesian.
static WHEN: LazyLock<Regex> = LazyLock::new(|| {
    let clock = r"\d{1,2}:\d{2}(?::\d{2})?(?:\s*(?:am|pm|wib|wita|wit|utc|gmt))?";
    // "14.05" may be a price, so it needs a word that says it is a time.
    let dotted = r"(?:pukul|jam)\s+\d{1,2}(?:[.:]\d{2})?(?:\s*(?:wib|wita|wit))?|\d{1,2}\.\d{2}\s*(?:wib|wita|wit)";
    let hour = r"\d{1,2}\s*(?:am|pm)";
    let iso = r"(?P<iso>\d{4}-\d{2}-\d{2})(?:t[\d:.]+(?:z|[+-]\d{2}:?\d{2})?)?";
    let numbers = r"(?P<numbers>\d{1,2}[/-]\d{1,2}[/-]\d{2,4}|\d{1,2}\.\d{1,2}\.\d{4})";
    // "30/12", when it is a day: see `is_a_time`.
    let short = r"(?P<short>\d{1,2}/\d{2})";
    let named = format!(
        r"(?P<named>\d{{1,2}}(?:st|nd|rd|th)?\s+(?:{MONTHS})\b\.?(?:\s+\d{{4}})?|(?:{MONTHS})\b\.?\s+\d{{1,2}}(?:st|nd|rd|th)?\b(?:,?\s+\d{{4}})?)"
    );
    let ago = format!(r"(?:\d+|an?|se)\s*(?:{UNITS})\s+(?:ago|(?:yang\s+)?lalu)");
    let words = "just now|baru saja|today|yesterday|hari ini|kemarin";
    let all = format!(
        r"(?i)\b(?:{iso}|{clock}|{dotted}|{hour}|{numbers}|{short}|{named}|{ago}|{words}|{DAYS})\b"
    );
    Regex::new(&all).expect("a fixed pattern")
});

/// `line` with one sign for every date and time, in lower case.
pub(super) fn without(line: &str) -> String {
    let text = WHEN.replace_all(line, |found: &Captures| {
        if is_a_time(found) {
            WHEN_SIGN.to_string()
        } else {
            found[0].to_string()
        }
    });
    text.to_lowercase()
}

/// "15/20" is no day, but a mark or a part of something. "1/2" is not even looked
/// at.
fn is_a_time(found: &Captures) -> bool {
    let short = found.name("short");
    short.is_none_or(|short| !in_short(short.as_str()).is_empty())
}

/// The day of `at_ms` in UTC. Anywhere else it is that day or one next to it.
pub(super) fn day_of(at_ms: i64) -> NaiveDate {
    DateTime::from_timestamp_millis(at_ms)
        .unwrap_or_default()
        .date_naive()
}

/// A line, with its dates apart.
pub(super) struct Dated {
    /// As [`without`] has it.
    pub text: String,
    /// For each sign in `text` the days it can mean: two for "03/04/2026", none
    /// for a time, a weekday or "yesterday".
    dates: Vec<Vec<NaiveDate>>,
}

impl Dated {
    /// The same for two lines whose words and dates are the same.
    pub(super) fn key(&self) -> String {
        let mut key = self.text.clone();
        for date in self.dates.iter().flatten() {
            key.push_str(&format!("{WHEN_SIGN}{date}"));
        }
        key
    }
}

/// The days that dates are read by.
pub(super) struct Days {
    today: NaiveDate,
    /// Those of the looks before.
    looked: Vec<NaiveDate>,
}

impl Days {
    pub(super) fn new(today: NaiveDate, looked: &[NaiveDate]) -> Self {
        Self {
            today,
            looked: looked.to_vec(),
        }
    }

    pub(super) fn read(&self, line: &str) -> Dated {
        let mut dates = Vec::new();
        let text = WHEN.replace_all(line, |found: &Captures| {
            if !is_a_time(found) {
                return found[0].to_string();
            }
            dates.push(self.dates_in(found));
            WHEN_SIGN.to_string()
        });
        let text = text.to_lowercase();
        Dated { text, dates }
    }

    fn dates_in(&self, found: &Captures) -> Vec<NaiveDate> {
        if let Some(iso) = found.name("iso") {
            let date = iso.as_str().parse::<NaiveDate>().ok();
            date.filter(is_likely).into_iter().collect()
        } else if let Some(numbers) = found.name("numbers") {
            in_numbers(numbers.as_str())
        } else if let Some(short) = found.name("short") {
            let days = in_short(short.as_str()).into_iter();
            days.filter_map(|(month, day)| self.nearest(month, day))
                .collect()
        } else if let Some(named) = found.name("named") {
            self.in_words(named.as_str()).into_iter().collect()
        } else {
            Vec::new()
        }
    }

    /// "12 March 2026", "Mar 12th" or "12 Mei". Without a year it is the one
    /// nearest to today.
    fn in_words(&self, text: &str) -> Option<NaiveDate> {
        let (mut day, mut month, mut year) = (None, None, None);
        for word in text.split(|c: char| !c.is_alphanumeric()) {
            let digits: String = word.chars().take_while(char::is_ascii_digit).collect();
            match digits.len() {
                0 => month = month.or_else(|| month_of(word)),
                4 => year = digits.parse::<i32>().ok(),
                _ => day = digits.parse::<u32>().ok(),
            }
        }
        let (day, month) = (day?, month?);
        if let Some(year) = year {
            return date(year, month, day);
        }
        self.nearest(month, day)
    }

    fn nearest(&self, month: u32, day: u32) -> Option<NaiveDate> {
        let this = self.today.year();
        let near = (this - 1..=this + 1).filter_map(|year| date(year, month, day));
        near.min_by_key(|date| (*date - self.today).abs())
    }

    /// Whether a date in `now` is news to one who knows `was`, a line with the
    /// same words. It is not when it is the day of this look and `was` had none
    /// ahead: an update is never dated ahead, and an exam is. Nor when `was` had
    /// the day of a look before, as it then moves along with the days. A date that
    /// may be two days is news when it is so whichever it is.
    pub(super) fn is_news(&self, was: &Dated, now: &Dated) -> bool {
        let mut both = was.dates.iter().zip(&now.dates);
        both.any(|(was, now)| {
            let moves_along = was
                .iter()
                .any(|was| self.looked.iter().any(|look| is_same_day(*was, *look)));
            let is_known = was.is_empty() || now.is_empty();
            let is_known = is_known || now.iter().any(|now| was.contains(now));
            let was_ahead = was.iter().all(|was| (*was - self.today).num_days() > 1);
            let is_today = now.iter().any(|now| is_same_day(*now, self.today));
            !is_known && !moves_along && (was_ahead || !is_today)
        })
    }
}

/// Whether `date` was "today" somewhere on `day`: a site may be in another time
/// zone.
fn is_same_day(date: NaiveDate, day: NaiveDate) -> bool {
    (date - day).num_days().abs() <= 1
}

fn is_likely(date: &NaiveDate) -> bool {
    YEARS.contains(&date.year())
}

fn date(year: i32, month: u32, day: u32) -> Option<NaiveDate> {
    NaiveDate::from_ymd_opt(year, month, day).filter(is_likely)
}

/// "14/03/2026" is one day and "03/04/2026" may be two. With dots the day is
/// always first.
fn in_numbers(text: &str) -> Vec<NaiveDate> {
    let numbers = text.split(['/', '-', '.']).map(str::parse::<u32>);
    let Ok(numbers) = numbers.collect::<Result<Vec<_>, _>>() else {
        return Vec::new();
    };
    let [first, second, year] = numbers[..] else {
        return Vec::new();
    };
    let year = if year < 100 { 2000 + year } else { year };
    let year = i32::try_from(year).unwrap_or_default();
    let month_first = date(year, first, second).filter(|_| !text.contains('.'));
    let mut dates: Vec<NaiveDate> = date(year, second, first).into_iter().collect();
    dates.extend(month_first);
    dates.dedup();
    dates
}

/// The month and the day of "30/12", and of "03/04" both ways.
fn in_short(text: &str) -> Vec<(u32, u32)> {
    let numbers = text.split_once('/');
    let numbers = numbers.and_then(|(one, two)| Some((one.parse().ok()?, two.parse().ok()?)));
    let mut days: Vec<(u32, u32)> = numbers
        .into_iter()
        .flat_map(|(one, two)| [(two, one), (one, two)])
        .filter(|(month, day)| date(LEAP_YEAR, *month, *day).is_some())
        .collect();
    days.dedup();
    days
}

/// By its first letters, in English and Indonesian.
fn month_of(word: &str) -> Option<u32> {
    let first: String = word.chars().take(3).collect();
    let month = match first.to_lowercase().as_str() {
        "jan" => 1,
        "feb" => 2,
        "mar" => 3,
        "apr" => 4,
        "may" | "mai" | "mei" => 5,
        "jun" => 6,
        "jul" => 7,
        "aug" | "agu" => 8,
        "sep" => 9,
        "oct" | "okt" => 10,
        "nov" => 11,
        "dec" | "des" => 12,
        _ => return None,
    };
    Some(month)
}

#[cfg(test)]
#[path = "dates_tests.rs"]
mod tests;
