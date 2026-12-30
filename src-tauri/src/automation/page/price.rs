//! The price on a page: from the data that shops put there for search engines,
//! else from the amounts in its text. Whatever is found is shown to a person
//! before it counts, so a page with several prices gives them all, each with
//! the words beside it.

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::ops::Range;

use dom_query::{Document, NodeRef};
use serde_json::{Map, Value};
use troupe_protocol::ws::{CrewAmount, CrewPagePrice};

use super::compare::{digest, Digested};
use super::look::Patience;
use super::place::{Name, Prices, Spot, LINES_BELOW, MAX_PRICES};
use super::words::{joined, plain, without_numbers};
use crate::crew::check::{money_in, Money, Stands};

/// Marked prices looked at on one page.
const MAX_MARKED: usize = 50;
pub(super) const MAX_BESIDE_CHARS: usize = 80;
/// A price in a longer line than this is part of a story.
const MAX_LINE_BYTES: usize = 2_000;
/// The numbers by which shops tell what they sell apart.
const CODES: [&str; 4] = ["sku", "mpn", "gtin", "gtin13"];
/// Behind the name of an offer that has the lowest of several prices.
const LOWEST: &str = " (from)";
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
        lines: Vec::new(),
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
        let shop = offers.spots();
        match settled(offers.prices) {
            Ok(list) => {
                (found.list, found.shop) = (list, shop);
                break;
            }
            Err(least) if lowest.is_none() => (lowest, found.shop) = (Some(least), shop),
            Err(_) => {}
        }
    }
    (found.lines, found.text) = from_text(lines, patience);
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
    /// What tells each of `prices` from the other offers, now and later, if anything.
    ids: Vec<Option<String>>,
    /// Something was for sale and is not now.
    sold_out: bool,
    /// The same for what is sold out.
    gone: Vec<Option<String>>,
}

impl Offers {
    fn add(&mut self, price: Option<CrewPagePrice>, id: Option<String>) {
        if let Some(price) = price {
            self.prices.push(price);
            self.ids.push(id);
        }
    }

    fn spots(&self) -> Vec<Spot> {
        let mut times: HashMap<&str, usize> = HashMap::new();
        for id in self.ids.iter().chain(&self.gone).flatten() {
            *times.entry(id).or_default() += 1;
        }
        let spot = |(price, id): (&CrewPagePrice, &Option<String>)| {
            let words = plain(price.beside.as_deref().unwrap_or_default());
            let only = id.as_deref().filter(|id| times[id] == 1);
            Spot {
                price: price.clone(),
                name: Name {
                    loose: digest(&without_numbers(&words)),
                    own: digest(&words),
                    around: only.map(digest),
                    ..Name::default()
                },
                is_labelled: false,
                line: 0,
            }
        };
        self.prices.iter().zip(&self.ids).map(spot).collect()
    }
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
        let Some(beside) = price.beside.as_deref() else {
            continue;
        };
        let words = plain(beside);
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
                offers_in(offer, thing, offers);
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

fn offers_in(data: &Value, of: &Map<String, Value>, offers: &mut Offers) {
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
        offers.gone.push(id_of(offer, of));
        return;
    }
    let details = match offer.get("priceSpecification") {
        Some(Value::Array(all)) => all.first(),
        details => details,
    };
    let field = |name: &str| offer.get(name).or_else(|| details?.get(name));
    let lowest = field("lowPrice").filter(|_| field("price").is_none());
    let amount = field("price").or(lowest);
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
    let beside = name_of(offer).or_else(|| name_of(own?)).or(name_of(of));
    if lowest.is_some() {
        // It may be that of another size at the next look.
        let name = beside.unwrap_or_default().chars();
        let name: String = name.take(MAX_BESIDE_CHARS - LOWEST.len()).collect();
        let price = amount.map(|amount| price(amount, currency, Some(&(name + LOWEST))));
        return offers.add(price, None);
    }
    let price = amount.map(|amount| price(amount, currency, beside));
    offers.add(price, id_of(offer, of));
}

