//! Which amount on a page is the price that is watched. Shops change the words
//! around it just when it falls, and put other amounts beside it. The rule:
//!
//! 1. Every amount has a name: the words in front of it and behind it, and the
//!    nearest lines above. Dates, counts ("12 ulasan"), "Hemat 26%" and what any
//!    price may have beside it are no part of a name.
//! 2. It is the watched price only when its own words and the lines above both are
//!    those that were picked.
//! 3. When only a part of them is, it is in doubt. So is a new and lower amount in
//!    the same line, or one that says it is on sale or what is paid.
//! 4. One amount that is the price, and none in doubt: that is it. None of either:
//!    there is no price. All else is for a person to pick, never silence and never
//!    "reached".
//! 5. What stood there when a person picked is remembered, and what they were asked:
//!    the same page never asks twice.

use std::collections::{BTreeSet, HashSet};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use troupe_protocol::ws::{CrewAmount, CrewPagePrice, CrewPageProblem};

use super::words::{plain, Kind, Words};
use super::PriceLimit;

/// The most prices a person is given to pick from.
pub(super) const MAX_PRICES: usize = 20;
/// Other amounts near the price that are remembered.
const MAX_OTHERS: usize = 50;

/// What the page calls an amount.
#[derive(Clone, Default, Serialize, Deserialize)]
pub(super) struct Name {
    pub kind: Kind,
    /// A price by the piece or by the month.
    pub is_part: bool,
    /// The words in front of it, or those of the amount it stands beside.
    pub front: Words,
    pub behind: Words,
    /// The nearest lines above that say something, the nearest first.
    pub above: Vec<Words>,
}

/// How well a name fits the one that was picked.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum Fit {
    No,
    /// Enough for an amount that did not change.
    Partly,
    Fully,
}

impl Name {
    /// The words it was told apart by from the others on the page.
    fn key(&self) -> String {
        let above = self.above.iter().map(|words| &*words.said);
        let own = [&*self.front.said, &*self.behind.said];
        own.into_iter().chain(above).collect::<Vec<_>>().join("\n")
    }

    fn fit(&self, picked: &Self) -> Fit {
        let is_kind = self.kind == Kind::Price || self.kind == picked.kind;
        if !is_kind || self.is_part != picked.is_part {
            return Fit::No;
        }
        let own = [(&self.front, &picked.front), (&self.behind, &picked.behind)];
        let own = if own.iter().all(|(now, was)| now.are(was)) {
            Fit::Fully
        } else if own.iter().all(|(now, was)| now.are_like(was)) {
            Fit::Partly
        } else {
            return Fit::No;
        };
        own.min(self.fit_above(picked))
    }

    fn fit_above(&self, picked: &Self) -> Fit {
        let (now, was) = (&self.above, &picked.above);
        let has = |all: &[Words], one: &Words| all.iter().any(|words| words.are(one));
        let is_same =
            now.iter().all(|words| has(was, words)) && was.iter().all(|words| has(now, words));
        if is_same {
            return Fit::Fully;
        }
        // With a name of its own, the line it stands under is enough.
        if !picked.front.tell_nothing() {
            let is_same =
                matches!((now.first(), was.first()), (Some(now), Some(was)) if now.are(was));
            return if is_same { Fit::Fully } else { Fit::Partly };
        }
        let shares = now
            .iter()
            .any(|now| was.iter().any(|was| now.are_like(was)));
        if shares {
            Fit::Partly
        } else {
            Fit::No
        }
    }

    /// Whether no other name stands between them.
    fn stands_under_those_of(&self, other: &Self) -> bool {
        self.above.len() == other.above.len()
            && self
                .above
                .iter()
                .zip(&other.above)
                .all(|(own, other)| own.are(other))
    }

    fn is_of_a_sale(&self) -> bool {
        let mut own = [&self.front, &self.behind].into_iter().chain(&self.above);
        own.any(Words::are_of_a_sale)
    }
}

/// An amount as it stands on the page.
#[derive(Clone)]
pub(super) struct Spot {
    pub price: CrewPagePrice,
    pub name: Name,
    /// In which line. An offer of a shop has one for itself.
    pub line: usize,
    /// All lines near above, whichever amount they are about.
    pub near: Arc<Vec<Words>>,
}

impl Spot {
    /// One from the data of a shop, which gives it a name or none.
    pub(super) fn of_shop((line, price): (usize, &CrewPagePrice)) -> Self {
        Self {
            name: Name {
                front: words_of(price),
                ..Name::default()
            },
            price: price.clone(),
            line,
            near: Arc::default(),
        }
    }

