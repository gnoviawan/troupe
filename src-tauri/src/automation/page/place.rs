//! Which amount on a page is the price that is watched. Shops change the words
//! around it just when it falls, and put other amounts beside it. No list of such
//! words is ever complete, so what is not known is asked about. The rule:
//!
//! 1. An amount is the price for sure only when all around it is as it was when a
//!    person picked it: all words of its line, all lines above it up to another
//!    amount, and the line below. Only counts, dates and plain words of a sale do
//!    not count (see `words.rs`).
//! 2. An amount that did not change is still there, whatever is said around it now.
//! 3. Any other lower amount in the product's own part of the page is in doubt, and
//!    any amount there when the price is gone. That part goes from the name of the
//!    product to the next one that was there when it was picked.
//! 4. A price for sure that is under the limit is reached. What is in doubt is for a
//!    person to say, each amount once.
//! 5. What stood there at the pick, and what a person was asked about and did not
//!    pick, is known and never asked about again.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use troupe_protocol::ws::{CrewAmount, CrewPagePrice, CrewPageProblem};

use super::compare::Digested;
use super::words::{are_like, plain};
use super::PriceLimit;

/// The most prices a person is given to pick from.
pub(super) const MAX_PRICES: usize = 20;
/// Other amounts of the page that are remembered.
pub(super) const MAX_KNOWN: usize = 1_000;
/// Lines above the price by which the product is found again.
const NAMES_KEPT: usize = 8;

/// What stands around an amount, as digests.
#[derive(Clone, Default)]
pub(super) struct Name {
    /// All words above it, up to another amount.
    pub above: Digested,
    /// Those and the words in its line, in front of it and behind it.
    pub own: Digested,
    /// All of that and the words below it.
    pub around: Digested,
    /// The lines of `above`, from the first to the one behind the last.
    pub lines: (usize, usize),
}

/// An amount as it stands on the page.
#[derive(Clone)]
pub(super) struct Spot {
    pub price: CrewPagePrice,
    pub name: Name,
    /// The words in its line, as they stand there.
    pub says: Option<String>,
    pub line: usize,
}

impl Spot {
    fn amount(&self) -> CrewAmount {
        self.price.amount
    }

    /// For a person who is asked about it: "Mulai dari" and not only the product.
    fn asked(&self) -> CrewPagePrice {
        let mut price = self.price.clone();
        if self.says.is_some() {
            price.beside.clone_from(&self.says);
        }
        price
    }
}

/// Where the price stood that is watched, as a person picked it.
#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Place {
    /// In the data of the shop, and not in the text.
    by_shop: bool,
    own: Digested,
    above: Digested,
    around: Digested,
    /// The nearest lines above it, the nearest first: the name of the product.
    names: Vec<String>,
    /// How much it was at the last look.
    amount: CrewAmount,
    /// The other amounts that a person did not pick: see [`Place::key`].
    known: HashSet<String>,
}

/// What a person knows of one product, for when they save its watch again.
#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Memory {
    product: Option<String>,
    known: HashSet<String>,
}

impl Place {
    /// What `spot` is known by. An amount with the very name of the price, such as
    /// one that is crossed out by its style alone, is known by how much it is.
    fn key(&self, spot: &Spot) -> String {
        if spot.name.own == self.own {
            Self::key_of(spot.amount())
        } else {
            spot.name.own.clone()
        }
    }

    fn key_of(amount: CrewAmount) -> String {
        format!("={}", amount.hundredths())
    }

    fn knows(&self, spot: &Spot) -> bool {
        self.known.contains(&self.key(spot))
    }

    pub(super) fn memory(&self, asked: &[String]) -> Memory {
        Memory {
            product: self.names.first().cloned(),
            known: self.known.iter().chain(asked).cloned().collect(),
        }
    }

    /// Takes over what a person knew of the same product.
    pub(super) fn recall(&mut self, memory: Memory) {
        if memory.product.as_ref() == self.names.first() {
            self.known.extend(memory.known);
            self.known.remove(&Self::key_of(self.amount));
        }
    }

    /// Whether `spot` is the price for sure.
    fn holds(&self, spot: &Spot, limit: &PriceLimit) -> bool {
        // The only price that a shop has for its page may be called anything.
        (self.by_shop && limit.beside.is_none()) || spot.name.around == self.around
    }

