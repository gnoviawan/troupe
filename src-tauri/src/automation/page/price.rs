//! The price on a page: from the data that shops put there for search engines,
//! else from the amounts in its text. Whatever is found is shown to a person
//! before it counts, so a page with several prices gives them all, each with
//! the words beside it.

use std::collections::HashSet;

use dom_query::{Document, NodeRef};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use troupe_protocol::ws::{CrewAmount, CrewPagePrice, CrewPageProblem};

use super::look::Patience;
use super::PriceLimit;
use crate::crew::check::money_in;

/// The most prices a person is given to pick from.
const MAX_PRICES: usize = 20;
/// Marked prices looked at on one page.
const MAX_MARKED: usize = 50;
pub(super) const MAX_BESIDE_CHARS: usize = 80;
/// How many lines above an amount may say what it is for.
const LINES_ABOVE: usize = 4;
/// A price in a longer line than this is part of a story.
const MAX_LINE_BYTES: usize = 2_000;
/// The offer, what it is for, and what that is a kind of.
const SCOPES_ABOVE: usize = 4;

/// What stands for a currency, in lower case, and its ISO 4217 code.
const CURRENCIES: [(&str, &str); 58] = [
    ("rp", "IDR"),
    ("idr", "IDR"),
    ("rupiah", "IDR"),
    ("$", "USD"),
    ("us$", "USD"),
    ("usd", "USD"),
    ("dollar", "USD"),
    ("dollars", "USD"),
    ("€", "EUR"),
    ("eur", "EUR"),
    ("euro", "EUR"),
    ("euros", "EUR"),
    ("£", "GBP"),
    ("gbp", "GBP"),
    ("pounds", "GBP"),
    ("s$", "SGD"),
    ("sgd", "SGD"),
    ("rm", "MYR"),
    ("myr", "MYR"),
    ("ringgit", "MYR"),
    ("a$", "AUD"),
    ("au$", "AUD"),
    ("aud", "AUD"),
    ("c$", "CAD"),
    ("cad", "CAD"),
    ("nz$", "NZD"),
    ("nzd", "NZD"),
    ("¥", "JPY"),
    ("jpy", "JPY"),
    ("yen", "JPY"),
    ("cny", "CNY"),
    ("rmb", "CNY"),
    ("₹", "INR"),
    ("inr", "INR"),
    ("rupees", "INR"),
    ("฿", "THB"),
    ("thb", "THB"),
    ("baht", "THB"),
    ("₱", "PHP"),
    ("php", "PHP"),
    ("₫", "VND"),
    ("vnd", "VND"),
    ("₩", "KRW"),
    ("krw", "KRW"),
    ("hk$", "HKD"),
    ("hkd", "HKD"),
    ("nt$", "TWD"),
    ("twd", "TWD"),
    ("chf", "CHF"),
    ("r$", "BRL"),
    ("₽", "RUB"),
    ("₺", "TRY"),
    ("₪", "ILS"),
    ("₴", "UAH"),
    ("₦", "NGN"),
    ("sek", "SEK"),
    ("dkk", "DKK"),
    ("nok", "NOK"),
];
/// Has no cents, so "3.500" is three and a half thousand.
const WHOLE: [&str; 4] = ["IDR", "VND", "KRW", "JPY"];

/// The prices of one page. All of them come from the same place on it.
#[derive(Clone)]
pub(super) struct Prices {
    pub list: Vec<CrewPagePrice>,
    /// From the data of the shop, and not from the text.
    by_shop: bool,
}

/// Where the price stood that is watched. An amount at another place is another
/// price, such as from when on the shipping is free.
#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Place {
    by_shop: bool,
    /// The words beside it, as [`plain`] has them.
    beside: String,
}

/// The prices of `page`, whose text is `lines`. Empty also when all that is for
/// sale there is sold out.
pub(super) fn prices(page: &Document, lines: &[String], patience: &Patience) -> Prices {
    let by_shop = |list| Prices {
        list,
        by_shop: true,
    };
    let mut lowest = None;
    for read in [from_data, from_marks, from_meta] {
        let offers = read(page, patience);
        if offers.prices.is_empty() {
            if offers.sold_out {
                return by_shop(Vec::new());
            }
            continue;
        }
        match settled(offers.prices) {
            Ok(prices) => return by_shop(prices),
            Err(least) => lowest = lowest.or(Some(least)),
        }
    }
    let in_text = from_text(lines, patience);
    if in_text.is_empty() {
        by_shop(lowest.into_iter().collect())
    } else {
        Prices {
            list: in_text,
            by_shop: false,
        }
    }
}

