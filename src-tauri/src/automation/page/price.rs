//! The price on a page: from the data that shops put there for search engines,
//! else from the amounts in its text. Whatever is found is shown to a person
//! before it counts, so a page with several prices gives them all, each with
//! the words beside it.

use std::cmp::Ordering;
use std::collections::HashSet;
use std::sync::Arc;

use dom_query::{Document, NodeRef};
use serde_json::{Map, Value};
use troupe_protocol::ws::{CrewAmount, CrewPagePrice};

use super::look::Patience;
use super::place::{words_of, Name, Prices, Spot, MAX_PRICES};
use super::words::{is_paid_often, is_part, without_free_shipping, Kind, Words};
use crate::crew::check::{money_in, Money, Stands};

/// Marked prices looked at on one page.
const MAX_MARKED: usize = 50;
pub(super) const MAX_BESIDE_CHARS: usize = 80;
/// How many lines above an amount, with letters in them, may say what it is for,
/// and how many of those are kept as its name.
const LINES_ABOVE: usize = 8;
const NAMES_ABOVE: usize = 3;
/// Letters or not.
const MAX_LINES_BACK: usize = 24;
/// A longer line tells a story and is no name.
const MAX_NAME_BYTES: usize = 300;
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

/// The prices of `page`, whose text is `lines`. Empty also when all that is for
/// sale there is sold out.
pub(super) fn prices(page: &Document, lines: &[String], patience: &Patience) -> Prices {
    let mut found = Prices {
        list: Vec::new(),
        by_shop: true,
        shop: Vec::new(),
        text: Vec::new(),
    };
    let mut lowest = None;
    for read in [from_data, from_marks, from_meta] {
        let offers = read(page, patience);
        if offers.prices.is_empty() {
            if offers.sold_out {
                return found;
            }
            continue;
        }
        let shop = offers
            .prices
            .iter()
            .enumerate()
            .map(Spot::of_shop)
            .collect();
        match settled(offers.prices) {
            Ok(list) => {
                (found.list, found.shop) = (list, shop);
                break;
            }
            Err(least) if lowest.is_none() => (lowest, found.shop) = (Some(least), shop),
            Err(_) => {}
        }
    }
    found.text = from_text(lines, patience);
    if found.list.is_empty() {
        let in_text = found.text.iter().map(|spot| spot.price.clone());
        found.list = settled(in_text.collect()).unwrap_or_else(|least| vec![least]);
        found.by_shop = found.list.is_empty();
        if found.by_shop {
            found.list.extend(lowest);
        }
    }
    found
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
        let words = words_of(price).said;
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
struct Line {
    /// Without what nobody sees.
    text: String,
    money: Vec<Money>,
    /// What it says, when it has letters and no amount.
    says: Option<Words>,
}

impl Line {
    fn read(text: &str, patience: &Patience) -> Self {
        let is_short = text.len() <= MAX_LINE_BYTES && !patience.is_over();
        let (text, money) = if is_short {
            money_in(text)
        } else {
            (String::new(), Vec::new())
        };
        let says = (money.is_empty() && has_letters(&text)).then(|| {
            if text.len() <= MAX_NAME_BYTES {
                Words::of(&text)
            } else {
                Words::default()
            }
        });
        Self { text, money, says }
    }

    /// Its amounts that have a currency on the side where the page writes it.
    fn amounts(&self, habit: Ordering) -> Vec<Amount<'_>> {
        let mut found: Vec<Amount> = Vec::new();
        let mut from = 0;
        for Money {
            at,
            readings,
            stands,
        } in &self.money
        {
            let is_other = match stands {
                Stands::MaybeBefore => habit == Ordering::Less,
                Stands::MaybeBehind => habit == Ordering::Greater,
                _ => false,
            };
            if is_other {
                continue;
            }
            let before = self.text.get(from..at.start).unwrap_or_default();
            if let Some(last) = found.last_mut() {
                last.after = before;
            }
            from = at.end;
            found.push(Amount {
                shown: &self.text[at.clone()],
                readings,
                before,
                after: &self.text[from..],
            });
        }
        found
    }
}

/// `Greater` when most amounts of a page have their currency in front of them,
/// `Less` when they have it behind.
fn habit(lines: &[Line]) -> Ordering {
    let count = |sides: &[Stands]| {
        let money = lines.iter().flat_map(|line| &line.money);
        money.filter(|money| sides.contains(&money.stands)).count()
    };
    count(&[Stands::Before, Stands::Around]).cmp(&count(&[Stands::Behind]))
}

struct Amount<'a> {
    shown: &'a str,
    readings: &'a [u64],
    before: &'a str,
    after: &'a str,
}

