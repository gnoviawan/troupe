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

/// An amount a person typed: "900.000", "Rp 900,000", "12.50", "12,5". Three digits behind a mark are
/// thousands and one or two are hundredths, in every currency. None for anything else and for nothing.
#[must_use]
pub fn typed_amount(typed: &str) -> Option<CrewAmount> {
    // The sign or the code of the currency may stand before or behind it, as in "Rp. 900.000,-".
    let is_sign = |c: char| c.is_alphabetic() || c.is_whitespace() || matches!(c, '$' | '€' | '£' | '¥' | '₹' | '-');
    let bare = typed.trim_matches(is_sign).trim_end_matches(['.', ',']);
    let bare = if typed.contains(char::is_alphabetic) { bare.trim_start_matches('.') } else { bare };
    let bare: String = bare.chars().filter(|c| !c.is_whitespace() && *c != '\'').collect();
    let (whole, part) = match bare.rfind(['.', ',']) {
        Some(at) if bare.len() - at != 4 => (&bare[..at], Some(&bare[at + 1..])),
        _ => (bare.as_str(), None),
    };
    let is_number = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let groups: Vec<&str> = whole.split(['.', ',']).collect();
    let first_fits = groups.len() == 1 || (groups[0].len() <= 3 && !groups[0].starts_with('0'));
    let in_threes = groups.iter().skip(1).all(|group| group.len() == 3);
    let part_fits = part.is_none_or(|part| is_number(part) && part.len() <= 2);
    if !(first_fits && in_threes && part_fits && groups.iter().all(|group| is_number(group))) {
        return None;
    }
    let whole: u64 = groups.concat().parse().ok()?;
    let part: u64 = format!("{:0<2}", part.unwrap_or("")).parse().ok()?;
    let hundredths = whole.checked_mul(100)?.checked_add(part)?;
    CrewAmount::of_hundredths(hundredths).filter(|amount| amount.hundredths() > 0)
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

/// "There are two prices now: Rp 1.150.000 and Rp 850.000. Pick the one to watch." When the same words
/// stand beside all of them, there is nothing to pick. One alone stands where the price was, but not
/// with all of its words. None where the host named no prices, or too many to read in a line.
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
    let shown: Vec<String> = prices.iter().map(unbroken).collect();
    let shown: Vec<&str> = shown.iter().map(String::as_str).collect();
    let way = if choices(prices).len() > 1 { "Pick the one to watch." } else { "Troupe can watch the lowest one." };
    Some(format!("There are {count} prices now: {}. {way}", name_list(&shown)))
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
