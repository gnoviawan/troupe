//! What is known as a person sees it in the settings: the list, newest first,
//! what they take out of it, and what they put back.
//!
//! What was taken out stays in memory for a while ([`BACK_FOR_MS`]), so that it
//! goes back as it was. It is never in a log or in an error, and in the file is
//! only its hash: no mail makes it a party again.

use std::sync::atomic::Ordering;

use serde::Serialize;
use serde_json::{json, Value};

use super::record::{Entry, How};
use super::table::Row;
use super::{stays_here, AddressKind, Held, Keys, Known};
use crate::crew::check::words::addresses_in;
use crate::crew::store::now_ms;
use crate::crew::{CrewError, CrewStore};

/// How many addresses one page of the list has.
const PAGE: usize = 100;
/// How long one that was taken out can go back.
const BACK_FOR_MS: u64 = 10 * 60 * 1_000;
/// How many can go back. The oldest goes when there are more.
const MOST_GONE: usize = 20;
/// The longest address and the longest search a client may send, in bytes.
const LONGEST: usize = 4_096;

/// One address of the list.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Listed<'a> {
    address: &'a str,
    how: How,
    /// The last time, epoch ms.
    last_at: u64,
    /// The groups it is from, when it is from nowhere else and each of them
    /// keeps to itself.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    only_in: Vec<String>,
    /// A site at which a mail address is known too: it counts as known until
    /// that one is taken out as well.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    stays: bool,
}

/// All that Troupe forgot with one press.
pub(super) struct Gone {
    /// The address as the list had it.
    shown: String,
    known: Vec<Row<Entry>>,
    parties: Vec<Row<u64>>,
    at: u64,
}

/// What a person looks for.
struct Search {
    words: String,
    /// The digits of a number, however it is written.
    digits: Option<String>,
}

impl Search {
    fn of(query: &str) -> Self {
        let words = query.trim().to_lowercase();
        let is_number = |c: char| c.is_ascii_digit() || " +-.()".contains(c);
        let digits: String = words.chars().filter(char::is_ascii_digit).collect();
        let digits = digits.trim_start_matches('0').to_string();
        Self {
            digits: Some(digits)
                .filter(|digits| !digits.is_empty() && words.chars().all(is_number)),
            words,
        }
    }

    fn finds(&self, key: &str, shown: &str) -> bool {
        let has_words = |text: &str| text.to_lowercase().contains(&self.words);
        let digits = self.digits.as_ref();
        has_words(shown) || has_words(key) || digits.is_some_and(|digits| key.contains(digits))
    }
}

/// Where a page ended. An address that is used again moves to the top, so the
/// next page has none twice.
type Place = (u64, u64);

fn place_of(row: &Row<Entry>) -> Place {
    (row.value.at, row.keys.number)
}

fn read_place(after: &str) -> Option<Place> {
    let (at, number) = after.split_once('-')?;
    Some((at.parse().ok()?, number.parse().ok()?))
}

/// The address of a row that a person may see: it has a text, and that is no
/// secret.
fn seen(row: &Row<Entry>) -> Option<(&str, &str)> {
    let text = row.value.text.as_ref()?;
    (!row.value.stays_here).then_some((text.key.as_str(), text.shown.as_str()))
}

impl Known {
    fn page(&self, query: &str, after: Option<Place>) -> Value {
        let search = Search::of(query);
        let held = self.held.lock();
        let is_next = |row: &&Row<Entry>| after.is_none_or(|after| place_of(row) < after);
        let is_found =
            |row: &&Row<Entry>| seen(row).is_some_and(|(key, shown)| search.finds(key, shown));
        let mut rows: Vec<&Row<Entry>> =
            held.known.rows().filter(is_next).filter(is_found).collect();
        rows.sort_unstable_by_key(|row| std::cmp::Reverse(place_of(row)));
        let has_more = rows.len() > PAGE;
        rows.truncate(PAGE);
        let mut page = json!({
            "addresses": rows.iter().filter_map(|row| held.listed(row)).collect::<Vec<_>>(),
            "total": held.count(),
        });
        if let Some((at, number)) = rows.last().filter(|_| has_more).map(|row| place_of(row)) {
            page["next"] = json!(format!("{at}-{number}"));
        }
        page
    }

    fn total(&self) -> usize {
        self.held.lock().count()
    }

