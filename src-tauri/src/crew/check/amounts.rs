//! Numbers, those that are money, and those that do not fit the talk.
//!
//! "3.500" is 3,500 in one country and 3.5 in another, and a text does not say
//! which. So every way to read a number is kept, and one that fits is enough.
//! It speaks only of what is a slip by its form, ten times too much or two
//! digits swapped, and of any amount that is paid and was never heard. That a
//! number is new says nothing otherwise: a discount and a tax are new too.

use std::collections::BTreeSet;
use std::ops::Range;

use serde_json::Value;

use super::{Amount, By, Figure, Figures, Parts, Slip, SlipKind};
use crate::crew::addresses::is_unseen;
use crate::crew::tool_name::word_parts;

const SIGNS: [char; 14] = [
    '$', '€', '£', '¥', '₹', '₩', '฿', '₫', '₱', '₽', '₺', '₪', '₴', '₦',
];
/// Letters in front of a "$".
const DOLLARS: [&str; 9] = ["us", "s", "a", "c", "r", "nz", "hk", "nt", "au"];
const CURRENCIES: [&str; 32] = [
    "rp", "idr", "rupiah", "usd", "dollar", "dollars", "eur", "euro", "euros", "gbp", "pounds",
    "sgd", "myr", "rm", "ringgit", "aud", "cad", "nzd", "jpy", "yen", "cny", "rmb", "inr",
    "rupees", "thb", "baht", "php", "vnd", "krw", "hkd", "twd", "chf",
];
/// Behind "$20" they say which dollar it is.
const DOLLAR_CODES: [&str; 7] = ["usd", "aud", "cad", "nzd", "sgd", "hkd", "twd"];
/// Apps whose tools take the amount in hundredths.
const COUNT_IN_CENTS: [&str; 7] = [
    "stripe",
    "square",
    "paddle",
    "adyen",
    "razorpay",
    "paystack",
    "lemonsqueezy",
];

/// The longest number that is an amount. Longer ones name something.
const MOST_DIGITS: usize = 15;
/// 1 as a reading.
const ONE: u64 = 100;
/// The smallest amount that is one without a word for money.
const FEWEST: u64 = 100 * ONE;
/// The largest reading.
const MOST: u64 = 1_000_000_000_000_000 * ONE;

/// Different amounts that tools gave in one answer. Of more, one is ten times
/// another by chance.
const MOST_READ: usize = 20;
/// What a sum is tried with, so that it stays fast.
const MOST_PRICES: usize = 200;
const MOST_COUNTS: usize = 16;
const LARGEST_COUNT: u64 = 1000 * ONE;

/// Every number in `text`, in its order, also those that are no money. Not
/// those that name something: "0412", "A4", "30.12.2026". One with a currency on
/// either side is money, also when that may be the currency of its neighbour: no
/// amount may be missed here.
pub(super) fn read(text: &str) -> Vec<Amount> {
    let text = seen(text);
    let numbers = numbers(&text);
    let owned = owned(&text, &numbers).into_iter();
    owned
        .zip(&numbers)
        .map(|(stands, number)| Amount {
            shown: text[number.shown(stands)].to_string(),
            readings: number.readings.clone(),
            is_money: number.is_money(),
        })
        .collect()
}

/// An amount in a text of which only the prices count.
pub(crate) struct Money {
    /// Where it stands, with its currency.
    pub at: Range<usize>,
    /// Every way to read it, in hundredths.
    pub readings: Vec<u64>,
    pub stands: Stands,
}

/// Where the currency of an amount stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Stands {
    Before,
    Behind,
    /// On both sides, as in "$20 AUD".
    Around,
    /// Between it and the next number, and nothing tells whose it is.
    MaybeBehind,
    /// Between it and the number before it.
    MaybeBefore,
    /// Its only currency is that of its neighbour: the 12 of "12 Rp 95.000".
    Nowhere,
}