impl Prices {
    /// The price that `limit` is about, and its place: the one at `known`, else,
    /// at the first look, the one that a person can tell.
    pub(super) fn pick(
        &self,
        limit: &PriceLimit,
        known: Option<&Place>,
    ) -> Result<(&CrewPagePrice, Place), CrewPageProblem> {
        let same = self.list.iter();
        let same: Vec<&CrewPagePrice> = same
            .filter(|price| price.currency == limit.currency)
            .collect();
        if same.is_empty() {
            return Err(if self.list.is_empty() {
                CrewPageProblem::NoPrice
            } else {
                CrewPageProblem::OtherCurrency
            });
        }
        let found = match known {
            Some(place) => self.at(place, &same, limit)?,
            None => chosen(&same, limit).ok_or(CrewPageProblem::PriceUnclear)?,
        };
        let place = Place {
            by_shop: self.by_shop,
            beside: words_of(found),
        };
        Ok((found, place))
    }

    /// The price at `place` again. The shop's own data has it whatever it is
    /// called now, unless a person picked one of several there.
    fn at<'a>(
        &self,
        place: &Place,
        same: &[&'a CrewPagePrice],
        limit: &PriceLimit,
    ) -> Result<&'a CrewPagePrice, CrewPageProblem> {
        if place.by_shop != self.by_shop {
            return Err(CrewPageProblem::NoPrice);
        }
        let mut each = same.iter().copied();
        let there = each.find(|price| words_of(price) == place.beside);
        let has_any_name = self.by_shop && limit.beside.is_none();
        match (there, same.len()) {
            (Some(there), _) => Ok(there),
            (None, 1) if has_any_name => Ok(same[0]),
            (None, _) if has_any_name => Err(CrewPageProblem::PriceUnclear),
            (None, _) => Err(CrewPageProblem::NoPrice),
        }
    }
}

/// The only one of `same`, or the one beside the words of `limit`.
fn chosen<'a>(same: &[&'a CrewPagePrice], limit: &PriceLimit) -> Option<&'a CrewPagePrice> {
    let Some(words) = &limit.beside else {
        return match same {
            [only] => Some(*only),
            _ => None,
        };
    };
    let words = plain(words);
    let exact = same.iter().find(|price| words_of(price) == words);
    let mut near = same.iter().filter(|price| {
        let own = words_of(price);
        !own.is_empty() && (own.contains(&words) || words.contains(&own))
    });
    let near = near.next().filter(|_| near.next().is_none());
    exact.or(near).copied()
}

fn words_of(price: &CrewPagePrice) -> String {
    price.beside.as_deref().map(plain).unwrap_or_default()
}

/// Letters and digits, in lower case, a space between the words.
fn plain(text: &str) -> String {
    let words = text
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty());
    words.map(str::to_lowercase).collect::<Vec<_>>().join(" ")
}

#[derive(Default)]
struct Offers {
    prices: Vec<CrewPagePrice>,
    /// Something was for sale and is not now.
    sold_out: bool,
}

/// One price when all are the same, else those that can be told apart by their
/// words. The lowest when none can.
fn settled(prices: Vec<CrewPagePrice>) -> Result<Vec<CrewPagePrice>, CrewPagePrice> {
    let mut known = HashSet::new();
    let is_new =
        |price: &CrewPagePrice| known.insert((price.amount.hundredths(), price.currency.clone()));
    let mut different = prices;
    different.retain(is_new);
    if different.len() < 2 {
        return Ok(different);
    }
    let mut told: Vec<(String, CrewPagePrice)> = Vec::new();
    for price in &different {
        let words = words_of(price);
        if words.is_empty() {
            continue;
        }
        match told.iter().position(|(known, _)| *known == words) {
            // Beside an old price stands the new one, and that is lower.
            Some(at) if price.amount < told[at].1.amount => told[at].1 = price.clone(),
            Some(_) => {}
            None if told.len() < MAX_PRICES => told.push((words, price.clone())),
            None => {}
        }
    }
    let told: Vec<CrewPagePrice> = told.into_iter().map(|(_, price)| price).collect();
    if told.len() > 1 {
        return Ok(told);
    }
    let lowest = different.into_iter().min_by_key(|price| price.amount);
    lowest.map_or(Ok(told), Err)
}