    /// Troupe is not to know `shown` any more, as a person sees it in the list
    /// or as they type it. Answers whether it did. A site stays known while a
    /// mail address there is.
    pub(super) fn forget(&self, shown: &str) -> bool {
        let addresses = addresses_in(shown);
        let now = now_ms();
        let mut held = self.held.lock();
        let (mut known, mut parties) = (Vec::new(), Vec::new());
        for address in &addresses {
            let keys = Keys::of(address);
            while let Some(row) = held.take(&keys) {
                known.push(row);
            }
            while let Some(row) = held.parties.take(&keys) {
                parties.push(row);
            }
        }
        // One with a disguised host is shown otherwise than it is found.
        for number in held.shown_as(shown) {
            known.extend(held.take_number(number));
        }
        if known.is_empty() && parties.is_empty() {
            return false;
        }
        let all = addresses.iter().filter(|address| !stays_here(address));
        let rows = known.iter().filter(|row| !row.value.stays_here);
        let keys = all.map(Keys::of).chain(rows.map(|row| row.keys.clone()));
        for keys in keys {
            let value = super::day(now);
            held.removed.put(Row { keys, value });
        }
        held.drop_gone(now);
        held.gone.retain(|gone| gone.shown != shown);
        held.gone.push(Gone {
            shown: shown.to_string(),
            known,
            parties,
            at: now,
        });
        let over = held.gone.len().saturating_sub(MOST_GONE);
        held.gone.drain(..over);
        self.unsaved.store(true, Ordering::Release);
        true
    }

    /// Puts back what [`Self::forget`] took out for `shown`, as it was. Answers
    /// whether it is there now.
    pub(super) fn put_back(&self, shown: &str) -> bool {
        let addresses = addresses_in(shown);
        let now = now_ms();
        let mut held = self.held.lock();
        held.drop_gone(now);
        let Some(at) = held.gone.iter().position(|gone| gone.shown == shown) else {
            return !held.shown_as(shown).is_empty();
        };
        let gone = held.gone.remove(at);
        for keys in addresses.iter().map(Keys::of) {
            held.removed.take(&keys);
        }
        for mut row in gone.known {
            held.removed.take(&row.keys);
            if let Some(newer) = held.take(&row.keys) {
                row = row.with(newer);
            }
            held.put(row);
        }
        for row in gone.parties {
            if held.parties.get(&row.keys).is_none() {
                held.parties.put(row);
            }
        }
        held.make_room(now);
        self.unsaved.store(true, Ordering::Release);
        true
    }

    /// Lets go of what was taken out too long ago to go back.
    pub(in crate::crew) fn drop_gone(&self, now: u64) {
        self.held.lock().drop_gone(now);
    }
}

impl Held {
    fn count(&self) -> usize {
        self.known.rows().filter(|row| seen(row).is_some()).count()
    }

    fn listed<'a>(&self, row: &'a Row<Entry>) -> Option<Listed<'a>> {
        let (_, address) = seen(row)?;
        let only_in = &row.value.only_in;
        let keeping = self.who_tells.keeping(only_in);
        Some(Listed {
            address,
            how: row.value.how,
            last_at: row.value.at,
            only_in: if keeping.len() == only_in.len() {
                keeping
            } else {
                Vec::new()
            },
            stays: self.stays_without(row),
        })
    }

    /// Whether the site of `row` is known without it.
    fn stays_without(&self, row: &Row<Entry>) -> bool {
        let address = row.value.address();
        let Some(site) = address.filter(|address| address.kind == AddressKind::Site) else {
            return false;
        };
        let its = super::site_of(&site).and_then(|site| self.by_site.get(&site));
        self.sites.knows(&site.key) && its.is_some_and(|its| its.len() > 1)
    }

    fn shown_as(&self, shown: &str) -> Vec<u64> {
        let is_it = |row: &&Row<Entry>| {
            let text = row.value.text.as_ref();
            text.is_some_and(|text| text.shown == shown)
        };
        let its = self.known.rows().filter(is_it);
        its.map(|row| row.keys.number).collect()
    }

    pub(super) fn drop_gone(&mut self, now: u64) {
        let since = now.saturating_sub(BACK_FOR_MS);
        self.gone.retain(|gone| gone.at >= since);
    }
}

fn checked(text: &str) -> Result<&str, CrewError> {
    if text.len() > LONGEST {
        return Err(CrewError::Invalid(format!(
            "an address or a search is over the limit of {LONGEST} bytes"
        )));
    }
    Ok(text)
}

impl CrewStore {
    /// One page of `crew_addresses`: those with `query` in them, the newest
    /// first, after the place where the page before ended (its `next`).
    pub fn known_addresses(&self, query: &str, after: Option<&str>) -> Result<Value, CrewError> {
        let after = after.map(|after| {
            read_place(after)
                .ok_or_else(|| CrewError::Invalid("`after` is not the end of a page".into()))
        });
        Ok(self.known.page(checked(query)?, after.transpose()?))
    }

    /// `crew_address_forget`: takes `address` out of what is known, or with
    /// `undone` puts it back as it was. Answers how many are listed then, or
    /// `None` when it cannot go back any more. One that is gone already, or
    /// there already, is no error.
    pub fn forget_address(&self, address: &str, undone: bool) -> Result<Option<Value>, CrewError> {
        let address = checked(address)?;
        self.writable()?;
        if self.known.stays {
            return Err(CrewError::Io("the known addresses cannot be saved".into()));
        }
        if !undone {
            self.known.forget(address);
        } else if !self.known.put_back(address) {
            return Ok(None);
        }
        // Not only with the next save of all: who removes one does not want it
        // back after a crash.
        self.known.save();
        Ok(Some(json!({ "total": self.known.total() })))
    }
}

#[cfg(test)]
#[path = "list_tests.rs"]
mod tests;