/// The prices in `text`, and `text` without what nobody sees, where they stand.
/// Unlike [`read`] it leaves out a number beside the currency of another one.
pub(crate) fn money_in(text: &str) -> (String, Vec<Money>) {
    let text = seen(text);
    let numbers = numbers(&text);
    let owned = owned(&text, &numbers);
    let money = owned.into_iter().zip(numbers);
    let money = money.filter(|(stands, number)| number.is_money() && *stands != Stands::Nowhere);
    let money = money.map(|(stands, number)| Money {
        at: number.shown(stands),
        readings: number.readings,
        stands,
    });
    let money = money.collect();
    (text, money)
}

fn seen(text: &str) -> String {
    text.chars().filter(|c| !is_unseen(*c)).collect()
}

/// A number and what stands around it, whoever it belongs to.
struct Number {
    /// Its digits.
    at: Range<usize>,
    /// Behind the word that is a part of it, as in "3,5 jt".
    end: usize,
    /// Where the currency in front of it begins.
    before: Option<usize>,
    /// Where the currency behind it ends.
    behind: Option<usize>,
    readings: Vec<u64>,
}

impl Number {
    fn is_money(&self) -> bool {
        self.before.is_some() || self.behind.is_some() || self.end > self.at.end
    }

    fn shown(&self, stands: Stands) -> Range<usize> {
        let before = self.before.unwrap_or(self.at.start);
        let behind = self.behind.unwrap_or(self.end);
        match stands {
            Stands::Before | Stands::MaybeBefore => before..self.end,
            Stands::Behind | Stands::MaybeBehind => self.at.start..behind,
            Stands::Around | Stands::Nowhere => before..behind,
        }
    }

    /// How much it looks like a price: "1.500.000" and "9,99" do, "4512" may be a
    /// year or an order, and "12" is a count.
    fn looks(&self, text: &str) -> usize {
        let digits = &text[self.at.clone()];
        let last = digits.rsplit(['.', ',']).next().unwrap_or_default();
        if self.end > self.at.end || (last.len() < digits.len() && matches!(last.len(), 2 | 3)) {
            2
        } else {
            usize::from(digits.len() > 3)
        }
    }
}

fn numbers(text: &str) -> Vec<Number> {
    let mut found = Vec::new();
    let mut from = 0;
    while let Some(at) = text[from..].find(|c: char| c.is_ascii_digit()) {
        let start = from + at;
        let end = start + length(&text[start..]);
        found.extend(number(text, start, end));
        from = end;
    }
    found
}

/// Whose the currencies between the `numbers` of `text` are. In "Rp 5 Rp 3" and in
/// "5 € 3 €" each has its own, and what is written like a price has the one in "4512
/// Rp 1.500.000".
fn owned(text: &str, numbers: &[Number]) -> Vec<Stands> {
    let mut owned = Vec::with_capacity(numbers.len());
    let mut is_taken = false;
    while owned.len() < numbers.len() {
        let first = owned.len();
        let mut last = first;
        while between(text, numbers, last) == Between::Either {
            last += 1;
        }
        let is_led = numbers[first].before.is_some() && !is_taken;
        is_taken = between(text, numbers, last) == Between::OfFirst;
        let is_followed = numbers[last].behind.is_some();
        let (one, other) = (numbers[first].looks(text), numbers[last].looks(text));
        let (start, middle, end) = if is_led {
            let end = if is_followed {
                Stands::Around
            } else {
                Stands::Before
            };
            (Stands::Before, Stands::Before, end)
        } else if is_followed {
            (Stands::Behind, Stands::Behind, Stands::Behind)
        } else if first == last {
            // "3,5 jt" is money by itself.
            let is_word = numbers[first].end > numbers[first].at.end;
            let alone = if is_word {
                Stands::Behind
            } else {
                Stands::Nowhere
            };
            (alone, alone, alone)
        } else if one < other {
            (Stands::Nowhere, Stands::Before, Stands::Before)
        } else if one > other {
            (Stands::Behind, Stands::Behind, Stands::Nowhere)
        } else {
            (Stands::MaybeBehind, Stands::Before, Stands::MaybeBefore)
        };
        for at in first..=last {
            owned.push(if at == last {
                end
            } else if at == first {
                start
            } else {
                middle
            });
        }
    }
    owned
}