    /// Those of `spots` in the product's own part of the page.
    fn own_part<'a>(&self, spots: &[&'a Spot], lines: &[String]) -> Vec<&'a Spot> {
        let has = |name: &String| lines.contains(name);
        let is_there = self.names.iter().any(has);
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
            // The next product.
            if self.knows(spot) && spot.name.above != self.above {
                is_inside = false;
            }
            is_inside
        };
        spots.iter().filter(is_own).copied().collect()
    }

    fn look(&self, page: &Prices, spots: &[&Spot], limit: &PriceLimit) -> Found {
        let is_same = |spot: &&&Spot| spot.amount() == self.amount;
        let mut sure = spots.to_vec();
        sure.retain(|spot| self.holds(spot, limit));
        // The price from before the sale is the price again when it is alone.
        if sure.iter().any(|spot| !self.knows(spot)) {
            sure.retain(|spot| !self.knows(spot));
        }
        let is_one = sure
            .windows(2)
            .all(|two| two[0].amount() == two[1].amount());
        let price = sure.iter().find(is_same);
        let price = price.or_else(|| sure.first().filter(|_| is_one)).copied();
        let place = |spot: &Spot| Self {
            amount: spot.amount(),
            ..self.clone()
        };
        if let Some(price) = price.filter(|price| price.amount() < limit.under) {
            return Found::sure(price.price.clone(), place(price));
        }
        let mut unchanged = spots.iter().filter(is_same);
        let price = price.or_else(|| {
            let spot = unchanged.find(|spot| !self.knows(spot));
            spot.filter(|_| sure.is_empty()).copied()
        });
        let mut maybe = self.own_part(spots, &page.lines);
        maybe.extend(sure);
        maybe.retain(|spot| {
            !self.knows(spot) && price.is_none_or(|price| spot.amount() < price.amount())
        });
        let doubts: HashSet<String> = maybe.iter().map(|spot| self.key(spot)).collect();
        // On the page they stand in this order.
        maybe.extend(price.filter(|_| !doubts.is_empty()));
        maybe.sort_by_key(|spot| std::ptr::from_ref::<Spot>(spot));
        Found {
            price: price.map(|spot| (spot.price.clone(), place(spot))),
            prices: different(maybe.into_iter().map(Spot::asked)),
            doubts: doubts.into_iter().collect(),
        }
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
    /// What each amount is known by that may be the price as well.
    pub doubts: Vec<String>,
    /// Those and the price, for a person to pick from. Empty without a doubt.
    pub prices: Vec<CrewPagePrice>,
}

impl Found {
    fn sure(price: CrewPagePrice, place: Place) -> Self {
        Self {
            price: Some((price, place)),
            doubts: Vec::new(),
            prices: Vec::new(),
        }
    }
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
                let is_there = found.price.is_some() || !found.doubts.is_empty();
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
            let said = |price: &CrewPagePrice| price.beside.as_deref().map(plain);
            let key = |price| format!("{:?}={}", said(price), price.amount.hundredths());
            return Ok(Found {
                price: None,
                doubts: list.iter().map(key).collect(),
                prices: list,
            });
        };
        let place = self.place_of(picked, &spots);
        Ok(Found::sure(picked.price.clone(), place))
    }

    fn place_of(&self, picked: &Spot, spots: &[&Spot]) -> Place {
        let Name {
            above,
            own,
            around,
            lines: (from, to),
        } = picked.name.clone();
        let names = self.lines.get(from..to).unwrap_or_default().iter().rev();
        let names = names.filter(|line| !line.is_empty());
        let mut place = Place {
            by_shop: self.by_shop,
            own,
            above,
            around,
            names: names.take(NAMES_KEPT).cloned().collect(),
            amount: picked.amount(),
            known: HashSet::new(),
        };
        let others = spots.iter().take(MAX_KNOWN);
        place.known = others.map(|spot| place.key(spot)).collect();
        place.known.remove(&Place::key_of(place.amount));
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
    // As a person was asked about it.
    if let Some(asked) = spots.iter().find(|spot| said(&spot.says) == words) {
        return Some(*asked);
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