/// What shops say in JSON-LD, the format of schema.org.
fn from_data(page: &Document, _: &Patience) -> Offers {
    let mut offers = Offers::default();
    for script in page.select("script[type=\"application/ld+json\"]").iter() {
        if let Ok(data) = serde_json::from_str::<Value>(script.text().trim()) {
            things_for_sale(&data, &mut offers);
        }
    }
    offers
}

/// Goes only where the page speaks of itself: a product that it calls similar
/// is another one.
fn things_for_sale(data: &Value, offers: &mut Offers) {
    match data {
        Value::Array(all) => all.iter().for_each(|one| things_for_sale(one, offers)),
        Value::Object(thing) => {
            if let Some(offer) = thing.get("offers") {
                offers_in(offer, name_of(thing), offers);
            }
            for inside in ["@graph", "mainEntity", "hasVariant"] {
                if let Some(inside) = thing.get(inside) {
                    things_for_sale(inside, offers);
                }
            }
        }
        _ => {}
    }
}

fn offers_in(data: &Value, of: Option<&str>, offers: &mut Offers) {
    let offer = match data {
        Value::Array(all) => return all.iter().for_each(|one| offers_in(one, of, offers)),
        Value::Object(offer) => offer,
        _ => return,
    };
    let is_gone = |text: &str| {
        let text = text.to_ascii_lowercase();
        ["outofstock", "soldout", "discontinued"]
            .iter()
            .any(|gone| text.ends_with(gone))
    };
    if offer
        .get("availability")
        .and_then(Value::as_str)
        .is_some_and(is_gone)
    {
        offers.sold_out = true;
        return;
    }
    let details = match offer.get("priceSpecification") {
        Some(Value::Array(all)) => all.first(),
        details => details,
    };
    let field = |name: &str| offer.get(name).or_else(|| details?.get(name));
    let amount = ["price", "lowPrice"].iter().find_map(|name| field(name));
    let currency = field("priceCurrency").and_then(Value::as_str).and_then(iso);
    let (Some(amount), Some(currency)) = (amount, currency) else {
        if let Some(inside) = offer.get("offers") {
            offers_in(inside, of, offers);
        }
        return;
    };
    let amount = match amount {
        Value::String(text) => number(text, &currency),
        Value::Number(amount) => number(&amount.to_string(), &currency),
        _ => None,
    };
    let own = offer.get("itemOffered").and_then(Value::as_object);
    let beside = name_of(offer).or_else(|| name_of(own?)).or(of);
    offers
        .prices
        .extend(amount.map(|amount| price(amount, currency, beside)));
}

fn name_of(thing: &Map<String, Value>) -> Option<&str> {
    thing.get("name").and_then(Value::as_str)
}

/// The same data written on the elements of the page.
fn from_marks(page: &Document, patience: &Patience) -> Offers {
    let mut offers = Offers::default();
    for node in page.select("[itemprop=\"price\"]").iter().take(MAX_MARKED) {
        if patience.is_over() {
            break;
        }
        let Some(node) = node.nodes().first().copied() else {
            continue;
        };
        let above: Vec<NodeRef<'_>> = node.ancestors_it(None).collect();
        let is_other = above.iter().any(|node| {
            node.attr("itemprop").is_some_and(|prop| {
                matches!(
                    &*prop,
                    "isRelatedTo" | "isSimilarTo" | "isAccessoryOrSparePartFor"
                )
            })
        });
        if is_other {
            continue;
        }
        let scopes: Vec<&NodeRef<'_>> = above
            .iter()
            .filter(|node| node.has_attr("itemscope"))
            .take(SCOPES_ABOVE)
            .collect();
        let near = |name: &str| {
            scopes
                .iter()
                .find_map(|scope| marked(scope, name, patience))
        };
        if near("availability").is_some_and(|it| {
            let it = it.to_ascii_lowercase();
            it.ends_with("outofstock") || it.ends_with("soldout")
        }) {
            offers.sold_out = true;
            continue;
        }
        let said = value_of(&node);
        let currency = near("priceCurrency").and_then(|code| iso(&code));
        let Some(currency) = currency.or_else(|| in_words(&said)) else {
            continue;
        };
        let beside = near("name");
        let amount = number(&said, &currency);
        offers
            .prices
            .extend(amount.map(|amount| price(amount, currency, beside.as_deref())));
    }
    offers
}