#[derive(PartialEq, Eq)]
enum Between {
    /// No currency that both could have.
    Nothing,
    OfFirst,
    Either,
}

/// What stands between the number `at` and the next one.
fn between(text: &str, numbers: &[Number], at: usize) -> Between {
    let (number, next) = (&numbers[at], numbers.get(at + 1));
    let (Some(end), Some(start)) = (number.behind, next.and_then(|next| next.before)) else {
        return Between::Nothing;
    };
    if start >= end {
        return Between::Nothing;
    }
    // "12€ 3", and "$20 AUD 3": the second only says which dollar it is.
    let is_beside = number.before.is_none() && !text[number.end..].starts_with(is_blank);
    let is_dollar = number.before.is_some_and(|before| {
        let sign = text[before..number.at.start].trim_end_matches(is_blank);
        let code = text[number.end..end].trim().to_lowercase();
        sign.ends_with('$') && DOLLAR_CODES.contains(&&*code)
    });
    if is_beside || is_dollar {
        Between::OfFirst
    } else {
        Between::Either
    }
}

/// What an amount field holds, a number or a text. It is money, whatever stands
/// beside it.
pub(super) fn of_field(value: &Value) -> Option<Amount> {
    match value {
        Value::Number(number) => {
            let reading = match (number.as_i64(), number.as_f64()) {
                (Some(whole), _) => whole.unsigned_abs().checked_mul(ONE)?,
                (None, Some(part)) if part.abs() < MOST as f64 / ONE as f64 => {
                    (part.abs() * ONE as f64).round() as u64
                }
                _ => return None,
            };
            (reading <= MOST).then(|| Amount {
                shown: number.to_string(),
                readings: vec![reading],
                is_money: true,
            })
        }
        Value::String(text) => {
            let mut numbers = read(text).into_iter();
            let amount = numbers.next().filter(|_| numbers.next().is_none())?;
            // "250 g" is none.
            let has_words = text.chars().any(char::is_alphabetic);
            (amount.is_money || !has_words).then_some(Amount {
                is_money: true,
                ..amount
            })
        }
        _ => None,
    }
}

pub(super) fn counts_in_cents(tool_name: &str) -> bool {
    let parts = word_parts(tool_name);
    parts.iter().any(|part| COUNT_IN_CENTS.contains(&&**part))
}

/// At most one for each amount of the request, in their order. After them one
/// for each that differs from what an AI wrote and the user sent.
pub(super) fn slips(parts: &Parts, figures: &Figures) -> Vec<Slip> {
    let found = compare(parts, figures, &[]);
    let mut of_message = Vec::new();
    if !figures.pressed.is_empty() {
        // What would be wrong, had the user typed those words. It stands beside
        // the others and takes the place of none.
        let typed = Figures {
            wrote: [&figures.wrote[..], &figures.pressed].concat(),
            ..figures.clone()
        };
        let pressed = compare(parts, &typed, &figures.pressed);
        let by = |kind: &Option<SlipKind>| kind.as_ref().and_then(SlipKind::than).map(|t| t.by);
        for ((_, kind), pressed) in found.iter().zip(pressed) {
            if by(kind) != Some(By::User) && by(&pressed.1) == Some(By::Message) {
                of_message.push(pressed);
            }
        }
    }
    let slip = |(asked, kind): (&Amount, Option<SlipKind>)| {
        let shown = asked.shown.clone();
        kind.map(|kind| Slip { shown, kind })
    };
    let all = found.into_iter().chain(of_message);
    all.filter_map(slip).collect()
}

