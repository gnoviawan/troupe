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
/// Stands for a date or a time.
const WHEN_SIGN: &str = "\u{1}";

/// A date, a time of day or "3 minutes ago", in English and Indonesian.
static WHEN: LazyLock<Regex> = LazyLock::new(|| {
    let clock = r"\d{1,2}:\d{2}(?::\d{2})?(?:\s*(?:am|pm|wib|wita|wit|utc|gmt))?";
    // "14.05" may be a price, so it needs a word that says it is a time.
    let dotted = r"(?:pukul|jam)\s+\d{1,2}(?:[.:]\d{2})?(?:\s*(?:wib|wita|wit))?|\d{1,2}\.\d{2}\s*(?:wib|wita|wit)";
    let hour = r"\d{1,2}\s*(?:am|pm)";
    let iso = r"(?P<iso>\d{4}-\d{2}-\d{2})(?:t[\d:.]+(?:z|[+-]\d{2}:?\d{2})?)?";
    let numbers = r"(?P<numbers>\d{1,2}[/-]\d{1,2}[/-]\d{2,4}|\d{1,2}\.\d{1,2}\.\d{4})";
    let named = format!(
        r"(?P<named>\d{{1,2}}(?:st|nd|rd|th)?\s+(?:{MONTHS})\b\.?(?:\s+\d{{4}})?|(?:{MONTHS})\b\.?\s+\d{{1,2}}(?:st|nd|rd|th)?\b(?:,?\s+\d{{4}})?)"
    );
    let ago = format!(r"(?:\d+|an?|se)\s*(?:{UNITS})\s+(?:ago|(?:yang\s+)?lalu)");
    let words = "just now|baru saja|today|yesterday|hari ini|kemarin";
    let all = format!(
        r"(?i)\b(?:{iso}|{clock}|{dotted}|{hour}|{numbers}|{named}|{ago}|{words}|{DAYS})\b"
    );
    Regex::new(&all).expect("a fixed pattern")
});

/// `line` with one sign for every date and time, in lower case.
pub(super) fn without(line: &str) -> String {
    WHEN.replace_all(line, WHEN_SIGN).to_lowercase()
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
        for dates in &self.dates {
            if let [date] = dates[..] {
                key.push_str(&format!("{WHEN_SIGN}{date}"));
            }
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
            dates.push(self.dates_in(found));
            WHEN_SIGN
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
        let this = self.today.year();
        let near = (this - 1..=this + 1).filter_map(|year| date(year, month, day));
        near.min_by_key(|date| (*date - self.today).abs())
    }

    /// Whether a date in `now` is news to one who knows `was`, a line with the
    /// same words. It is not when it is the day of this look, when `was` had the
    /// day of a look before, as it then moves along with the days, and when
    /// nobody can say for sure which day it is.
    pub(super) fn is_news(&self, was: &Dated, now: &Dated) -> bool {
        let mut both = was.dates.iter().zip(&now.dates);
        both.any(|(was, now)| {
            let [now] = now[..] else {
                return false;
            };
            let moves_along = was
                .iter()
                .any(|was| self.looked.iter().any(|look| is_same_day(*was, *look)));
            let is_other = !was.is_empty() && !was.contains(&now);
            is_other && !moves_along && !is_same_day(now, self.today)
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
