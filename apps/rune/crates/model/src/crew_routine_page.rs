//! A routine that watches a page or a price: what it watches, how money reads and is typed, and why
//! a page cannot be watched. The host looks and compares; nothing here reads a page.

use serde::Deserialize;
use serde_json::Value;
use troupe_protocol::ws::{CrewAmount, CrewPagePrice, CrewPageProblem};

use crate::crew_room_words::name_list;
use crate::crew_routine_event::{active_hours, every_ms, often_words};
use crate::crew_routines::Remedy;

const MINUTE: u64 = 60_000;
const HOUR: u64 = 60 * MINUTE;

/// The choices of how often to look. The host takes 15 minutes to 24 hours.
pub const CADENCES: [u64; 7] = [15 * MINUTE, 30 * MINUTE, HOUR, 3 * HOUR, 6 * HOUR, 12 * HOUR, 24 * HOUR];
pub const DEFAULT_CADENCE: u64 = HOUR;

/// The price a person waits for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Limit {
    pub under: CrewAmount,
    /// ISO 4217.
    pub currency: String,
    /// Which of several prices on the page. It goes back to the host as it came.
    pub beside: Option<String>,
}

/// When a routine that watches a page tells.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Tell {
    Changes,
    Under(Limit),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Watch {
    pub url: String,
    pub tell: Tell,
    pub every_ms: u64,
}

/// Whether `when` watches a page, also in a way this client cannot read.
#[must_use]
pub fn is_page(when: &Value) -> bool {
    when.get("kind").and_then(Value::as_str) == Some("page")
}

impl Watch {
    /// None for another kind of routine, and for one a newer host words otherwise.
    #[must_use]
    pub fn parse(when: &Value) -> Option<Self> {
        let text = |key: &str| when.get(key).and_then(Value::as_str).map(str::to_owned);
        if !is_page(when) {
            return None;
        }
        let tell = match when.get("tell")?.as_str()? {
            "changes" => Tell::Changes,
            "price_under" => Tell::Under(Limit {
                under: CrewAmount::deserialize(when.get("under")?).ok()?,
                currency: text("currency")?,
                beside: text("beside"),
            }),
            _ => return None,
        };
        Some(Self { url: text("url")?, tell, every_ms: every_ms(when)? })
    }

    /// "Changes at toko.example", "Under Rp 900.000".
    #[must_use]
    pub fn tells(&self) -> String {
        match &self.tell {
            Tell::Changes => format!("Changes at {}", site(&self.url)),
            Tell::Under(limit) => format!("Under {}", money(limit.under, &limit.currency)),
        }
    }
}

/// "Under Rp 900.000, looked at every hour, 08:00 to 20:00".
pub(crate) fn row_words(when: &Value, zone: &str) -> Option<String> {
    let watch = Watch::parse(when)?;
    let hours = active_hours(when).map_or_else(String::new, |hours| format!(", {}", hours.words(zone)));
    Some(format!("{}, looked at {}{hours}", watch.tells(), often_words(watch.every_ms)))
}

/// The name of the site in an address: "toko.example".
#[must_use]
pub fn site(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let host = rest.split(['/', '?', '#']).next().unwrap_or(rest);
    host.strip_prefix("www.").unwrap_or(host)
}

/// What a person typed as an address, with the `https://` they left out. None when it cannot be one.
#[must_use]
pub fn address(typed: &str) -> Option<String> {
    let typed = typed.trim();
    let whole = match typed.split_once("://") {
        Some((scheme, _)) if scheme.eq_ignore_ascii_case("https") => typed.to_owned(),
        Some((scheme, rest)) if scheme.eq_ignore_ascii_case("http") => format!("https://{rest}"),
        Some(_) => return None,
        None => format!("https://{typed}"),
    };
    let host = whole.split_once("://").map(|(_, rest)| rest.split(['/', '?', '#']).next().unwrap_or(""))?;
    let inner = host.trim_matches('.').contains('.');
    (inner && !typed.contains(char::is_whitespace)).then_some(whole)
}

/// The sign before an amount, and what stands between its thousands and before its hundredths.
fn style(currency: &str) -> (Option<&'static str>, char, char) {
    match currency {
        "IDR" => (Some("Rp "), '.', ','),
        "USD" => (Some("$"), ',', '.'),
        "EUR" => (Some("€"), ',', '.'),
        "GBP" => (Some("£"), ',', '.'),
        "SGD" => (Some("S$"), ',', '.'),
        "MYR" => (Some("RM "), ',', '.'),
        _ => (None, ',', '.'),
    }
}

