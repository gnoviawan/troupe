//! Which amount on a page is the price that is watched. Shops change the words
//! around it just when it falls, and put other amounts beside it. A question costs a
//! person a look and a wrong "reached" costs them their trust, so nothing is guessed:
//!
//! 1. An amount is the price for sure only when all around it is the same text as
//!    when a person picked it: all above it, the rest of its line, and what is below
//!    up to another amount, [`LINES_BELOW`] at least. In the data of a shop it has to
//!    be the only offer with the same name or number.
//! 2. An amount that did not change is still there, whatever is said around it now.
//! 3. A price for sure that is under the limit is reached. Any other amount under it
//!    in the product's own part of the page is for a person to say. That part goes
//!    from the name of the product to the next one that was there at the pick.
//! 4. What stood there at the pick and was not picked is known and not asked about.
//!    What a person was asked about is known until it costs less.
//! 5. An amount that is not under the limit is never asked about, only shown when the
//!    price is gone.

use std::collections::{BTreeMap, HashSet};

use serde::{Deserialize, Serialize};
use troupe_protocol::ws::{CrewAmount, CrewPagePrice, CrewPageProblem};

use super::compare::Digested;
use super::words::{are_like, plain};
use super::PriceLimit;

/// The most prices a person is given to pick from.
pub(super) const MAX_PRICES: usize = 20;
/// Other amounts of the page that are remembered.
pub(super) const MAX_KNOWN: usize = 1_000;
/// Lines below the price that have to stay the same, also behind another amount.
pub(super) const LINES_BELOW: usize = 8;
/// Lines above the price by which the product is found again.
const NAMES_KEPT: usize = 8;

/// The amounts a person saw and did not pick, each with the least it cost then, or
/// with 0 when it was there at the pick.
pub(super) type Known = BTreeMap<String, u64>;

pub(super) fn is_known(known: &Known, (key, amount): &(String, u64)) -> bool {
    known.get(key).is_some_and(|least| least <= amount)
}

/// What stands around an amount, as digests.
#[derive(Clone, Default)]
pub(super) struct Name {
    /// The words above it up to another amount, without numbers.
    pub above: Digested,
    /// Those and the words in front of it: a neighbour is known by them, however
    /// many of it were sold.
    pub loose: Digested,
    /// The words above it and all of its line, with their numbers.
    pub own: Digested,
    /// All text that has to stay the same. `None` when it could be another offer.
    pub around: Option<Digested>,
    /// The lines of `above`, from the first to the one behind the last.
    pub lines: (usize, usize),
}

/// An amount as it stands on the page.
#[derive(Clone)]
pub(super) struct Spot {
    pub price: CrewPagePrice,
    pub name: Name,
    /// Whether there are words in front of it in its line.
    pub is_labelled: bool,
    pub line: usize,
}

impl Spot {
    fn amount(&self) -> CrewAmount {
        self.price.amount
    }
}

/// Where the price stood that is watched, as a person picked it.
#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Place {
    /// In the data of the shop, and not in the text.
    by_shop: bool,
    above: Digested,
    loose: Digested,
    own: Digested,
    around: Option<Digested>,
    /// The nearest lines above it, the nearest first: the name of the product.
    names: Vec<String>,
    /// How much it was at the last look.
    amount: CrewAmount,
    known: Known,
}

/// What a person knows of one product, for when they save its watch again.
#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Memory {
    names: Vec<String>,
    known: Known,
}

impl Place {
    /// What `spot` is known by, and how much it is. One with the very words of the
    /// price, such as an old price that is crossed out by its style alone, is known
    /// by its amount.
    fn key(&self, spot: &Spot) -> (String, u64) {
        let amount = spot.amount().hundredths();
        let key = if spot.name.loose != self.loose {
            spot.name.loose.clone()
        } else if spot.name.own != self.own {
            spot.name.own.clone()
        } else {
            format!("={amount}")
        };
        (key, amount)
    }

