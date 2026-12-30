//! Which amount on a page is the price that is watched. It is told by the words
//! beside it, and shops add to those just when a price falls: "Hemat 26%", or a
//! second amount. So it is the same place while the words are still there,
//! whatever else is. When more than one amount is there now, a person says which.

use std::collections::BTreeSet;
use std::sync::{Arc, LazyLock};

use regex::Regex;
use serde::{Deserialize, Serialize};
use troupe_protocol::ws::{CrewAmount, CrewPagePrice, CrewPageProblem};

use super::PriceLimit;

/// The most prices a person is given to pick from.
pub(super) const MAX_PRICES: usize = 20;
/// Other amounts near the price that are remembered.
const MAX_OTHERS: usize = 50;

/// Says that a price is lower, and not what it is for.
static BADGE: LazyLock<Regex> = LazyLock::new(|| {
    let much = r"\d{1,3}(?:[.,]\d+)?\s*%";
    let sale = r"\b(?:hemat|diskon|discount|disc|save|potongan|promo|sale|turun)\b[\s:.]*";
    let up_to = r"(?:up\s+to|hingga|sampai|s[./]?d\.?)?\s*";
    let all = format!(
        r"(?i){sale}{up_to}[-–−]?{much}(?:\s*off\b)?|[-–−]\s?{much}(?:\s*off\b)?|{much}\s*off\b|\b(?:setelah|sebelum|after|before)\s+(?:diskon|promo|discount)\b"
    );
    Regex::new(&all).expect("a fixed pattern")
});
/// Behind a price. In front of an amount it says what the shipping costs, or from
/// when on it is free.
static FREE_SHIPPING: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)\b(?:gratis|bebas|free)\s+(?:ongkos\s+kirim|ongkir|pengiriman|shipping|delivery)\b",
    )
    .expect("a fixed pattern")
});
/// Behind an amount that is only a part of a price, or a price by the piece.
static PART: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^\s*(?:/|×|(?:per|off|x|sebulan|cashback)\b)").expect("a fixed pattern")
});

/// Can stand beside any price, so they do not tell which one it is.
const OF_ANY_PRICE: [&str; 52] = [
    "harga",
    "hanya",
    "cuma",
    "sekarang",
    "jadi",
    "menjadi",
    "mulai",
    "dari",
    "promo",
    "spesial",
    "normal",
    "awal",
    "asli",
    "coret",
    "lama",
    "hari",
    "ini",
    "termurah",
    "terlaris",
    "terjual",
    "ulasan",
    "penilaian",
    "stok",
    "tersisa",
    "sisa",
    "tersedia",
    "dilihat",
    "orang",
    "membeli",
    "price",
    "only",
    "just",
    "now",
    "today",
    "from",
    "was",
    "sale",
    "special",
    "flash",
    "deal",
    "regular",
    "original",
    "our",
    "sold",
    "review",
    "reviews",
    "rating",
    "ratings",
    "stock",
    "left",
    "available",
    "bestseller",
];
/// Beside an amount that is no price: what is saved, the shipping, a rate.
const OF_NO_PRICE: [&str; 31] = [
    "hemat",
    "diskon",
    "potongan",
    "cashback",
    "voucher",
    "kupon",
    "poin",
    "ongkir",
    "ongkos",
    "kirim",
    "pengiriman",
    "cicilan",
    "angsuran",
    "bulan",
    "bln",
    "kali",
    "x",
    "min",
    "minimal",
    "minimum",
    "belanja",
    "save",
    "discount",
    "off",
    "coupon",
    "points",
    "shipping",
    "delivery",
    "month",
    "mo",
    "installments",
];

/// Letters and digits, in lower case, a space between the words.
fn plain(text: &str) -> String {
    let words = text
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty());
    words.map(str::to_lowercase).collect::<Vec<_>>().join(" ")
}

/// `text` without "Gratis ongkir".
pub(super) fn without_free_shipping(text: &str) -> String {
    FREE_SHIPPING.replace_all(text, " ").into_owned()
}

/// Whether what stands behind an amount says that it is only a part.
pub(super) fn is_part(after: &str) -> bool {
    PART.is_match(after)
}

/// Words of a page to know a price by.
#[derive(Clone, Default, Serialize, Deserialize)]
pub(super) struct Words {
    /// As [`plain`] has them, without "Hemat 26%".
    said: String,
    /// Only those that tell which price it is; empty when none does.
    core: String,
}