/// What stands before an amount in `currency`: "Rp", "$", "SEK".
#[must_use]
pub fn sign(currency: &str) -> &str {
    style(currency).0.map_or(currency, str::trim_end)
}

/// `amount` with its thousands: "1.150.000" in rupiah, "1,200.50" in dollars.
#[must_use]
pub fn digits(amount: CrewAmount, currency: &str) -> String {
    let (_, thousands, point) = style(currency);
    let (whole, part) = (amount.hundredths() / 100, amount.hundredths() % 100);
    let whole = whole.to_string();
    let mut out = String::new();
    for (at, digit) in whole.chars().enumerate() {
        if at > 0 && (whole.len() - at).is_multiple_of(3) {
            out.push(thousands);
        }
        out.push(digit);
    }
    if part > 0 {
        out.push(point);
        out.push_str(&format!("{part:02}"));
    }
    out
}

/// `amount` as the host writes it: "Rp 1.150.000", "$12.50", "SEK 1,200".
#[must_use]
pub fn money(amount: CrewAmount, currency: &str) -> String {
    let digits = digits(amount, currency);
    match style(currency).0 {
        Some(sign) => format!("{sign}{digits}"),
        None => format!("{currency} {digits}"),
    }
}

/// The signs people write beside an amount, each with the currencies it can stand for, the usual one first.
const SIGNS: [(&str, &[&str]); 9] = [
    ("Rp", &["IDR"]),
    ("$", &["USD", "SGD", "AUD", "CAD", "HKD", "NZD"]),
    ("US$", &["USD"]),
    ("S$", &["SGD"]),
    ("€", &["EUR"]),
    ("£", &["GBP"]),
    ("RM", &["MYR"]),
    ("¥", &["JPY", "CNY"]),
    ("₹", &["INR"]),
];

/// The code of the money that `word` names: "Rp", "idr" and "IDR" are IDR. One this client does not know
/// counts only in capitals, because "ribu" cut short has three letters too.
fn code(word: &str) -> Option<&str> {
    let by_sign = SIGNS.iter().find(|(sign, _)| sign.eq_ignore_ascii_case(word)).map(|(_, codes)| codes[0]);
    let by_code = || SIGNS.iter().flat_map(|(_, codes)| *codes).find(|code| code.eq_ignore_ascii_case(word)).copied();
    let unknown = || (word.len() == 3 && word.bytes().all(|b| b.is_ascii_uppercase())).then_some(word);
    by_sign.or_else(by_code).or_else(unknown)
}

/// How many times the number a short word behind it stands for, and what comes after that word. A capital
/// "M" is a thousand times more in Indonesian than in English, so it is not read.
fn times(after: &str) -> Option<(u64, &str)> {
    if after.is_empty() || code(after).is_some() {
        return Some((1, after));
    }
    let words = [("ribu", 1_000), ("rb", 1_000), ("k", 1_000), ("juta", 1_000_000), ("jt", 1_000_000)];
    let short = words.into_iter().find_map(|(word, times)| {
        let head = after.get(..word.len())?;
        head.eq_ignore_ascii_case(word).then(|| (times, &after[word.len()..]))
    });
    let (times, rest) = short.or_else(|| after.strip_prefix('m').map(|rest| (1_000_000, rest)))?;
    let rest = rest.trim_start_matches('.').trim();
    (rest.is_empty() || code(rest).is_some()).then_some((times, rest))
}