    fn knows(&self, spot: &Spot) -> bool {
        is_known(&self.known, &self.key(spot))
    }

    pub(super) fn memory(&self, asked: &Known) -> Memory {
        let mut known = self.known.clone();
        remember(&mut known, asked);
        Memory {
            names: self.names.clone(),
            known,
        }
    }

    /// Takes over what a person knew of the same product.
    pub(super) fn recall(&mut self, memory: &Memory) {
        let is_same = |name: &String| memory.names.contains(name);
        if self.names.iter().any(is_same) || self.names == memory.names {
            remember(&mut self.known, &memory.known);
            self.known.remove(&format!("={}", self.amount.hundredths()));
        }
    }

    /// Those of `spots` in the product's own part of the page.
    fn own_part<'a>(&self, spots: &[&'a Spot], lines: &[String]) -> Vec<&'a Spot> {
        let is_there = self.names.iter().any(|name| lines.contains(name));
        let is_name = |line: &String| {
            let mut names = self.names.iter();
            names.any(|name| name == line || (!is_there && are_like(name, line)))
        };
        let mut is_inside = self.names.is_empty();
        let mut from = 0;
        let is_own = |spot: &&&Spot| {
            let above = lines.get(from..spot.line).unwrap_or_default();
            is_inside |= above.iter().any(is_name);
            from = spot.line;
            // The next product. "Shipping $5" is none.
            let was_there = self.known.get(&self.key(spot).0) == Some(&0);
            if was_there && !spot.is_labelled && spot.name.above != self.above {
                is_inside = false;
            }
            is_inside
        };
        spots.iter().filter(is_own).copied().collect()
    }

    fn look(&self, page: &Prices, spots: &[&Spot], limit: &PriceLimit) -> Found {
        let is_under = |spot: &Spot| spot.amount() < limit.under;
        let is_sure = |spot: &&&Spot| self.around.is_some() && spot.name.around == self.around;
        let is_same =
            |spot: &&&Spot| spot.amount() == self.amount && !is_under(spot) && !self.knows(spot);
        let mut all = spots.iter();
        let price = all.find(is_sure).or_else(|| spots.iter().find(is_same));
        let price = price.copied();
        let found = price.map(|spot| {
            let place = Self {
                amount: spot.amount(),
                ..self.clone()
            };
            (spot.price.clone(), place)
        });
        let mut maybe = Vec::new();
        if !price.is_some_and(is_under) {
            maybe = self.own_part(spots, &page.lines);
            maybe.retain(|spot| !self.knows(spot));
        }
        let mut doubts = maybe.clone();
        doubts.retain(|spot| is_under(spot));
        if price.is_some() || !doubts.is_empty() {
            maybe.clone_from(&doubts);
        }
        if !maybe.is_empty() {
            maybe.extend(price);
        }
        // On the page they stand in this order.
        maybe.sort_by_key(|spot| std::ptr::from_ref::<Spot>(spot));
        Found {
            price: found,
            doubts: doubts.into_iter().map(|spot| self.key(spot)).collect(),
            prices: different(maybe.into_iter().map(|spot| spot.price.clone())),
        }
    }
}