    fn amount(&self) -> CrewAmount {
        self.price.amount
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
    name: Name,
    /// How much it was at the last look.
    amount: CrewAmount,
    /// The names of the other amounts there when it was picked.
    others: HashSet<String>,
    /// The amounts beside it then under the same name, such as an old price that is
    /// crossed out by its style alone.
    beside: Vec<CrewAmount>,
}

impl Place {
    fn holds(&self, spot: &Spot, limit: &PriceLimit) -> bool {
        // The only price that a shop has for its page may be called anything.
        if self.by_shop && limit.beside.is_none() {
            return true;
        }
        match spot.name.fit(&self.name) {
            Fit::Fully => true,
            Fit::Partly => spot.amount() == self.amount,
            Fit::No => false,
        }
    }

    fn knows(&self, spot: &Spot) -> bool {
        self.others.contains(&spot.name.key())
    }

    /// Whether some of the words that were picked stand around `spot`. All do when
    /// there were none.
    fn touches(&self, spot: &Spot) -> bool {
        let words = |name: &Name| -> Vec<Words> {
            let own = [&name.front, &name.behind].into_iter().chain(&name.above);
            own.filter(|words| !words.tell_nothing()).cloned().collect()
        };
        let picked = words(&self.name);
        let around = words(&spot.name);
        let mut around = around.iter().chain(&*spot.near);
        let is_there = |around: &Words, words: &Words| around.have(words) || around.are_like(words);
        picked.is_empty() || around.any(|around| picked.iter().any(|words| is_there(around, words)))
    }

    /// Whether `spot` may be the price in other words. `price` is there still.
    fn may_be(&self, spot: &Spot, price: Option<&Spot>) -> bool {
        let is_kind = match spot.name.kind {
            Kind::Price | Kind::Unsure => true,
            // "Paket 1 kg hemat" is no saving.
            Kind::NoPrice => spot.name.front.have(&self.name.front),
        };
        if !is_kind || self.knows(spot) {
            return false;
        }
        match price {
            Some(price) => {
                let (own, of_price) = (&spot.name, &price.name);
                let is_beside = spot.line == price.line
                    || (own.stands_under_those_of(of_price) && own.front.are_of_what_is_paid());
                let is_whole = !spot.name.is_part || self.name.is_part;
                is_whole
                    && spot.amount() < price.amount()
                    && (is_beside || (spot.name.is_of_a_sale() && self.touches(spot)))
            }
            None => self.touches(spot),
        }
    }

    /// The price again, of the `spots` in its currency.
    fn find<'a>(&self, spots: &[&'a Spot], limit: &PriceLimit) -> Result<&'a Spot, NotFound> {
        let spots = spots.iter().copied();
        let (mut there, rest): (Vec<&Spot>, Vec<&Spot>) =
            spots.partition(|spot| self.holds(spot, limit));
        let is_new = |spot: &&&Spot| !self.knows(spot) && !self.beside.contains(&spot.amount());
        let new: Vec<&Spot> = there.iter().filter(is_new).copied().collect();
        // The price from before the sale is the price again when it is alone.
        if !new.is_empty() {
            there = new;
        }
        let same = there.iter().find(|spot| spot.amount() == self.amount);
        let is_least = there.iter().all(|spot| spot.amount() >= self.amount);
        let price = match (same, &there[..]) {
            // What is new beside it costs more.
            (Some(same), _) if is_least => Some(*same),
            (_, [first, others @ ..]) => {
                if others.iter().any(|spot| spot.amount() != first.amount()) {
                    return Err(unclear(there.iter().map(|spot| &spot.price)));
                }
                Some(*first)
            }
            _ => None,
        };
        let maybe = rest.into_iter().filter(|spot| self.may_be(spot, price));
        let maybe: Vec<&CrewPagePrice> = maybe.map(|spot| &spot.price).collect();
        match price {
            Some(price) if maybe.is_empty() => Ok(price),
            None if maybe.is_empty() => Err(CrewPageProblem::NoPrice.into()),
            price => Err(unclear(
                price.map(|spot| &spot.price).into_iter().chain(maybe),
            )),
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
                let found = place.find(&spots, limit)?;
                let place = Place {
                    name: found.name.clone(),
                    amount: found.amount(),
                    ..place.clone()
                };
                return Ok((found.price.clone(), place));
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
        let name = spot.map(|spot| spot.name.clone()).unwrap_or_default();
        let mut place = Place {
            by_shop: self.by_shop,
            name,
            amount: found.amount,
            others: HashSet::new(),
            beside: Vec::new(),
        };
        let own = place.name.key();
        let mut beside = BTreeSet::new();
        for other in &spots {
            let is_near = spot.is_some_and(|spot| spot.line == other.line) || place.touches(other);
            if !is_near || place.others.len() + beside.len() >= MAX_OTHERS {
                continue;
            }
            let key = other.name.key();
            if key != own {
                place.others.insert(key);
            } else if other.amount() != found.amount {
                beside.insert(other.amount());
            }
        }
        place.beside = beside.into_iter().collect();
        place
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

#[cfg(test)]
#[path = "place_tests.rs"]
mod tests;