/// The amount a person typed, and the money named before and behind it.
fn read_typed(typed: &str) -> Option<(CrewAmount, [&str; 2])> {
    let first = typed.find(|c: char| c.is_ascii_digit())?;
    let end = typed.rfind(|c: char| c.is_ascii_digit())? + 1;
    let before = typed[..first].trim();
    let before = before.strip_suffix('.').filter(|word| !word.is_empty()).unwrap_or(before);
    if !before.is_empty() && code(before).is_none() {
        return None;
    }
    // "Rp. 900.000,-" ends in a mark and a dash.
    let after = typed[end..].trim_matches(|c: char| c.is_whitespace() || matches!(c, '.' | ',' | '-' | '–'));
    let (times, after) = times(after)?;
    let bare: String = typed[first..end].chars().filter(|c| !c.is_whitespace() && *c != '\'').collect();
    let (whole, part) = match bare.rfind(['.', ',']) {
        // "1.500rb" can be read in two ways, so three digits behind a mark are nothing there.
        Some(at) if times > 1 || bare.len() - at != 4 => (&bare[..at], Some(&bare[at + 1..])),
        _ => (bare.as_str(), None),
    };
    let is_number = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let groups: Vec<&str> = whole.split(['.', ',']).collect();
    let first_fits = groups.len() == 1 || (groups[0].len() <= 3 && !groups[0].starts_with('0') && times == 1);
    let in_threes = groups.iter().skip(1).all(|group| group.len() == 3);
    let part_fits = part.is_none_or(|part| is_number(part) && part.len() <= 2);
    if !(first_fits && in_threes && part_fits && groups.iter().all(|group| is_number(group))) {
        return None;
    }
    let whole: u64 = groups.concat().parse().ok()?;
    let part: u64 = format!("{:0<2}", part.unwrap_or("")).parse().ok()?;
    let hundredths = whole.checked_mul(100)?.checked_add(part)?.checked_mul(times)?;
    let amount = CrewAmount::of_hundredths(hundredths).filter(|amount| amount.hundredths() > 0)?;
    Some((amount, [before, after]))
}

/// An amount a person typed: "900.000", "Rp 900,000", "12.50", "12,5", "900rb", "1,5 jt". Three digits
/// behind a mark are thousands and one or two are hundredths, in every currency. None for nothing, and
/// for any other letters: a wrong guess would wait for a price that never comes.
#[must_use]
pub fn typed_amount(typed: &str) -> Option<CrewAmount> {
    read_typed(typed).map(|(amount, _)| amount)
}

/// Whether a person named another money than `currency` with the amount, as in "$50" for a price in rupiah.
#[must_use]
pub fn typed_in_another(typed: &str, currency: &str) -> bool {
    let may_mean = |word: &str| {
        let signs = |(sign, codes): &(&str, &[&str])| sign.eq_ignore_ascii_case(word) && codes.contains(&currency);
        word.is_empty() || word.eq_ignore_ascii_case(currency) || SIGNS.iter().any(signs)
    };
    read_typed(typed).is_some_and(|(_, named)| !named.into_iter().all(may_mean))
}

/// The whole amount of what was typed, "Rp 900.000" for "900rb" and "900000", because a zero is easily
/// missed. None where it stands there like that already. Without the page's `currency` it is in the money
/// that was typed.
#[must_use]
pub fn written_out(typed: &str, currency: Option<&str>) -> Option<String> {
    let (amount, named) = read_typed(typed)?;
    let Some(currency) = currency.or_else(|| named.into_iter().find_map(code)) else {
        return typed.contains(char::is_alphabetic).then(|| digits(amount, "IDR"));
    };
    (digits(amount, currency) != typed.trim()).then(|| money(amount, currency))
}

/// A price in the page's own words, and how Troupe read it where that can be read in two ways:
/// "$3.500, read as $3,500". A person sees a wrong reading before the page is watched.
#[must_use]
pub fn price_words(price: &CrewPagePrice) -> String {
    match &price.read_as {
        Some(read) => format!("{}, read as {read}", price.shown),
        None => price.shown.clone(),
    }
}

/// [`price_words`] in a sentence that may wrap: an amount stays on one line.
#[must_use]
pub fn unbroken(price: &CrewPagePrice) -> String {
    price.read_as.as_ref().map_or_else(|| price.shown.replace(' ', "\u{a0}"), |_| price_words(price))
}

/// The prices a person can pick from. Of two amounts with the same words beside them, such as an old
/// price and its sale, the host watches the lower one, so only that one is a choice.
#[must_use]
pub fn choices(prices: &[CrewPagePrice]) -> Vec<&CrewPagePrice> {
    let mut out: Vec<&CrewPagePrice> = Vec::new();
    for price in prices {
        match out.iter_mut().find(|kept| kept.beside == price.beside && kept.currency == price.currency) {
            Some(kept) if price.amount < kept.amount => *kept = price,
            Some(_) => {}
            None => out.push(price),
        }
    }
    out
}