/// The amounts in the text, each with its name and with the words that a person
/// sees beside it.
fn from_text(lines: &[String], patience: &Patience) -> Vec<Spot> {
    let lines: Vec<Line> = lines
        .iter()
        .map(|line| Line::read(line, patience))
        .collect();
    let habit = habit(&lines);
    let mut found: Vec<Spot> = Vec::new();
    // The price before, whose name goes on for one that has none.
    let mut last: Option<(usize, Name)> = None;
    for (at, line) in lines.iter().enumerate() {
        if patience.is_over() {
            break;
        }
        let amounts = line.amounts(habit);
        if amounts.is_empty() {
            continue;
        }
        let near = lines[..at].iter().enumerate().rev().take(MAX_LINES_BACK);
        let near = near.filter(|(_, line)| has_letters(&line.text));
        let near: Vec<(usize, &str, &Words)> = near
            .take(LINES_ABOVE)
            .filter_map(|(at, line)| Some((at, &*line.text, line.says.as_ref()?)))
            .collect();
        let after = last.as_ref().map(|(line, _)| *line);
        let above = near
            .iter()
            .filter(|(at, _, says)| after.is_none_or(|after| *at > after) && !says.tell_nothing());
        let above: Vec<Words> = above
            .take(NAMES_ABOVE)
            .map(|(_, _, says)| (*says).clone())
            .collect();
        let mut names = near.iter().filter(|(_, _, says)| !says.tell_nothing());
        let mut label = names.next().or(near.first()).map(|(_, text, _)| *text);
        let near: Arc<Vec<Words>> =
            Arc::new(near.iter().map(|(_, _, says)| (*says).clone()).collect());
        for (amount, mut name) in amounts.iter().zip(names_of(&amounts)) {
            let beside = if !name.front.tell_nothing() {
                Some(amount.before)
            } else if name.is_part || !name.behind.tell_nothing() {
                Some(amount.after)
            } else {
                let mut own = [amount.before, amount.after].into_iter();
                label.or_else(|| own.find(|words| has_letters(words)))
            };
            label = beside;
            name.above.clone_from(&above);
            let goes_on = |(line, _): &&(usize, Name)| *line == at || above.is_empty();
            if let Some((_, last)) = last.as_ref().filter(goes_on) {
                name.above.clone_from(&last.above);
                if name.front.tell_nothing() && name.behind.tell_nothing() {
                    name.front.core.clone_from(&last.front.core);
                }
            }
            if name.kind == Kind::Price {
                last = Some((at, name.clone()));
            }
            let Some(currency) = in_words(amount.shown) else {
                continue;
            };
            let Some(money) = as_meant(amount.shown, amount.readings, &currency) else {
                continue;
            };
            let price = price(money, currency, beside);
            let is_unsure = amount.readings.len() > 1 && !is_same_text(amount.shown, &price.shown);
            found.push(Spot {
                price: CrewPagePrice {
                    read_as: is_unsure.then_some(price.shown),
                    shown: amount.shown.to_string(),
                    ..price
                },
                name,
                line: at,
                near: Arc::clone(&near),
            });
        }
    }
    found
}

/// What the words in one line call each of its `amounts`.
fn names_of(amounts: &[Amount<'_>]) -> Vec<Name> {
    let behind = |amount: &Amount| Words::of(&without_free_shipping(amount.after));
    // "Rp 60.000 250 g Rp 95.000 500 g", and not "250 g Rp 60.000 500 g Rp 95.000".
    let is_first_named = |first: &Amount| !Words::of(first.before).tell_nothing();
    let are_named_behind = !amounts.first().is_some_and(is_first_named)
        && amounts
            .iter()
            .map(behind)
            .all(|words| !words.tell_nothing() && words.kind() == Kind::Price);
    let mut names: Vec<Name> = Vec::new();
    for (at, amount) in amounts.iter().enumerate() {
        let is_taken = at > 0 && (are_named_behind || names[at - 1].is_part);
        let before = if is_taken { "" } else { amount.before };
        let is_part = is_part(amount.after);
        let is_last = at + 1 == amounts.len();
        let front = Words::of(before);
        let behind = if is_last || is_part || are_named_behind {
            behind(amount)
        } else {
            Words::default()
        };
        let kind = match (front.kind(), behind.kind()) {
            _ if is_paid_often(before) => Kind::NoPrice,
            (Kind::NoPrice, _) => Kind::NoPrice,
            (_, Kind::NoPrice) if is_part => Kind::NoPrice,
            (Kind::Price, Kind::Price) => Kind::Price,
            _ => Kind::Unsure,
        };
        names.push(Name {
            kind,
            is_part,
            front,
            behind,
            above: Vec::new(),
        });
    }
    names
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
        let (_, money) = money_in(&format!("USD {digits}"));
        money.first()?.readings.iter().copied().max()?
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