/// Each amount of the request once, with what is wrong with it. Those of
/// `figures.wrote` that are in `pressed` are of an AI.
fn compare<'a>(
    parts: &'a Parts,
    figures: &Figures,
    pressed: &[Amount],
) -> Vec<(&'a Amount, Option<SlipKind>)> {
    let talk = Compared::new(parts, figures, pressed);
    let mut seen = BTreeSet::new();
    let mut only = talk.only_written();
    let mut found = Vec::new();
    for asked in parts.amounts.iter().filter(|asked| asked.is_money) {
        if largest(asked) == 0 || !seen.insert(largest(asked)) {
            continue;
        }
        let kind = talk.slip(asked).or_else(|| {
            let than = only.filter(|_| parts.pays && !talk.is_explained(asked))?;
            only = None;
            Some(SlipKind::Other {
                than: figure(than, talk.by(than)),
            })
        });
        let kind = kind.or_else(|| {
            let is_nowhere = parts.pays && figures.heard_all && !talk.is_known(asked);
            (is_nowhere && !talk.is_explained(asked)).then_some(SlipKind::Nowhere)
        });
        found.push((asked, kind));
    }
    found
}

/// A request beside the numbers of its talk.
struct Compared<'a> {
    parts: &'a Parts,
    figures: &'a Figures,
    pressed: &'a [Amount],
    /// Every reading of a number in the request.
    asked: BTreeSet<u64>,
    wrote: BTreeSet<u64>,
    /// `wrote`, and all that was read.
    known: BTreeSet<u64>,
    /// The amounts a tool gave in this answer. Empty when there are too many.
    read: Vec<&'a Amount>,
    /// Known amounts that a sum may be made of.
    prices: BTreeSet<u64>,
    /// How many of something there may be.
    counts: BTreeSet<u64>,
}

impl<'a> Compared<'a> {
    fn new(parts: &'a Parts, figures: &'a Figures, pressed: &'a [Amount]) -> Self {
        let Figures {
            wrote,
            read,
            before,
            ..
        } = figures;
        let known = readings(wrote.iter().chain(read).chain(before));
        let mut prices = BTreeSet::new();
        for price in known.iter().filter(|price| **price >= FEWEST) {
            if prices.len() < MOST_PRICES {
                prices.insert(*price);
            }
        }
        let is_count = |r: &u64| r.is_multiple_of(ONE) && *r > ONE && *r <= LARGEST_COUNT;
        let counts = readings(parts.amounts.iter().chain(wrote));
        let counts = counts.into_iter().filter(is_count).take(MOST_COUNTS);
        let mut read: Vec<&Amount> = read.iter().filter(|a| largest(a) >= FEWEST).collect();
        let values: BTreeSet<u64> = read.iter().map(|amount| largest(amount)).collect();
        if values.len() > MOST_READ {
            read.clear();
        }
        Self {
            parts,
            figures,
            pressed,
            asked: readings(parts.amounts.iter()).into_iter().collect(),
            wrote: readings(wrote.iter()).into_iter().collect(),
            known: known.into_iter().collect(),
            read,
            prices,
            counts: counts.collect(),
        }
    }

    /// A slip by its form, against the user first.
    fn slip(&self, asked: &Amount) -> Option<SlipKind> {
        if self.is_known(asked) {
            return None;
        }
        let mut wrote = self.figures.wrote.iter();
        let slip = wrote.find_map(|own| {
            if !(own.is_money || largest(own) >= FEWEST) || self.stands_in_request(own) {
                return None;
            }
            // "10 kg at 150.000" makes ten times as much.
            self.near(asked, own, self.by(own))
                .filter(|kind| factor(kind).is_none_or(|factor| !self.wrote.contains(&factor)))
        });
        slip.or_else(|| {
            let mut read = self
                .read
                .iter()
                .filter(|read| !self.stands_in_request(read));
            let kind = read.find_map(|read| self.near(asked, read, By::Member))?;
            (!self.is_explained(asked) && !self.is_total(asked)).then_some(kind)
        })
    }