/// Adds what is in `more` to `known`.
pub(super) fn remember(known: &mut Known, more: &Known) {
    for (key, amount) in more {
        let least = known.entry(key.clone()).or_insert(*amount);
        *least = (*least).min(*amount);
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
    /// The words of each line of the text, none for one with an amount.
    pub lines: Vec<String>,
}

/// What a look at the price led to.
pub(super) struct Found {
    /// The price and its place, when it is there.
    pub price: Option<(CrewPagePrice, Place)>,
    /// What each amount under the limit is known by that may be the price as well.
    pub doubts: Vec<(String, u64)>,
    /// Those and the price, for a person to pick from. Without a doubt it is empty, or
    /// has what is there while the price is gone.
    pub prices: Vec<CrewPagePrice>,
}

impl Prices {
    /// The price that `limit` is about: the one at `known`, else, at the first look,
    /// the one that a person picked or that is alone.
    pub(super) fn look(
        &self,
        limit: &PriceLimit,
        known: Option<&Place>,
    ) -> Result<Found, CrewPageProblem> {
        let spots = |by_shop: bool| -> Vec<&Spot> {
            let all = if by_shop { &self.shop } else { &self.text };
            let mut spots: Vec<&Spot> = all.iter().collect();
            spots.retain(|spot| spot.price.currency == limit.currency);
            spots
        };
        if let Some(place) = known {
            let spots = spots(place.by_shop);
            if !spots.is_empty() {
                let found = place.look(self, &spots, limit);
                let is_there = found.price.is_some() || !found.prices.is_empty();
                return is_there.then_some(found).ok_or(CrewPageProblem::NoPrice);
            }
        }
        let mut list = self.list.clone();
        list.retain(|price| price.currency == limit.currency);
        if list.is_empty() && !self.list.is_empty() {
            return Err(CrewPageProblem::OtherCurrency);
        }
        if list.is_empty() || known.is_some() {
            return Err(CrewPageProblem::NoPrice);
        }
        let spots = spots(self.by_shop);
        let Some(picked) = chosen(&list, &spots, limit) else {
            let key = |price: &CrewPagePrice| {
                let words = price.beside.as_deref().map(plain);
                (words.unwrap_or_default(), price.amount.hundredths())
            };
            return Ok(Found {
                price: None,
                doubts: list.iter().map(key).collect(),
                prices: list,
            });
        };
        let place = self.place_of(picked, &spots);
        Ok(Found {
            price: Some((picked.price.clone(), place)),
            doubts: Vec::new(),
            prices: Vec::new(),
        })
    }

    fn place_of(&self, picked: &Spot, spots: &[&Spot]) -> Place {
        let name = picked.name.clone();
        let (from, to) = name.lines;
        let names = self.lines.get(from..to).unwrap_or_default().iter().rev();
        let names = names.filter(|line| !line.is_empty());
        let mut place = Place {
            by_shop: self.by_shop,
            above: name.above,
            loose: name.loose,
            own: name.own,
            around: name.around,
            names: names.take(NAMES_KEPT).cloned().collect(),
            amount: picked.amount(),
            known: Known::new(),
        };
        let own = place.key(picked).0;
        let others = spots.iter().take(MAX_KNOWN);
        let others = others.map(|spot| place.key(spot).0);
        place.known = others
            .filter(|key| *key != own)
            .map(|key| (key, 0))
            .collect();
        place
    }
}

/// Each amount once.
fn different(prices: impl Iterator<Item = CrewPagePrice>) -> Vec<CrewPagePrice> {
    let mut known = HashSet::new();
    let prices = prices.filter(|price| known.insert(price.amount.hundredths()));
    prices.take(MAX_PRICES).collect()
}

/// The only one of `list`, or the one beside the words of `limit`.
fn chosen<'a>(list: &[CrewPagePrice], spots: &[&'a Spot], limit: &PriceLimit) -> Option<&'a Spot> {
    let spot_of = |price: &CrewPagePrice| spots.iter().find(|spot| spot.price == *price).copied();
    let Some(words) = limit.beside.as_deref().map(plain) else {
        return match list {
            [only] => spot_of(only),
            _ => None,
        };
    };
    let said = |beside: &Option<String>| beside.as_deref().map(plain).unwrap_or_default();
    if let Some(exact) = list.iter().find(|price| said(&price.beside) == words) {
        return spot_of(exact);
    }
    let mut near = list.iter().filter(|price| {
        let own = said(&price.beside);
        !own.is_empty() && (own.contains(&words) || words.contains(&own))
    });
    let near = near.next().filter(|_| near.next().is_none());
    near.and_then(spot_of)
}

#[cfg(test)]
#[path = "place_tests.rs"]
mod tests;