impl Words {
    pub(super) fn of(text: &str) -> Self {
        let said = plain(&BADGE.replace_all(text, " "));
        let mut core: Vec<&str> = said.split(' ').collect();
        core.retain(|word| !OF_ANY_PRICE.contains(word));
        // "1rb+ terjual", "4,8 (120 ulasan)".
        let is_count = |word: &&str| {
            let unit = word.trim_start_matches(|c: char| c.is_ascii_digit());
            unit.is_empty() || (unit.len() < word.len() && matches!(unit, "rb" | "jt" | "k"))
        };
        let core = if core.iter().all(is_count) {
            String::new()
        } else {
            core.join(" ")
        };
        Self { said, core }
    }

    /// What two prices with the same words have in common.
    pub(super) fn into_said(self) -> String {
        self.said
    }

    /// Whether they could stand beside any price.
    pub(super) fn tell_nothing(&self) -> bool {
        self.core.is_empty()
    }

    /// Whether `words` stand here, among others. Those that tell nothing do where
    /// nothing is told.
    fn has(&self, words: &Self) -> bool {
        if words.core.is_empty() {
            return self.core.is_empty();
        }
        let is_in = |words: &str, text: &str| format!(" {text} ").contains(&format!(" {words} "));
        is_in(&words.said, &self.said) || is_in(&words.core, &self.core)
    }

    /// Whether they stand beside an amount that is no price.
    pub(super) fn are_of_no_price(&self) -> bool {
        self.said.split(' ').any(|word| OF_NO_PRICE.contains(&word))
    }
}

/// What stands around the amounts of one line.
#[derive(Default)]
pub(super) struct Around {
    pub line: Words,
    /// The nearest line above that says what is below it.
    pub above: Words,
    /// All lines near above without an amount.
    pub near: Vec<Words>,
}

/// An amount as it stands on the page.
#[derive(Clone)]
pub(super) struct Spot {
    pub price: CrewPagePrice,
    pub label: Words,
    /// Nothing in front of it says what it is for, so the line and the one above
    /// may.
    pub is_free: bool,
    pub around: Arc<Around>,
}

impl Spot {
    /// One from the data of a shop, which gives it a name or none.
    pub(super) fn of_shop(price: &CrewPagePrice) -> Self {
        Self {
            label: words_of(price),
            price: price.clone(),
            is_free: false,
            around: Arc::default(),
        }
    }
}

pub(super) fn words_of(price: &CrewPagePrice) -> Words {
    price.beside.as_deref().map(Words::of).unwrap_or_default()
}

/// Where the price stood that is watched. An amount at another place is another
/// price, such as from when on the shipping is free.
#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Place {
    /// In the data of the shop, and not in the text.
    by_shop: bool,
    label: Words,
    /// The words above it, when it had none in front of it.
    above: Words,
    /// The words of the other amounts there, which are known not to be it.
    others: Vec<String>,
    /// How many amounts were there. The price was the lowest: a price that is
    /// crossed out by its style alone looks like any other.
    amounts: usize,
}

impl Place {
    fn holds(&self, spot: &Spot, limit: &PriceLimit) -> bool {
        // The only price that a shop has for its page may be called anything.
        if self.by_shop && limit.beside.is_none() {
            return true;
        }
        let Around { line, above, .. } = &*spot.around;
        let is_below = || !self.above.tell_nothing() && above.has(&self.above);
        spot.label.has(&self.label)
            || (spot.is_free && (line.has(&self.label) || above.has(&self.label) || is_below()))
    }

    /// Whether `spot` is so near that it may be the price in other words.
    fn is_near(&self, spot: &Spot) -> bool {
        let Around { line, near, .. } = &*spot.around;
        [&self.label, &self.above].into_iter().any(|words| {
            !words.tell_nothing() && (line.has(words) || near.iter().any(|near| near.has(words)))
        })
    }

    fn knows(&self, spot: &Spot) -> bool {
        self.others.contains(&spot.label.said) || self.others.contains(&spot.label.core)
    }
}

/// The prices of one page.
#[derive(Clone)]
pub(super) struct Prices {
    /// For a person to pick from. All come from the same place on the page.
    pub list: Vec<CrewPagePrice>,
    /// Whether `list` is from the data of the shop, and not from the text.
    pub by_shop: bool,
    pub shop: Vec<Spot>,
    pub text: Vec<Spot>,
}

/// Why no price of a page is the one that is watched.
pub(super) struct NotFound {
    pub problem: CrewPageProblem,
    /// Those that may be it, for a person to pick from again.
    pub prices: Vec<CrewPagePrice>,
}