    /// Whose one of `figures.wrote` is.
    fn by(&self, own: &Amount) -> By {
        if self.pressed.contains(own) {
            By::Message
        } else {
            By::User
        }
    }

    /// The only amount the user wrote, unless it stands in the request.
    fn only_written(&self) -> Option<&'a Amount> {
        let mut wrote = self
            .figures
            .wrote
            .iter()
            .filter(|own| is_written_money(own));
        let only = wrote.next()?;
        let is_only = wrote.all(|own| largest(own) == largest(only));
        (is_only && !self.stands_in_request(only)).then_some(only)
    }

    /// Every way to read an amount of the request.
    fn values(&self, asked: &Amount) -> impl Iterator<Item = u64> + '_ {
        let in_cents = self.parts.in_cents;
        let values = asked.readings.clone().into_iter();
        values.flat_map(move |value| {
            let whole = (in_cents && value % 100 == 0).then_some(value / 100);
            [Some(value), whole].into_iter().flatten()
        })
    }

    fn is_known(&self, asked: &Amount) -> bool {
        self.values(asked).any(|value| self.known.contains(&value))
    }

    fn stands_in_request(&self, own: &Amount) -> bool {
        own.readings.iter().any(|reading| {
            let in_cents = self.parts.in_cents && self.asked.contains(&(reading * 100));
            in_cents || self.asked.contains(reading)
        })
    }

    fn near(&self, asked: &Amount, own: &Amount, by: By) -> Option<SlipKind> {
        let (asked, owned) = (largest(asked), largest(own));
        if owned == 0 {
            return None;
        }
        let than = figure(own, by);
        for factor in [10, 100, 1000] {
            if factor == 100 && self.parts.in_cents {
                continue;
            }
            if asked == owned.saturating_mul(u64::from(factor)) {
                return Some(SlipKind::Times { factor, than });
            }
            if owned == asked.saturating_mul(u64::from(factor)) {
                return Some(SlipKind::PartOf { factor, than });
            }
        }
        is_swapped(asked, owned).then_some(SlipKind::Swapped { than })
    }

    /// Whether it is so many of a price, two amounts, or both together.
    fn is_explained(&self, asked: &Amount) -> bool {
        self.values(asked).any(|value| {
            let is_price = |rest: u64| self.prices.contains(&rest);
            self.prices
                .iter()
                .take_while(|price| **price < value)
                .any(|price| {
                    let times = self
                        .counts
                        .iter()
                        .map(|count| price.saturating_mul(count / ONE));
                    let mut times = times.chain([*price]);
                    times.any(|sum| sum == value || (sum < value && is_price(value - sum)))
                })
        })
    }

    /// Whether it may be what the known prices of the request make together,
    /// with a discount, a tax or the shipping: half to twice their sum.
    fn is_total(&self, asked: &Amount) -> bool {
        let mut sum: u64 = 0;
        let mut count = 1;
        for part in &self.parts.amounts {
            if !part.is_money {
                count = (largest(part) / ONE).max(1);
                continue;
            }
            if self.is_known(part) {
                sum = sum.saturating_add(largest(part).saturating_mul(count));
            }
            count = 1;
        }
        (sum / 2..=sum.saturating_mul(2)).contains(&largest(asked))
    }
}

fn readings<'a>(amounts: impl Iterator<Item = &'a Amount>) -> Vec<u64> {
    let readings = amounts.flat_map(|amount| amount.readings.iter().copied());
    readings.collect()
}

/// What most would read: "3.500" as 3,500.
fn largest(amount: &Amount) -> u64 {
    amount.readings.iter().copied().max().unwrap_or_default()
}

fn figure(amount: &Amount, by: By) -> Figure {
    Figure {
        shown: amount.shown.clone(),
        by,
    }
}

