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

fn has(named: &[Address], address: &Address) -> bool {
    let same = |named: &Address| named.kind == address.kind && named.key == address.key;
    named.iter().any(same)
}

fn add_new(named: &mut Vec<Address>, more: Vec<Address>) {
    for address in more {
        if !has(named, &address) {
            named.push(address);
        }
    }
}

#[derive(Default)]
pub(super) struct ChatTalk {
    named: Vec<Address>,
    wrote: Numbers,
    /// See [`Talk::pressed`]. They are gone with the answer.
    pressed_named: Vec<Address>,
    pressed: Numbers,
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
        self.pressed_named.clear();
        self.pressed = Numbers::default();
        let read = std::mem::take(&mut self.read);
        let wrote = std::mem::take(&mut self.wrote);
        let old = read.all().into_iter().chain(wrote.all());
        for amount in old.filter(|amount| !is_small(amount)) {
            self.before.add(amount);
        }
        self.lost |= self.before.keep(MAX_BEFORE);
    }

    pub(super) fn user_wrote(&mut self, named: Vec<Address>, amounts: Vec<Amount>) {
        add_new(&mut self.named, named);
        for amount in amounts {
            self.wrote.add(amount);
        }
        self.lost |= self.wrote.keep(MAX_OF_ANSWER);
    }

    /// An AI wrote it, and the user sent it. One that has to go is not `lost`.
    pub(super) fn user_pressed(&mut self, named: Vec<Address>, amounts: Vec<Amount>) {
        add_new(&mut self.pressed_named, named);
        for amount in amounts {
            self.pressed.add(amount);
        }
        self.pressed.keep(MAX_OF_ANSWER);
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
        let goes_to = |named: &[Address]| to.iter().any(|address| has(named, address));
        let goes_to_named = goes_to(&self.named);
        if goes_to_named || goes_to(&self.pressed_named) {
            self.pressed_named.clear();
        }
        // What an AI wrote takes no line away that the user's words give.
        if goes_to_named {
            self.named.clear();
        }
    }

    pub(super) fn now(&self, is_whole: bool) -> Talk {
        Talk {
            named: self.named.clone(),
            pressed: self.pressed_named.clone(),
            figures: Figures {
                wrote: self.wrote.all(),
                pressed: self.pressed.all(),
                read: self.read.all(),
                before: self.before.all(),
                heard_all: is_whole && !self.lost,
            },
        }
    }
}
