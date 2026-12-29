//! What the running answer of a chat is about: whom the user named for it, and
//! the numbers it can have from the user and from tools.

use std::collections::HashMap;

use crate::crew::check::{Address, Amount, Figures, Talk};

/// Under 100, in hundredths. "3 boxes" explains nothing in another answer.
const SMALL: u64 = 100 * 100;
/// Different numbers kept of one answer.
const MAX_OF_ANSWER: usize = 2_000;
const MAX_BEFORE: usize = 200;

/// Numbers in their order, each value once.
#[derive(Default)]
struct Numbers {
    next: u64,
    /// By all ways to read one.
    by_readings: HashMap<Vec<u64>, (u64, Amount)>,
}

impl Numbers {
    /// The one that is written as money stays.
    fn add(&mut self, amount: Amount) {
        self.next += 1;
        let kept = self.by_readings.entry(amount.readings.clone());
        let (at, kept) = kept.or_insert_with(|| (0, amount.clone()));
        *at = self.next;
        if amount.is_money && !kept.is_money {
            *kept = amount;
        }
    }

    fn all(&self) -> Vec<Amount> {
        let mut all: Vec<&(u64, Amount)> = self.by_readings.values().collect();
        all.sort_unstable_by_key(|(at, _)| *at);
        all.into_iter().map(|(_, amount)| amount.clone()).collect()
    }

    /// Keeps the newest `most`. Answers whether some had to go.
    fn keep(&mut self, most: usize) -> bool {
        let Some(over) = self.by_readings.len().checked_sub(most + 1) else {
            return false;
        };
        let mut ages: Vec<u64> = self.by_readings.values().map(|(at, _)| *at).collect();
        let (_, last, _) = ages.select_nth_unstable(over);
        let last = *last;
        self.by_readings.retain(|_, (at, _)| *at > last);
        true
    }
}

fn is_small(amount: &Amount) -> bool {
    amount.readings.iter().all(|reading| *reading < SMALL)
}

#[derive(Default)]
pub(super) struct ChatTalk {
    named: Vec<Address>,
    wrote: Numbers,
    read: Numbers,
    before: Numbers,
    /// A number of this chat is not here any more.
    lost: bool,
}

impl ChatTalk {
    /// Another answer begins. What the user wrote is the newer of the two, so
    /// it stays longer.
    pub(super) fn begins(&mut self) {
        self.named.clear();
        let read = std::mem::take(&mut self.read);
        let wrote = std::mem::take(&mut self.wrote);
        let old = read.all().into_iter().chain(wrote.all());
        for amount in old.filter(|amount| !is_small(amount)) {
            self.before.add(amount);
        }
        self.lost |= self.before.keep(MAX_BEFORE);
    }

    pub(super) fn user_wrote(&mut self, named: Vec<Address>, amounts: Vec<Amount>) {
        for address in named {
            if !self.names(&address) {
                self.named.push(address);
            }
        }
        for amount in amounts {
            self.wrote.add(amount);
        }
        self.lost |= self.wrote.keep(MAX_OF_ANSWER);
    }

    pub(super) fn tool_gave(&mut self, amounts: Vec<Amount>) {
        for amount in amounts.into_iter().filter(|amount| !is_small(amount)) {
            self.read.add(amount);
        }
        self.lost |= self.read.keep(MAX_OF_ANSWER);
    }

    /// Not all that a tool gave was read.
    pub(super) fn missed_some(&mut self) {
        self.lost = true;
    }

    pub(super) fn asks_for(&mut self, to: &[Address]) {
        if to.iter().any(|address| self.names(address)) {
            self.named.clear();
        }
    }

    fn names(&self, address: &Address) -> bool {
        let same = |named: &Address| named.kind == address.kind && named.key == address.key;
        self.named.iter().any(same)
    }

    pub(super) fn now(&self, is_whole: bool) -> Talk {
        Talk {
            named: self.named.clone(),
            figures: Figures {
                wrote: self.wrote.all(),
                read: self.read.all(),
                before: self.before.all(),
                heard_all: is_whole && !self.lost,
            },
        }
    }
}