impl SlipKind {
    pub(super) fn than(&self) -> Option<&Figure> {
        match self {
            Self::Times { than, .. }
            | Self::PartOf { than, .. }
            | Self::Swapped { than }
            | Self::Other { than } => Some(than),
            Self::Nowhere => None,
        }
    }
}

/// The factor of a slip, as a reading.
fn factor(kind: &SlipKind) -> Option<u64> {
    match kind {
        SlipKind::Times { factor, .. } | SlipKind::PartOf { factor, .. } => {
            Some(u64::from(*factor) * ONE)
        }
        SlipKind::Swapped { .. } | SlipKind::Other { .. } | SlipKind::Nowhere => None,
    }
}

/// Whether a person means money by it: "Refund Rani 175.000".
fn is_written_money(own: &Amount) -> bool {
    own.is_money || (own.shown.contains(['.', ',']) && largest(own) >= 1000 * ONE)
}

/// Whether two neighbouring digits of a whole amount are swapped.
fn is_swapped(one: u64, other: u64) -> bool {
    if !one.is_multiple_of(ONE) || !other.is_multiple_of(ONE) || one.min(other) < 1000 * ONE {
        return false;
    }
    let (one, other) = (one.to_string(), other.to_string());
    let (one, other) = (one.as_bytes(), other.as_bytes());
    if one.len() != other.len() {
        return false;
    }
    let differ: Vec<usize> = (0..one.len()).filter(|at| one[*at] != other[*at]).collect();
    matches!(differ[..], [a, b] if b == a + 1 && one[a] == other[b] && one[b] == other[a])
}

/// How long the number is that `text` begins with: "1.500,00" of "1.500,00.".
fn length(text: &str) -> usize {
    let bytes = text.as_bytes();
    let is_digit = |at: usize| bytes.get(at).is_some_and(u8::is_ascii_digit);
    let mut end = 0;
    while is_digit(end) || (matches!(bytes.get(end), Some(b'.' | b',')) && is_digit(end + 1)) {
        end += 1;
    }
    end
}

/// The number at `start..end` of `text`, with what stands around it. None when it
/// names something.
fn number(text: &str, start: usize, end: usize) -> Option<Number> {
    let before = currency_before(&text[..start]);
    if before.is_none() && is_in_a_name(&text[..start]) {
        return None;
    }
    let (times, word) = money_word(&text[end..], before.is_some());
    let readings = ways_to_read(&text[start..end], times);
    let word = end + word;
    let behind = currency_after(&text[word..]);
    (!readings.is_empty()).then_some(Number {
        at: start..end,
        end: word,
        before,
        behind: (behind > 0).then_some(word + behind),
        readings,
    })
}

/// Whether a number behind `before` is the end of a name, such as "A4". The "x"
/// of "x20" is none.
fn is_in_a_name(before: &str) -> bool {
    let is_name = |c: char| c.is_alphanumeric() || matches!(c, '.' | ',' | '_');
    let before = before.strip_suffix(['x', 'X']).unwrap_or(before);
    before.ends_with(is_name)
}

/// Where the currency in front of a number begins.
fn currency_before(before: &str) -> Option<usize> {
    let before = before.trim_end_matches(is_blank);
    if let Some(rest) = before.strip_suffix(SIGNS) {
        let word = word_at_end(rest);
        let is_dollar = DOLLARS.contains(&&*word.to_lowercase());
        return Some(rest.len() - if is_dollar { word.len() } else { 0 });
    }
    let before = before.strip_suffix('.').unwrap_or(before);
    let word = word_at_end(before);
    is_currency(word).then(|| before.len() - word.len())
}

/// How long the currency behind a number is, with the space in front of it.
fn currency_after(after: &str) -> usize {
    let word = after.trim_start_matches(is_blank);
    let space = after.len() - word.len();
    // In "5 $3" the sign is that of the next one.
    if let Some(rest) = word.strip_prefix(SIGNS) {
        let is_of_next = rest.starts_with(|c: char| c.is_ascii_digit());
        return if is_of_next {
            0
        } else {
            after.len() - rest.len()
        };
    }
    let word = word_at_start(word);
    if is_currency(word) {
        space + word.len()
    } else {
        0
    }
}

