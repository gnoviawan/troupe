//! What is found by an address without a comparison with every one that is
//! there, and without the address itself: only numbers made of it are kept.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::crew::check::{alike, Address, AddressKind};

/// The digits a phone number has at least, to be the end of another.
const FEWEST_DIGITS: usize = 8;
/// How much longer the other is at most: its country.
const MOST_LONGER: usize = 3;

/// The numbers of one address.
#[derive(Clone, Serialize, Deserialize)]
#[cfg_attr(test, derive(Debug, PartialEq))]
pub(in crate::crew::check) struct Keys {
    pub(in crate::crew::check) number: u64,
    /// Of a phone number without its first one to three digits.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    tails: Vec<u64>,
}

impl Keys {
    /// A site is found by what somebody registers, a short link by all of it.
    pub(in crate::crew::check) fn of(address: &Address) -> Self {
        let key = &address.key;
        match address.kind {
            AddressKind::Site if !key.contains('/') => {
                Self::new(AddressKind::Site, &alike::site(key))
            }
            kind => Self::new(kind, key),
        }
    }

    fn new(kind: AddressKind, key: &str) -> Self {
        let tail = |cut| key.get(cut..).filter(|tail| tail.len() >= FEWEST_DIGITS);
        let tails = (1..=MOST_LONGER).filter_map(tail);
        Self {
            number: number(kind, key),
            tails: match kind {
                AddressKind::Phone => tails.map(|tail| number(kind, tail)).collect(),
                AddressKind::Mail | AddressKind::Account | AddressKind::Site => Vec::new(),
            },
        }
    }
}

/// The same in every Troupe, because it is in the file.
fn number(kind: AddressKind, key: &str) -> u64 {
    let kind = match kind {
        AddressKind::Mail => "mail",
        AddressKind::Phone => "phone",
        AddressKind::Account => "account",
        AddressKind::Site => "site",
    };
    let hash = Sha256::digest(format!("{kind} {key}"));
    let first = hash.iter().take(8);
    first.fold(0, |number, byte| (number << 8) | u64::from(*byte))
}

#[derive(Clone, Serialize, Deserialize)]
#[cfg_attr(test, derive(Debug, PartialEq))]
pub(super) struct Row<T> {
    pub(super) keys: Keys,
    pub(super) value: T,
}

pub(super) struct Table<T> {
    rows: HashMap<u64, Row<T>>,
    /// The row each tail is of. Of two rows with one the newer has it.
    tails: HashMap<u64, u64>,
}

impl<T> Default for Table<T> {
    fn default() -> Self {
        Self {
            rows: HashMap::new(),
            tails: HashMap::new(),
        }
    }
}

impl<T> Table<T> {
    /// The number of the row that has the address of `keys`, for a phone number
    /// also when one of the two has its country and the other has not.
    fn find(&self, keys: &Keys) -> Option<u64> {
        let mut own = [keys.number].into_iter().chain(keys.tails.iter().copied());
        own.find(|number| self.rows.contains_key(number))
            .or_else(|| self.tails.get(&keys.number).copied())
    }

    pub(super) fn get(&self, keys: &Keys) -> Option<&T> {
        let number = self.find(keys)?;
        self.rows.get(&number).map(|row| &row.value)
    }

    pub(super) fn row(&self, number: u64) -> Option<&T> {
        self.rows.get(&number).map(|row| &row.value)
    }

    pub(super) fn put(&mut self, row: Row<T>) {
        let number = row.keys.number;
        self.tails
            .extend(row.keys.tails.iter().map(|tail| (*tail, number)));
        self.rows.insert(number, row);
    }

    pub(super) fn take(&mut self, keys: &Keys) -> Option<Row<T>> {
        let number = self.find(keys)?;
        self.take_number(number)
    }

    pub(super) fn take_number(&mut self, number: u64) -> Option<Row<T>> {
        let row = self.rows.remove(&number)?;
        for tail in &row.keys.tails {
            if self.tails.get(tail) == Some(&number) {
                self.tails.remove(tail);
            }
        }
        Some(row)
    }

    pub(super) fn len(&self) -> usize {
        self.rows.len()
    }

    pub(super) fn rows(&self) -> impl Iterator<Item = &Row<T>> {
        self.rows.values()
    }

    /// The rows that are in the way: those from before `since`, and the oldest
    /// ones when there are more than `most`.
    pub(super) fn old(&self, since: u64, most: usize, at: impl Fn(&T) -> u64) -> Vec<u64> {
        let ages = self.rows.iter();
        let mut ages: Vec<(u64, u64)> = ages
            .map(|(number, row)| (at(&row.value), *number))
            .collect();
        let past = ages.iter().filter(|(at, _)| *at < since).count();
        let gone = past.max(ages.len().saturating_sub(most));
        if gone < ages.len() {
            ages.select_nth_unstable(gone);
            ages.truncate(gone);
        }
        ages.into_iter().map(|(_, number)| number).collect()
    }
}