/// What the element `name` in `scope` says.
fn marked(scope: &NodeRef<'_>, name: &str, patience: &Patience) -> Option<String> {
    let mut inside = scope.descendants_it().take_while(|_| !patience.is_over());
    let node = inside.find(|node| node.attr("itemprop").is_some_and(|prop| &*prop == name))?;
    Some(value_of(&node))
}

fn value_of(node: &NodeRef<'_>) -> String {
    let said = node.attr("content").or_else(|| node.attr("href"));
    let said = said.unwrap_or_else(|| node.text());
    said.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// What a page tells those who show a card for it.
fn from_meta(page: &Document, _: &Patience) -> Offers {
    let read = |name: &str| {
        let found = page.select(&format!("meta[property=\"{name}\"], meta[name=\"{name}\"]"));
        found.attr("content").map(|content| content.to_string())
    };
    let kinds = ["product:sale_price", "product:price", "og:price"];
    let prices = kinds.iter().find_map(|kind| {
        let currency = read(&format!("{kind}:currency")).and_then(|code| iso(&code))?;
        let amount = number(&read(&format!("{kind}:amount"))?, &currency)?;
        Some(vec![price(amount, currency, None)])
    });
    Offers {
        prices: prices.unwrap_or_default(),
        sold_out: false,
    }
}

/// A line of the text, read once.
struct Line<'a> {
    text: &'a str,
    /// Its amounts, and each way to read them.
    money: Vec<(String, Vec<u64>)>,
    /// Its words, when it may say what an amount below it is for.
    says: Option<&'a str>,
}

impl<'a> Line<'a> {
    fn read(text: &'a str, patience: &Patience) -> Self {
        let is_short = text.len() <= MAX_LINE_BYTES && !patience.is_over();
        let money = if is_short { money_in(text) } else { Vec::new() };
        let is_words = is_short && money.is_empty() && has_letters(text);
        Self {
            text,
            says: is_words.then_some(text),
            money,
        }
    }
}

/// The amounts in the text, each with the words in front of it, behind it or in
/// a line above.
fn from_text(lines: &[String], patience: &Patience) -> Vec<CrewPagePrice> {
    let lines: Vec<Line> = lines
        .iter()
        .map(|line| Line::read(line, patience))
        .collect();
    let mut found = Vec::new();
    for (at, line) in lines.iter().enumerate() {
        if patience.is_over() {
            break;
        }
        let mut from = 0;
        for (nth, (shown, readings)) in line.money.iter().enumerate() {
            let Some(start) = line.text[from..].find(shown).map(|start| from + start) else {
                continue;
            };
            let before = &line.text[from..start];
            from = start + shown.len();
            let Some(currency) = in_words(shown) else {
                continue;
            };
            let Some(amount) = as_meant(shown, readings, &currency) else {
                continue;
            };
            let after = &line.text[from..];
            let next = line.money.get(nth + 1);
            let after = next
                .and_then(|(next, _)| after.find(next.as_str()))
                .map_or(after, |end| &after[..end]);
            let mut above = lines[at.saturating_sub(LINES_ABOVE)..at].iter().rev();
            let above = above.find_map(|line| line.says);
            let beside = [before, after].into_iter().find(|words| has_letters(words));
            let beside = beside.or(above);
            let price = price(amount, currency, beside);
            let is_unsure = readings.len() > 1 && !is_same_text(shown, &price.shown);
            found.push(CrewPagePrice {
                read_as: is_unsure.then_some(price.shown),
                shown: shown.clone(),
                ..price
            });
        }
    }
    settled(found).unwrap_or_else(|lowest| vec![lowest])
}

fn is_same_text(one: &str, other: &str) -> bool {
    let shown = |text: &str| -> String { text.chars().filter(|c| !c.is_whitespace()).collect() };
    shown(one) == shown(other)
}

fn has_letters(text: &str) -> bool {
    text.contains(char::is_alphabetic)
}

