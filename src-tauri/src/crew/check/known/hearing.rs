//! What tools gave is read beside the chats, because an answer can be a whole
//! page and its agent waits meanwhile. A request that follows needs all of it, so
//! it first reads what is still waiting ([`Known::catch_up`]).

use std::collections::{HashSet, VecDeque};

use parking_lot::Mutex;

use super::{Held, Known, Row, Table, MAX_OWN, MAX_REMOVED, OWN_DAYS, REMOVED_DAYS};
use crate::crew::check::heard::{Call, Gave};
use crate::crew::check::SourcePlace;
use crate::crew::store::now_ms;
use crate::telemetry::crash;
use crate::web::sink::AcpEvent;

#[derive(Default)]
pub(super) struct Hearing {
    /// Calls that are over, each with its chat, in the order in which they
    /// ended.
    waiting: Mutex<VecDeque<(String, Call)>>,
    /// Locked while one is taken out and read, so that the next is heard after
    /// it. Locked before all else in here.
    reading: Mutex<()>,
}

impl Known {
    /// Hears `event` of `chat`. Asks `is_members` only about a tool's. Answers
    /// whether [`Self::catch_up`] has something to do, on a thread that may
    /// wait.
    pub(in crate::crew) fn hears(
        &self,
        chat: &str,
        event: &AcpEvent,
        is_members: impl FnOnce() -> bool,
    ) -> bool {
        let Some(call) = self.calls.follow(chat, event, is_members) else {
            return false;
        };
        let mut waiting = self.hearing.waiting.lock();
        waiting.push_back((chat.to_string(), call));
        true
    }

    /// Reads what waits. After it all is heard that ended before it, whoever
    /// read that.
    pub(in crate::crew) fn catch_up(&self) {
        let mut left = self.hearing.waiting.lock().len();
        loop {
            // Also when nothing waits: the last one may still be read.
            let _reading = self.hearing.reading.lock();
            if left == 0 {
                return;
            }
            left -= 1;
            let next = self.hearing.waiting.lock().pop_front();
            let Some((chat, call)) = next else { return };
            // A panic may quote what it read.
            let gave = crash::quietly(|| call.read()).unwrap_or_else(|place| {
                log::warn!("[crew] what a tool gave could not be heard: {place}");
                Gave {
                    is_cut: true,
                    ..Gave::default()
                }
            });
            self.gets(&chat, gave, now_ms());
        }
    }
}

impl Held {
    /// Takes those out of `gave` that a person took out of the list, and whom a
    /// mail of one of these names: who sends that may not be who it was. Answers
    /// whether something changed.
    pub(super) fn lacks_removed(&mut self, gave: &mut Gave, today: u64) -> bool {
        if self.removed.len() == 0 {
            return false;
        }
        let named = gave.stood.iter().filter(|(_, source)| {
            source.place == SourcePlace::Mail && self.removed.row(source.id).is_some()
        });
        let named: HashSet<u64> = named.map(|(keys, _)| keys.number).collect();
        let mut heard = Vec::new();
        for people in [&mut gave.senders, &mut gave.people] {
            people.retain(|keys| {
                let day = self.removed.get(keys);
                if day.is_some_and(|day| *day != today) {
                    heard.push(keys.clone());
                }
                day.is_none() && !named.contains(&keys.number)
            });
        }
        let has_changed = !heard.is_empty();
        for keys in heard {
            self.removed.take(&keys);
            self.removed.put(Row { keys, value: today });
        }
        has_changed
    }

    pub(super) fn drop_old_removed(&mut self, today: u64) {
        let since = today.saturating_sub(REMOVED_DAYS);
        for number in self.removed.old(since, MAX_REMOVED, |day| *day) {
            self.removed.take_number(number);
        }
    }

    /// Notes the people an app named on the day `today`, but for those that a
    /// member put there itself. Answers whether something changed.
    pub(super) fn meets(&mut self, gave: Gave, today: u64) -> bool {
        let mut has_changed = false;
        for keys in gave.senders {
            has_changed |= self.own.take(&keys).is_some();
            has_changed |= self.is_party_on(Row { keys, value: today });
        }
        let mut own = Table::default();
        for keys in gave.asked {
            let is_heard = self.known.get(&keys).is_some() || self.parties.get(&keys).is_some();
            if !is_heard {
                own.put(Row { keys, value: today });
            }
        }
        let misses_some = self.own_missed.is_some_and(|day| day + OWN_DAYS >= today);
        for keys in gave.people {
            let row = Row { keys, value: today };
            if own.get(&row.keys).is_some() {
                continue;
            }
            if self.own.get(&row.keys).is_some() {
                has_changed |= self.is_own_on(row);
            } else if !misses_some || self.parties.get(&row.keys).is_some() {
                has_changed |= self.is_party_on(row);
            }
        }
        if gave.only_looks {
            return has_changed;
        }
        for row in own.rows() {
            has_changed |= self.is_own_on(row.clone());
        }
        if gave.is_asked_cut {
            self.own_missed = Some(today);
            has_changed = true;
        }
        has_changed
    }

    fn is_party_on(&mut self, row: Row<u64>) -> bool {
        let is_news = self.parties.get(&row.keys) != Some(&row.value);
        if is_news {
            self.parties.take(&row.keys);
            self.parties.put(row);
        }
        is_news
    }

    /// When there is no room, new people of apps are no parties for as long as
    /// this one would have been there.
    fn is_own_on(&mut self, row: Row<u64>) -> bool {
        let before = self.own.get(&row.keys);
        if before == Some(&row.value) {
            return false;
        }
        if before.is_none() && self.own.len() >= MAX_OWN {
            if self.own_missed == Some(row.value) {
                return false;
            }
            self.drop_old_own(row.value);
            if self.own.len() >= MAX_OWN {
                self.own_missed = Some(row.value);
                return true;
            }
        }
        self.own.take(&row.keys);
        self.own.put(row);
        true
    }

    pub(super) fn drop_old_own(&mut self, today: u64) {
        let since = today.saturating_sub(OWN_DAYS);
        for number in self.own.old(since, MAX_OWN, |day| *day) {
            self.own.take_number(number);
        }
    }
}