impl From<CrewPageProblem> for NotFound {
    fn from(problem: CrewPageProblem) -> Self {
        Self {
            problem,
            prices: Vec::new(),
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
    ) -> Result<(CrewPagePrice, Place), NotFound> {
        let same = self.list.iter();
        let same: Vec<&CrewPagePrice> = same
            .filter(|price| price.currency == limit.currency)
            .collect();
        if let Some(place) = known {
            let spots = self.spots(place.by_shop, limit);
            if !spots.is_empty() {
                return at(place, &spots, limit).map(|price| (price, place.clone()));
            }
        }
        if same.is_empty() && !self.list.is_empty() {
            return Err(CrewPageProblem::OtherCurrency.into());
        }
        if same.is_empty() || known.is_some() {
            return Err(CrewPageProblem::NoPrice.into());
        }
        let found = chosen(&same, limit).ok_or_else(|| unclear(same.iter().copied()))?;
        Ok((found.clone(), self.place_of(found, limit)))
    }

    fn spots(&self, by_shop: bool, limit: &PriceLimit) -> Vec<&Spot> {
        let all = if by_shop { &self.shop } else { &self.text };
        let all = all.iter();
        all.filter(|spot| spot.price.currency == limit.currency)
            .collect()
    }

    fn place_of(&self, found: &CrewPagePrice, limit: &PriceLimit) -> Place {
        let spots = self.spots(self.by_shop, limit);
        let spot = spots.iter().find(|spot| spot.price == *found);
        let above = spot.filter(|spot| spot.is_free);
        let mut place = Place {
            by_shop: self.by_shop,
            label: spot.map_or_else(|| words_of(found), |spot| spot.label.clone()),
            above: above
                .map(|spot| spot.around.above.clone())
                .unwrap_or_default(),
            others: Vec::new(),
            amounts: 1,
        };
        for spot in &spots {
            let (words, own) = (&spot.label, &place.label);
            let is_other =
                words.said != own.said && !(words.core.is_empty() && own.core.is_empty());
            if place.others.len() < MAX_OTHERS
                && is_other
                && (place.holds(spot, limit) || place.is_near(spot))
            {
                let is_like = words.core == own.core || words.core.is_empty();
                let words = if is_like { &words.said } else { &words.core };
                place.others.push(words.clone());
            }
        }
        place.amounts = amounts(&there(&place, &spots, limit)).max(1);
        place
    }
}

fn there<'a>(place: &Place, spots: &[&'a Spot], limit: &PriceLimit) -> Vec<&'a Spot> {
    let spots = spots.iter().copied();
    spots
        .filter(|spot| !place.knows(spot) && place.holds(spot, limit))
        .collect()
}

fn amounts(spots: &[&Spot]) -> usize {
    let different: BTreeSet<CrewAmount> = spots.iter().map(|spot| spot.price.amount).collect();
    different.len()
}

/// The price at `place` again, of the amounts in its currency.
fn at(place: &Place, spots: &[&Spot], limit: &PriceLimit) -> Result<CrewPagePrice, NotFound> {
    let there = there(place, spots, limit);
    if amounts(&there) > place.amounts {
        return Err(unclear(there.iter().map(|spot| &spot.price)));
    }
    let price = there.iter().map(|spot| &spot.price);
    let price = price.min_by_key(|price| price.amount);
    // A lower amount that is new there may be the price in words nobody knows.
    let maybe = spots.iter().filter(|spot| {
        price.is_none_or(|price| spot.price.amount < price.amount)
            && !place.knows(spot)
            && !spot.label.are_of_no_price()
            && place.is_near(spot)
    });
    let maybe: Vec<&CrewPagePrice> = maybe.map(|spot| &spot.price).collect();
    match price {
        Some(price) if maybe.is_empty() => Ok(price.clone()),
        None if maybe.is_empty() => Err(CrewPageProblem::NoPrice.into()),
        price => Err(unclear(price.into_iter().chain(maybe))),
    }
}

/// That any of `prices` may be the one.
fn unclear<'a>(prices: impl Iterator<Item = &'a CrewPagePrice>) -> NotFound {
    let mut different: Vec<CrewPagePrice> = Vec::new();
    for price in prices {
        if different.len() < MAX_PRICES && different.iter().all(|it| it.amount != price.amount) {
            different.push(price.clone());
        }
    }
    NotFound {
        problem: CrewPageProblem::PriceUnclear,
        prices: different,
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
    let said = |price: &CrewPagePrice| price.beside.as_deref().map(plain).unwrap_or_default();
    let words = plain(words);
    let exact = same.iter().find(|price| said(price) == words);
    let mut near = same.iter().filter(|price| {
        let own = said(price);
        !own.is_empty() && (own.contains(&words) || words.contains(&own))
    });
    let near = near.next().filter(|_| near.next().is_none());
    exact.or(near).copied()
}