fn price(amount: CrewAmount, currency: String, beside: Option<&str>) -> CrewPagePrice {
    let beside = beside.map(|words| {
        let words = words.trim_matches(|c: char| !c.is_alphanumeric() && !matches!(c, '(' | ')'));
        let words = words.split_whitespace().collect::<Vec<_>>().join(" ");
        words.chars().take(MAX_BESIDE_CHARS).collect::<String>()
    });
    CrewPagePrice {
        shown: money(amount, &currency),
        read_as: None,
        amount,
        currency,
        beside: beside.filter(|words| has_letters(words)),
    }
}

/// `text` as an ISO 4217 code: one, or a word or sign for a currency.
fn iso(text: &str) -> Option<String> {
    let text = text.trim();
    let is_code = text.len() == 3 && text.bytes().all(|b| b.is_ascii_alphabetic());
    let sign = text.trim_end_matches('.').to_lowercase();
    let known = CURRENCIES.iter().find(|(word, _)| *word == sign);
    known
        .map(|(_, code)| (*code).to_string())
        .or_else(|| is_code.then(|| text.to_ascii_uppercase()))
}

/// The currency of an amount as it stands on a page: "Rp 1.150.000", "12 euro".
fn in_words(shown: &str) -> Option<String> {
    let words = shown
        .split(|c: char| c.is_ascii_digit() || c.is_whitespace() || matches!(c, '.' | ','))
        .map(str::to_lowercase);
    let known = words.filter_map(|word| CURRENCIES.iter().find(|(sign, _)| *sign == word));
    // "$12 AUD" says it better behind.
    let (_, code) = known.min_by_key(|(sign, _)| *sign == "$")?;
    Some((*code).to_string())
}

/// A price as data has it, "1150000.00", or as somebody typed it there.
fn number(text: &str, currency: &str) -> Option<CrewAmount> {
    let text = text.trim();
    let is_decimal = text.bytes().all(|b| b.is_ascii_digit() || b == b'.')
        && text.bytes().filter(|b| *b == b'.').count() <= 1;
    let hundredths = if is_decimal {
        let (whole, part) = text.split_once('.').unwrap_or((text, ""));
        if part.len() == 3 && WHOLE.contains(&currency) {
            format!("{whole}{part}00")
        } else {
            format!("{whole}{:0<2}", part.get(..2).unwrap_or(part))
        }
        .parse()
        .ok()?
    } else {
        // Any currency makes it money; which one is known already.
        let digits = text.trim_matches(|c: char| !c.is_ascii_digit());
        let (_, readings) = money_in(&format!("USD {digits}")).into_iter().next()?;
        readings.into_iter().max()?
    };
    CrewAmount::of_hundredths(hundredths).filter(|amount| amount.hundredths() > 0)
}

/// The way to read an amount that a person would take: "Rp 3.500" is 3,500. An
/// "M" is a billion in Indonesian and a million elsewhere.
fn as_meant(shown: &str, readings: &[u64], currency: &str) -> Option<CrewAmount> {
    let is_million = currency != "IDR" && shown.ends_with(['m', 'M']);
    let reading = if is_million {
        readings.iter().min()
    } else {
        readings.iter().max()
    };
    CrewAmount::of_hundredths(*reading?).filter(|amount| amount.hundredths() > 0)
}

/// `amount` as a person reads it: "Rp 1.150.000", "$12.50", "SEK 1,200".
pub(in crate::automation) fn money(amount: CrewAmount, currency: &str) -> String {
    let (whole, part) = (amount.hundredths() / 100, amount.hundredths() % 100);
    let (sign, thousands, point) = match currency {
        "IDR" => ("Rp ", '.', ','),
        "USD" => ("$", ',', '.'),
        "EUR" => ("€", ',', '.'),
        "GBP" => ("£", ',', '.'),
        "SGD" => ("S$", ',', '.'),
        "MYR" => ("RM ", ',', '.'),
        _ => ("", ',', '.'),
    };
    let digits = whole.to_string();
    let mut text = String::new();
    if sign.is_empty() {
        text.push_str(currency);
        text.push(' ');
    }
    text.push_str(sign);
    for (at, digit) in digits.chars().enumerate() {
        if at > 0 && (digits.len() - at).is_multiple_of(3) {
            text.push(thousands);
        }
        text.push(digit);
    }
    if part > 0 {
        text.push(point);
        text.push_str(&format!("{part:02}"));
    }
    text
}