/// The name and the numbers of `offer` itself, and those of the product `of` that it
/// is for. `None` when it has no more than the name of the product: all sizes have
/// that.
fn id_of(offer: &Map<String, Value>, of: &Map<String, Value>) -> Option<String> {
    let codes = |thing: &Map<String, Value>| -> String {
        let codes = CODES.iter().filter_map(|code| thing.get(*code));
        codes.map(|code| format!("{code}\n")).collect()
    };
    let own = offer.get("itemOffered").and_then(Value::as_object);
    let parts = [Some(offer), own].into_iter().flatten();
    let parts = parts.map(|part| {
        let name = name_of(part).filter(|name| name_of(of) != Some(*name));
        name.unwrap_or_default().to_string() + &codes(part)
    });
    let id = parts.collect::<String>() + &codes(of);
    (!id.is_empty()).then(|| format!("{}\n{id}", name_of(of).unwrap_or_default()))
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
        let id = || near("sku").map(|sku| format!("{sku}\n{}", near("name").unwrap_or_default()));
        if near("availability").is_some_and(|it| {
            let it = it.to_ascii_lowercase();
            it.ends_with("outofstock") || it.ends_with("soldout")
        }) {
            offers.sold_out = true;
            offers.gone.push(id());
            continue;
        }
        let said = value_of(&node);
        let currency = near("priceCurrency").and_then(|code| iso(&code));
        let Some(currency) = currency.or_else(|| in_words(&said)) else {
            continue;
        };
        let beside = near("name");
        let amount = number(&said, &currency);
        let price = amount.map(|amount| price(amount, currency, beside.as_deref()));
        offers.add(price, id());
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
    let price = kinds.iter().find_map(|kind| {
        let currency = read(&format!("{kind}:currency")).and_then(|code| iso(&code))?;
        let amount = number(&read(&format!("{kind}:amount"))?, &currency)?;
        Some(price(amount, currency, None))
    });
    let mut offers = Offers::default();
    offers.add(price, None);
    offers
}

/// A line of the text, read once.
struct Line {
    /// Without what nobody sees.
    text: String,
    money: Vec<Money>,
}

impl Line {
    fn read(text: &str, patience: &Patience) -> Self {
        let (text, money) = if text.len() <= MAX_LINE_BYTES && !patience.is_over() {
            money_in(text)
        } else {
            (text.to_string(), Vec::new())
        };
        Self { text, money }
    }