/// What a word behind a number makes of it, and how long it is with the space
/// in front of it.
fn money_word(after: &str, has_currency: bool) -> (&'static [u64], usize) {
    let word = after.trim_start_matches(is_blank);
    let space = after.len() - word.len();
    let word = word_at_start(word);
    let times: &[u64] = match &*word.to_lowercase() {
        "rb" | "ribu" => &[1_000],
        // "5 k" may be anything.
        "k" if has_currency || space == 0 => &[1_000],
        "jt" | "juta" | "mio" | "million" => &[1_000_000],
        "miliar" | "milyar" | "billion" | "bn" => &[1_000_000_000],
        // A million in one language and a thousand of them in another.
        "m" if has_currency => &[1_000_000, 1_000_000_000],
        _ => return (&[1], 0),
    };
    (times, space + word.len())
}

pub(in crate::crew) fn is_currency(word: &str) -> bool {
    CURRENCIES.contains(&&*word.to_lowercase())
}

fn is_blank(c: char) -> bool {
    c.is_whitespace() && c != '\n'
}

/// The letters `text` ends with, nothing when they are part of "A4rp".
fn word_at_end(text: &str) -> &str {
    let rest = text.trim_end_matches(char::is_alphabetic);
    if rest.ends_with(char::is_numeric) {
        return "";
    }
    &text[rest.len()..]
}

/// The letters `text` begins with, nothing when they are part of "k2".
fn word_at_start(text: &str) -> &str {
    let rest = text.trim_start_matches(char::is_alphabetic);
    if rest.starts_with(char::is_numeric) {
        return "";
    }
    &text[..text.len() - rest.len()]
}

/// Every way to read `number`, each `times` as much, in hundredths. None for
/// one that names something: a date, a code, a long number.
fn ways_to_read(number: &str, times: &[u64]) -> Vec<u64> {
    let groups: Vec<&str> = number.split(['.', ',']).collect();
    let digits = groups.concat();
    let is_code = groups[0].len() > 1 && groups[0].starts_with('0');
    if is_code || digits.len() > MOST_DIGITS {
        return Vec::new();
    }
    let has = |groups: &[&str], len: usize| groups.iter().all(|group| group.len() == len);
    let mut ways: Vec<(String, &str)> = Vec::new();
    match &groups[..] {
        [_] => ways.push((digits, "")),
        [first, second] => {
            if first.len() <= 3 && second.len() == 3 {
                ways.push((digits, ""));
            }
            ways.push(((*first).to_string(), *second));
        }
        [first, middle @ .., last] => {
            let is_thousands = first.len() <= 3 && has(middle, 3);
            // As in India: "1,50,000".
            let is_lakhs = first.len() <= 2 && has(middle, 2);
            if last.len() == 3 && (is_thousands || is_lakhs) {
                ways.push((digits, ""));
            } else if last.len() <= 2 && is_thousands {
                ways.push((groups[..groups.len() - 1].concat(), *last));
            }
        }
        [] => {}
    }
    let readings = ways.iter().flat_map(|(whole, part)| {
        let read = move |times: &u64| in_hundredths(whole, part, *times);
        times.iter().filter_map(read)
    });
    readings.collect()
}

/// `whole.part` times `times`. At most 15 digits and a billion, which fit.
fn in_hundredths(whole: &str, part: &str, times: u64) -> Option<u64> {
    let digits: u128 = format!("{whole}{part}").parse().ok()?;
    let scale = 10_u128.pow(u32::try_from(part.len()).ok()?);
    let reading = digits * u128::from(times) * u128::from(ONE) / scale;
    u64::try_from(reading)
        .ok()
        .filter(|reading| *reading <= MOST)
}

#[cfg(test)]
#[path = "amounts_tests.rs"]
mod tests;