/// Which of `prices` is the one of `beside` and `currency`. One alone is the price of its page.
#[must_use]
pub fn same_price<'a>(prices: &'a [CrewPagePrice], currency: &str, beside: Option<&str>) -> Option<&'a CrewPagePrice> {
    let choices = choices(prices);
    match choices.as_slice() {
        [one] => Some(*one),
        _ => choices.into_iter().find(|price| price.beside.as_deref() == beside && price.currency == currency),
    }
}

/// What the page says beside each amount of a question, for the lines under [`unclear_words`], whole: "Rp
/// 850.000 · Mulai dari". A person knows by them which price it is. None where they are all the same.
#[must_use]
pub fn unclear_lines(prices: &[CrewPagePrice]) -> Vec<String> {
    if let [one] = prices {
        return one.beside.iter().map(|words| format!("Beside it on the page: {words}")).collect();
    }
    if !matches!(prices.len(), 2 | 3) || choices(prices).len() < 2 {
        return Vec::new();
    }
    let line = |price: &CrewPagePrice| match &price.beside {
        Some(words) => format!("{} · {words}", unbroken(price)),
        None => unbroken(price),
    };
    prices.iter().map(line).collect()
}

/// "There are two prices now. Pick the one to watch.", with [`unclear_lines`] under it. When the same
/// words stand beside all of them, there is nothing to pick, and the amounts are in the sentence. One
/// alone stands where the price was, but not with all of its words. None where the host named no prices,
/// or too many to read in a few lines.
#[must_use]
pub fn unclear_words(prices: &[CrewPagePrice]) -> Option<String> {
    if let [one] = prices {
        return Some(format!("The price may be {} now. Check that it is the one to watch.", unbroken(one)));
    }
    let count = match prices.len() {
        2 => "two",
        3 => "three",
        _ => return None,
    };
    if choices(prices).len() > 1 {
        return Some(format!("There are {count} prices now. Pick the one to watch."));
    }
    let shown: Vec<String> = prices.iter().map(unbroken).collect();
    let shown: Vec<&str> = shown.iter().map(String::as_str).collect();
    Some(format!("There are {count} prices now: {}. Troupe can watch the lowest one.", name_list(&shown)))
}

/// The reason with this code. None for one that is not about a page.
#[must_use]
pub fn problem(code: &str) -> Option<CrewPageProblem> {
    let code = code.split(':').next().unwrap_or(code).trim();
    let known = code.starts_with("page_");
    known.then(|| CrewPageProblem::deserialize(Value::from(code)).unwrap_or(CrewPageProblem::Unknown))
}

/// Why a page cannot be watched, on the form, where the person looks for the first time.
#[must_use]
pub fn problem_words(problem: CrewPageProblem) -> &'static str {
    use CrewPageProblem as P;
    match problem {
        P::AddressRefused => "Troupe can't watch this address",
        P::Gone => "The page is gone",
        P::Refuses => "This site doesn't want programs to look at this page",
        P::SignInNeeded => "You have to sign in for this page, so Troupe can't watch it",
        P::NeedsBrowser => "This page only builds itself in a browser, so Troupe can't watch it yet",
        P::Unreadable => "This is too large, or not a page",
        P::Moved => "The page moved",
        P::NoPrice => "There is no price on the page",
        P::PriceUnclear => "There are several prices. Pick one",
        P::OtherCurrency => "The price is in another currency",
        P::AlreadyUnder => "It is under your limit already",
        P::NoAnswer => "The page didn't answer",
        P::Unknown => "Troupe can't watch this page",
    }
}

/// The same of a routine that could be watched before.
#[must_use]
pub fn stopped_words(problem: CrewPageProblem) -> &'static str {
    match problem {
        CrewPageProblem::NoPrice => "There is no price on the page any more",
        CrewPageProblem::PriceUnclear => "The price on the page is not clear any more",
        other => problem_words(other),
    }
}

/// What helps: another address, limit or price, except where the site only did not answer.
#[must_use]
pub fn remedy(problem: CrewPageProblem) -> Remedy {
    match problem {
        CrewPageProblem::NoAnswer => Remedy::Wait,
        _ => Remedy::Edit,
    }
}

/// Whether another look shows the way on: where the page is now, or the prices to pick from.
#[must_use]
pub fn looks_again(problem: CrewPageProblem) -> bool {
    use CrewPageProblem as P;
    matches!(problem, P::Moved | P::NoPrice | P::PriceUnclear | P::OtherCurrency)
}

#[cfg(test)]
#[path = "crew_routine_page_tests.rs"]
mod tests;