    /// Its amounts that have a currency on the side where the page writes it.
    fn amounts(&self, habit: Ordering) -> Vec<Amount<'_>> {
        let mut found: Vec<Amount> = Vec::new();
        let mut from = 0;
        for money in &self.money {
            let is_other = match money.stands {
                Stands::MaybeBefore => habit == Ordering::Less,
                Stands::MaybeBehind => habit == Ordering::Greater,
                _ => false,
            };
            let shown = &self.text[money.at.clone()];
            let Some(currency) = in_words(shown).filter(|_| !is_other) else {
                continue;
            };
            let before = self.text.get(from..money.at.start).unwrap_or_default();
            if let Some(last) = found.last_mut() {
                last.after = before;
            }
            from = money.at.end;
            found.push(Amount {
                at: money.at.clone(),
                shown,
                currency,
                readings: &money.readings,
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
    at: Range<usize>,
    shown: &'a str,
    currency: String,
    readings: &'a [u64],
    /// The words up to the amounts beside it.
    before: &'a str,
    after: &'a str,
}

/// The words of each line that has no amount, and the amounts in the others, each
/// with what stands around it.
fn from_text(lines: &[String], patience: &Patience) -> (Vec<String>, Vec<Spot>) {
    let lines: Vec<Line> = lines
        .iter()
        .map(|line| Line::read(line, patience))
        .collect();
    let habit = habit(&lines);
    let all: Vec<Vec<Amount>> = lines.iter().map(|line| line.amounts(habit)).collect();
    let words = lines.iter().zip(&all).map(|(line, amounts)| {
        if amounts.is_empty() {
            plain(&line.text)
        } else {
            String::new()
        }
    });
    let words: Vec<String> = words.collect();
    let mut found = Vec::new();
    // The line above each of `found`.
    let mut over = Vec::new();
    let mut name = Name::default();
    let mut above = String::new();
    // All text up to the line.
    let mut before = Digested::new();
    let mut after = 0;
    for (at, amounts) in all.iter().enumerate() {
        if patience.is_over() {
            break;
        }
        let text = &lines[at].text;
        let all_above = before;
        before = digest(&format!("{all_above}\n{text}"));
        let Some(last) = amounts.last() else {
            continue;
        };
        let new = joined(words[after..at].iter().map(String::as_str));
        // An amount without a line of its own stands under those of the one before.
        let is_new = !new.is_empty() || after == 0;
        if is_new {
            name.above = digest(&without_numbers(&new));
            name.lines = (after, at);
            above = new;
        }
        after = at + 1;
        // In front of the first amount, between two of them, and behind the last.
        let mut parts: Vec<String> = amounts.iter().map(|it| plain(it.before)).collect();
        parts.push(plain(last.after));
        // Without any word at all, it goes with the amount in the line above.
        let is_named = is_new || parts.iter().any(|words| !words.is_empty());
        let (from, to) = name.lines;
        let nearest = (from..to).rev().find(|at| !words[*at].is_empty());
        let nearest = nearest.map(|at| &*lines[at].text);
        let mut label = nearest;
        let below = below(&lines, &all, at);
        let is_behind = parts[0].is_empty() && !parts[amounts.len()].is_empty();
        for (nth, amount) in amounts.iter().enumerate() {
            let (front, behind) = parts.split_at(nth + 1);
            let front = joined(front.iter().map(String::as_str));
            if is_named {
                let behind = joined(behind.iter().map(String::as_str));
                name.loose = digest(&without_numbers(&format!("{above} {front}")));
                name.own = digest(&format!("{above}\n{front}\n{behind}"));
            }
            let line = [&text[..amount.at.start], &text[amount.at.end..]];
            name.around = Some(digest(&[&*all_above, line[0], line[1], &below].join("\n")));
            let is_last = nth + 1 == amounts.len();
            let before = Some(amount.before).filter(|_| !is_behind || nth == 0);
            let after = Some(amount.after).filter(|_| is_behind || is_last);
            let mut says = [before, after].into_iter().flatten();
            label = says.find(|text| has_letters(text)).or(label);
            let Some(money) = as_meant(amount.shown, amount.readings, &amount.currency) else {
                continue;
            };
            let price = price(money, amount.currency.clone(), label);
            let is_unsure = amount.readings.len() > 1 && !is_same_text(amount.shown, &price.shown);
            found.push(Spot {
                price: CrewPagePrice {
                    read_as: is_unsure.then_some(price.shown),
                    shown: amount.shown.to_string(),
                    ..price
                },
                name: name.clone(),
                is_labelled: !front.is_empty(),
                line: at,
            });
            over.push(nearest.filter(|line| Some(*line) != label));
        }
    }
    tell_apart(&mut found, &over);
    (words, found)
}

/// The text below the line `at`, up to the next one with an amount.
fn below(lines: &[Line], amounts: &[Vec<Amount>], at: usize) -> Digested {
    let from = at + 1;
    let next = amounts[from..].iter().position(|there| !there.is_empty());
    let next = next.map_or(lines.len(), |next| from + next);
    let to = next.max(from + LINES_BELOW).min(lines.len());
    let text: Vec<&str> = lines[from..to].iter().map(|line| &*line.text).collect();
    digest(&text.join("\n"))
}

/// Two products may both say "Price". Such words get the line of `over` in front, that
/// of the name.
fn tell_apart(spots: &mut [Spot], over: &[Option<&str>]) {
    let mut times: HashMap<Option<String>, usize> = HashMap::new();
    for spot in &*spots {
        *times.entry(spot.price.beside.clone()).or_default() += 1;
    }
    for (spot, over) in spots.iter_mut().zip(over) {
        if times[&spot.price.beside] > 1 {
            if let (Some(words), Some(over)) = (&spot.price.beside, over) {
                spot.price.beside = as_beside(&format!("{over}: {words}"));
            }
        }
    }
}

fn is_same_text(one: &str, other: &str) -> bool {
    let shown = |text: &str| -> String { text.chars().filter(|c| !c.is_whitespace()).collect() };
    shown(one) == shown(other)
}

fn has_letters(text: &str) -> bool {
    text.contains(char::is_alphabetic)
}

fn price(amount: CrewAmount, currency: String, beside: Option<&str>) -> CrewPagePrice {
    CrewPagePrice {
        shown: money(amount, &currency),
        read_as: None,
        amount,
        currency,
        beside: beside.and_then(as_beside),
    }
}

/// `text` for a person, on one short line.
fn as_beside(text: &str) -> Option<String> {
    let words = text.trim_matches(|c: char| !c.is_alphanumeric() && !matches!(c, '(' | ')' | '%'));
    let words = words.split_whitespace().collect::<Vec<_>>().join(" ");
    let words: String = words.chars().take(MAX_BESIDE_CHARS).collect();
    has_letters(&words).then_some(words)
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
