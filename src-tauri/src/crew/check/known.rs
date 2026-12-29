//! What is known, for the whole crew: the addresses the user wrote, those
//! something went to, and those that tools named as a person. What only stood in
//! words is kept for each chat, in memory.
//!
//! An address is learned at these doors:
//!
//! - the user writes: [`Known::begins`] and [`Known::adds`] for the running
//!   answer of a chat, [`Known::wrote`] for a role, a routine or a line of a
//!   skill, [`Known::wrote_before`] for a saved talk;
//! - a request is let through: [`Known::went`];
//! - a tool answers: [`Known::hears`], see [`super::heard`].
//!
//! A phone number or an account that the user typed can be a code, so it is in
//! the file as a hash until something went there. A line that holds a secret
//! gives no numbers at all.
//!
//! An address from a group that keeps to itself is known everywhere, because
//! that only keeps a request quiet. Its name is another matter
//! ([`Known::almost`]), and it goes with its group.
//!
//! Locks: `held` is never locked while something is written to the disk or a
//! text is read, and nothing else is locked under it. So a request never waits.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use parking_lot::Mutex;

use super::alike::{self, Sites};
use super::heard::{Calls, Gave};
use super::words::addresses_in;
use super::{amounts, Address, AddressKind, Almost, Amount, Heard, Likeness, Source, Talk};
use crate::crew::model::CrewState;
use crate::crew::place::Place;
use crate::crew::private::Groups;
use crate::crew::secrets::contains_secret;
use crate::crew::store::now_ms;
use crate::web::sink::AcpEvent;

mod record;
mod table;
mod talk;
use record::{Entry, How, Saved, Text, Yes};
pub(super) use table::Keys;
use table::{Row, Table};
use talk::ChatTalk;

const DAY_MS: u64 = 24 * 60 * 60 * 1_000;
/// Known addresses, and the sources of new ones, go this long after their last
/// use.
pub(super) const KEEP_MS: u64 = 365 * DAY_MS;
const MAX_KNOWN: usize = 5_000;
const PARTY_DAYS: u64 = 30;
const MAX_PARTIES: usize = 20_000;
const MAX_YESES: usize = 5_000;
/// After as many, a new address of the source is not strange for being new.
const YESES_TO_QUIET: u32 = 2;
/// Addresses that stood in words, of one chat. The older half goes when there
/// are more.
const MAX_STOOD: usize = 5_000;
/// Chats that have some. The one that was silent for the longest time forgets
/// them when there are more.
const MAX_CHATS: usize = 100;
/// A shorter number that the user typed is often a code, and its hash tells
/// everybody which.
const FEWEST_DIGITS: usize = 8;

pub(in crate::crew) struct Known {
    path: PathBuf,
    /// Nothing is ever saved: the crew is read-only, or the file has no copy.
    stays: bool,
    unsaved: AtomicBool,
    /// One save at a time, so that an older one never lands last.
    saving: Mutex<()>,
    calls: Calls,
    held: Mutex<Held>,
}

struct Held {
    known: Table<Entry>,
    /// The mail addresses and sites of `known`.
    sites: Sites,
    /// Those by their site.
    by_site: HashMap<String, HashSet<u64>>,
    /// With the day each was last heard.
    parties: Table<u64>,
    yeses: Vec<Yes>,
    talks_read: bool,
    /// Every chat of the record.
    chats: HashMap<String, Chat>,
    /// Every group of it.
    groups: HashSet<String>,
    who_tells: Groups,
    /// Counts what tools gave, so that it has an order.
    clock: u64,
}

#[derive(Default)]
struct Chat {
    place: Place,
    /// All that its tools gave was heard and is still here.
    is_whole: bool,
    stood: Table<Stood>,
    /// What the member put into a call itself. That it comes back from there
    /// does not make it a party.
    own: HashSet<u64>,
    talk: ChatTalk,
    /// By [`Held::clock`].
    heard_at: u64,
}

struct Stood {
    source: Source,
    at: u64,
}

/// What the user wrote, read before anything is locked.
struct Words {
    addresses: Vec<(Address, Keys, bool)>,
    named: Vec<Address>,
    amounts: Vec<Amount>,
}

impl Words {
    fn of(text: &str) -> Self {
        let mut words = Self {
            addresses: Vec::new(),
            named: Vec::new(),
            amounts: Vec::new(),
        };
        for line in text.lines() {
            let has_secret = contains_secret(line);
            let mut found = addresses_in(line);
            found.retain(|address| {
                !has_secret || matches!(address.kind, AddressKind::Mail | AddressKind::Site)
            });
            // In the order in which they are written.
            let line_low = line.to_lowercase();
            found.sort_by_key(|address| line_low.find(&address.key));
            for address in found {
                if address.kind == AddressKind::Mail {
                    words.named.push(address.clone());
                }
                let is_short = matches!(address.kind, AddressKind::Phone | AddressKind::Account)
                    && address.key.len() < FEWEST_DIGITS;
                let stays_here = is_short || contains_secret(&address.shown);
                words
                    .addresses
                    .push((address.clone(), Keys::of(&address), stays_here));
            }
            if !has_secret {
                words.amounts.extend(amounts::read(line));
            }
        }
        words
    }
}

fn day(at: u64) -> u64 {
    at / DAY_MS
}

impl Known {
    /// `is_whole` says that a group that `crew` does not name is gone.
    pub(in crate::crew) fn open(
        data_dir: &Path,
        crew: &CrewState,
        groups: &Groups,
        is_whole: bool,
        is_read_only: bool,
    ) -> Self {
        let path = data_dir.join(record::FILE_NAME);
        let record::Found { saved, stays } = record::load(&path);
        let mut held = Held {
            known: Table::default(),
            sites: Sites::default(),
            by_site: HashMap::new(),
            parties: Table::default(),
            yeses: saved.yeses,
            talks_read: saved.talks_read,
            chats: HashMap::new(),
            groups: HashSet::new(),
            who_tells: groups.clone(),
            clock: 0,
        };
        for row in saved.known {
            held.put(row);
        }
        for row in saved.parties {
            held.parties.put(row);
        }
        held.follow_chats(crew);
        for chat in held.chats.values_mut() {
            chat.is_whole = false;
        }
        held.groups = crew.groups.iter().map(|group| group.id.clone()).collect();
        let forgets = held.forget_groups(&HashSet::new(), is_whole);
        held.drop_old(now_ms());
        Self {
            path,
            stays: stays || is_read_only,
            unsaved: AtomicBool::new(forgets),
            saving: Mutex::new(()),
            calls: Calls::default(),
            held: Mutex::new(held),
        }
    }

    /// The crew changed. Call it after `groups` did ([`Groups::follow`]).
    pub(in crate::crew) fn follow(&self, crew: &CrewState, groups: Groups, is_whole: bool) {
        let now: HashSet<String> = crew.groups.iter().map(|group| group.id.clone()).collect();
        let mut held = self.held.lock();
        held.who_tells = groups;
        held.follow_chats(crew);
        if held.groups == now {
            return;
        }
        let before = std::mem::replace(&mut held.groups, now);
        let new: HashSet<String> = held.groups.difference(&before).cloned().collect();
        if held.forget_groups(&new, is_whole) {
            self.unsaved.store(true, Ordering::Release);
        }
    }

    /// An answer begins in `chat`, or goes on after an account limit. The user
    /// wrote `said` for it, or nobody did.
    pub(in crate::crew) fn begins(&self, chat: &str, goes_on: bool, said: Option<&str>) {
        if !goes_on {
            if let Some(chat) = self.held.lock().chats.get_mut(chat) {
                chat.talk.begins();
            }
        }
        if let Some(said) = said {
            self.adds(chat, said);
        }
    }

    /// The user wrote `words` for the running answer.
    pub(in crate::crew) fn adds(&self, chat: &str, words: &str) {
        let words = Words::of(words);
        let mut held = self.held.lock();
        let Some(its) = held.chats.get_mut(chat) else {
            return;
        };
        its.talk.user_wrote(words.named, words.amounts);
        let place = its.place.clone();
        self.learn(&mut held, words.addresses, place.group(), now_ms());
    }

    /// The user wrote `words` elsewhere: a role, a routine, a line of a skill.
    /// `group` when it is for one alone.
    pub(in crate::crew) fn wrote(&self, group: Option<&str>, words: &str) {
        self.wrote_before(group, words, now_ms());
    }

    /// The same for what the user wrote at `at`.
    pub(super) fn wrote_before(&self, group: Option<&str>, words: &str, at: u64) {
        let words = Words::of(words).addresses;
        self.learn(&mut self.held.lock(), words, group, at);
    }

    fn learn(
        &self,
        held: &mut Held,
        addresses: Vec<(Address, Keys, bool)>,
        group: Option<&str>,
        at: u64,
    ) {
        if addresses.is_empty() {
            return;
        }
        for (address, keys, stays_here) in addresses {
            held.learn(&address, keys, How::Wrote, stays_here, group, at);
        }
        held.known_changed(now_ms());
        self.unsaved.store(true, Ordering::Release);
    }

    /// Hears `event` of `chat`. Asks `is_members` only about a tool's.
    pub(in crate::crew) fn hears(
        &self,
        chat: &str,
        event: &AcpEvent,
        is_members: impl FnOnce() -> bool,
    ) {
        if let Some(call) = self.calls.follow(chat, event, is_members) {
            self.gets(chat, call.read(), now_ms());
        }
    }

    fn gets(&self, chat: &str, gave: Gave, now: u64) {
        let mut held = self.held.lock();
        let held = &mut *held;
        let Some(chat) = held.chats.get_mut(chat) else {
            return;
        };
        held.clock += 1;
        chat.heard_at = held.clock;
        for keys in gave.asked {
            let is_heard = held.known.get(&keys).is_some() || held.parties.get(&keys).is_some();
            if !is_heard && chat.own.len() < MAX_STOOD {
                chat.own.insert(keys.number);
            }
        }
        let today = day(now);
        for keys in gave.people {
            let is_news = held.parties.get(&keys) != Some(&today);
            if is_news && !chat.own.contains(&keys.number) {
                held.parties.take(&keys);
                held.parties.put(Row { keys, value: today });
                self.unsaved.store(true, Ordering::Release);
            }
        }
        for (keys, source) in gave.stood {
            let before = chat.stood.get(&keys).map(|stood| stood.source);
            let source = before.map_or(source, |before| before.better(source));
            let at = held.clock;
            chat.stood.put(Row {
                keys,
                value: Stood { source, at },
            });
        }
        if chat.stood.len() > MAX_STOOD {
            for number in chat.stood.old(0, MAX_STOOD / 2, |stood| stood.at) {
                chat.stood.take_number(number);
            }
            chat.is_whole = false;
        }
        chat.talk.tool_gave(gave.amounts);
        if gave.is_cut {
            chat.is_whole = false;
            chat.talk.missed_some();
        }
        if held.parties.len() > MAX_PARTIES {
            held.drop_old_parties(now);
        }
        held.forget_silent_chat();
    }

    /// Where `address` was heard, asked for a request of `chat`.
    pub(super) fn heard(&self, chat: &str, address: &Address) -> Heard {
        let keys = Keys::of(address);
        let held = self.held.lock();
        let is_known = held.known.get(&keys).is_some()
            || (address.kind == AddressKind::Site && held.sites.knows(&address.key));
        if is_known {
            return Heard::Known;
        }
        if address.kind != AddressKind::Account && held.parties.get(&keys).is_some() {
            return Heard::Party;
        }
        let chat = held.chats.get(chat);
        if let Some(stood) = chat.and_then(|chat| chat.stood.get(&keys)) {
            return Heard::Stood {
                source: stood.source,
                is_quiet: held.is_quiet(stood.source),
            };
        }
        if held.talks_read && chat.is_some_and(|chat| chat.is_whole) {
            Heard::Nowhere
        } else {
            Heard::CannotTell
        }
    }

    /// What `address` looks like and is not, and whether that may be named in
    /// `chat`.
    pub(super) fn almost(&self, chat: &str, address: &Address) -> Option<Almost> {
        let held = self.held.lock();
        let almost = held.sites.almost(address)?;
        let may_name = almost.is_public || held.may_name(chat, &almost);
        Some(Almost { may_name, ..almost })
    }

    pub(super) fn talk(&self, chat: &str) -> Talk {
        let held = self.held.lock();
        let chat = held.chats.get(chat);
        chat.map_or_else(Talk::default, |chat| {
            chat.talk.now(chat.is_whole && held.talks_read)
        })
    }

    pub(super) fn asks_for(&self, chat: &str, to: &[Address]) {
        if let Some(chat) = self.held.lock().chats.get_mut(chat) {
            chat.talk.asks_for(to);
        }
    }

    /// A request of `chat` was let through. `addresses` is all that was in it,
    /// and `sources` where those came from that were shown as new.
    pub(super) fn went(&self, chat: &str, addresses: &[Address], sources: &[Source]) {
        let now = now_ms();
        let mut held = self.held.lock();
        let Some(place) = held.chats.get(chat).map(|chat| chat.place.clone()) else {
            return;
        };
        for address in addresses {
            let stays_here = contains_secret(&address.shown);
            let keys = Keys::of(address);
            held.learn(address, keys, How::Went, stays_here, place.group(), now);
        }
        held.known_changed(now);
        let sources: HashSet<&Source> = sources.iter().collect();
        for source in sources.into_iter().filter(|source| source.can_get_quiet()) {
            held.says_yes(*source, now);
        }
        self.unsaved.store(true, Ordering::Release);
    }

    /// Troupe is not to know `shown` any more, as a person sees it in the list
    /// or as they type it. Answers whether it did. A site stays known while a
    /// mail address there is.
    pub(super) fn forget(&self, shown: &str) -> bool {
        let mut held = self.held.lock();
        let mut found = false;
        for address in addresses_in(shown) {
            let keys = Keys::of(&address);
            while held.take(&keys).is_some() {
                found = true;
            }
            while held.parties.take(&keys).is_some() {
                found = true;
            }
        }
        // One with a disguised host is shown otherwise than it is found.
        for number in held.shown_as(shown) {
            found |= held.take_number(number).is_some();
        }
        if found {
            self.unsaved.store(true, Ordering::Release);
        }
        found
    }

    pub(super) fn are_talks_read(&self) -> bool {
        self.held.lock().talks_read
    }

    pub(super) fn talks_are_read(&self) {
        self.held.lock().talks_read = true;
        self.unsaved.store(true, Ordering::Release);
    }

    pub(in crate::crew) fn is_unsaved(&self) -> bool {
        !self.stays && self.unsaved.load(Ordering::Acquire)
    }

    /// Saves what changed. What cannot be saved stays for the next try.
    pub(in crate::crew) fn save(&self) {
        if !self.is_unsaved() {
            return;
        }
        let _saving = self.saving.lock();
        let saved = {
            let mut held = self.held.lock();
            self.unsaved.store(false, Ordering::Release);
            held.drop_old(now_ms());
            held.on_disk()
        };
        if let Err(error) = record::write(&self.path, saved) {
            self.unsaved.store(true, Ordering::Release);
            log::warn!("[crew] the known addresses were not saved: {error}");
        }
    }
}

impl Held {
    fn put(&mut self, row: Row<Entry>) {
        if let Some(address) = row.value.address() {
            self.sites.add(&address);
            if let Some(site) = site_of(&address) {
                let its = self.by_site.entry(site).or_default();
                its.insert(row.keys.number);
            }
        }
        self.known.put(row);
    }

    fn take(&mut self, keys: &Keys) -> Option<Row<Entry>> {
        let row = self.known.take(keys)?;
        self.leaves(&row);
        Some(row)
    }

    fn take_number(&mut self, number: u64) -> Option<Row<Entry>> {
        let row = self.known.take_number(number)?;
        self.leaves(&row);
        Some(row)
    }

    fn shown_as(&self, shown: &str) -> Vec<u64> {
        let is_it = |row: &&Row<Entry>| {
            let text = row.value.text.as_ref();
            text.is_some_and(|text| text.shown == shown)
        };
        let its = self.known.rows().filter(is_it);
        its.map(|row| row.keys.number).collect()
    }

    fn leaves(&mut self, row: &Row<Entry>) {
        let Some(address) = row.value.address() else {
            return;
        };
        self.sites.remove(&address);
        let Some(site) = site_of(&address) else {
            return;
        };
        if let Some(its) = self.by_site.get_mut(&site) {
            its.remove(&row.keys.number);
            if its.is_empty() {
                self.by_site.remove(&site);
            }
        }
    }

    /// The user wrote `address`, or something went there, in `group` or outside
    /// of all groups. One that is deleted teaches nothing any more.
    fn learn(
        &mut self,
        address: &Address,
        keys: Keys,
        how: How,
        stays_here: bool,
        group: Option<&str>,
        at: u64,
    ) {
        if group.is_some_and(|group| !self.groups.contains(group)) {
            return;
        }
        let is_number = matches!(address.kind, AddressKind::Phone | AddressKind::Account);
        let text = (how == How::Went || !is_number).then(|| Text {
            key: address.key.clone(),
            shown: address.shown.clone(),
        });
        let old = self.take(&keys);
        let only_in = match (&old, group) {
            (None, Some(group)) => vec![group.to_string()],
            (Some(old), Some(group)) if !old.value.only_in.is_empty() => {
                let mut groups = old.value.only_in.clone();
                if !groups.iter().any(|id| id == group) {
                    groups.push(group.to_string());
                }
                groups
            }
            _ => Vec::new(),
        };
        let new = Row {
            keys,
            value: Entry {
                kind: address.kind,
                text,
                how,
                at,
                only_in: only_in.clone(),
                stays_here,
            },
        };
        let row = match old {
            // What went there keeps its text, however it is written now.
            Some(old) if old.value.text.is_some() && new.value.text.is_none() => Row {
                value: Entry {
                    at: at.max(old.value.at),
                    only_in,
                    ..old.value
                },
                keys: old.keys,
            },
            Some(old) => Row {
                value: Entry {
                    at: at.max(old.value.at),
                    how: if old.value.how == How::Went {
                        How::Went
                    } else {
                        how
                    },
                    ..new.value
                },
                keys: new.keys,
            },
            None => new,
        };
        self.put(row);
    }

    fn says_yes(&mut self, source: Source, at: u64) {
        let mut yeses = self.yeses.iter_mut();
        if let Some(yes) = yeses.find(|yes| yes.source == source) {
            yes.count = yes.count.saturating_add(1);
            yes.at = at;
            return;
        }
        self.yeses.push(Yes {
            source,
            count: 1,
            at,
        });
    }

    fn is_quiet(&self, source: Source) -> bool {
        let mut yeses = self.yeses.iter();
        yeses.any(|yes| yes.source == source && yes.count >= YESES_TO_QUIET)
    }

    /// Whether somebody may be told in `chat` that the user knows what `almost`
    /// is like: one of the addresses that make it known is from elsewhere than
    /// from another group that keeps to itself.
    fn may_name(&self, chat: &str, almost: &Almost) -> bool {
        let Some(chat) = self.chats.get(chat) else {
            return false;
        };
        let may_tell = |entry: &Entry| {
            let mut groups = entry.only_in.iter().map(std::slice::from_ref);
            entry.only_in.is_empty() || groups.any(|id| self.who_tells.may_tell(id, &chat.place))
        };
        if almost.likeness == Likeness::Name {
            let mail = Address {
                kind: AddressKind::Mail,
                key: almost.like.clone(),
                shown: almost.like.clone(),
            };
            return self.known.get(&Keys::of(&mail)).is_some_and(may_tell);
        }
        let its = self.by_site.get(&almost.like).into_iter().flatten();
        its.filter_map(|number| self.known.row(*number))
            .any(may_tell)
    }

    /// Chats that are new here were heard from their beginning.
    fn follow_chats(&mut self, crew: &CrewState) {
        let personal = crew.members.iter().filter_map(|member| {
            let chat = member.chat_id.as_deref()?;
            Some((chat, Place::Personal))
        });
        let placed = crew.place_chats.iter();
        let placed = placed.map(|chat| (chat.chat_id.as_str(), chat.place.clone()));
        let kept = crew.retained_chats.iter();
        let kept = kept.map(|chat| (chat.chat_id.as_str(), chat.place.clone()));
        let mut before = std::mem::take(&mut self.chats);
        for (id, place) in personal.chain(placed).chain(kept) {
            let mut chat = before.remove(id).unwrap_or_else(|| Chat {
                is_whole: true,
                ..Chat::default()
            });
            chat.place = place;
            self.chats.insert(id.to_string(), chat);
        }
    }

    /// Takes the groups that are gone out of what is known. What was only in one
    /// that kept to itself goes with it. `new` have an id that an earlier group
    /// may have had. Without `is_whole` a group that is not there may only be
    /// lost. Answers whether something changed.
    fn forget_groups(&mut self, new: &HashSet<String>, is_whole: bool) -> bool {
        let is_gone = |id: &String| new.contains(id) || (is_whole && !self.groups.contains(id));
        let was_open = |id: &String| {
            let keeping = self.who_tells.keeping(std::slice::from_ref(id));
            !new.contains(id) && keeping.is_empty()
        };
        let mut changed = Vec::new();
        for row in self.known.rows() {
            let (gone, left): (Vec<_>, Vec<_>) =
                row.value.only_in.iter().cloned().partition(is_gone);
            if gone.is_empty() {
                continue;
            }
            let only_in = if gone.iter().any(was_open) {
                Some(Vec::new())
            } else {
                Some(left).filter(|left| !left.is_empty())
            };
            changed.push((row.keys.clone(), only_in));
        }
        let has_changed = !changed.is_empty();
        for (keys, only_in) in changed {
            let row = self.take(&keys);
            if let (Some(mut row), Some(only_in)) = (row, only_in) {
                row.value.only_in = only_in;
                self.put(row);
            }
        }
        has_changed
    }

    fn known_changed(&mut self, now: u64) {
        if self.known.len() > MAX_KNOWN {
            self.drop_old_known(now);
        }
    }

    fn drop_old(&mut self, now: u64) {
        self.drop_old_known(now);
        self.drop_old_parties(now);
        let since = now.saturating_sub(KEEP_MS);
        self.yeses.retain(|yes| yes.at >= since);
        if self.yeses.len() > MAX_YESES {
            self.yeses
                .sort_unstable_by_key(|yes| std::cmp::Reverse(yes.at));
            self.yeses.truncate(MAX_YESES);
        }
    }

    fn drop_old_known(&mut self, now: u64) {
        let since = now.saturating_sub(KEEP_MS);
        for number in self.known.old(since, MAX_KNOWN, |entry| entry.at) {
            self.take_number(number);
        }
    }

    fn drop_old_parties(&mut self, now: u64) {
        let since = day(now).saturating_sub(PARTY_DAYS);
        for number in self.parties.old(since, MAX_PARTIES, |day| *day) {
            self.parties.take_number(number);
        }
    }

    fn forget_silent_chat(&mut self) {
        let has_some = |chat: &&mut Chat| chat.stood.len() > 0;
        if self.chats.values_mut().filter(has_some).count() <= MAX_CHATS {
            return;
        }
        let chats = self.chats.values_mut().filter(has_some);
        if let Some(chat) = chats.min_by_key(|chat| chat.heard_at) {
            chat.stood = Table::default();
            chat.is_whole = false;
        }
    }

    fn on_disk(&self) -> Saved {
        let known = self.known.rows().filter(|row| !row.value.stays_here);
        Saved {
            talks_read: self.talks_read,
            known: known.cloned().collect(),
            parties: self.parties.rows().cloned().collect(),
            yeses: self.yeses.clone(),
            ..Saved::default()
        }
    }
}

/// The site that `address` makes known.
fn site_of(address: &Address) -> Option<String> {
    let host = match address.kind {
        AddressKind::Mail => address.key.rsplit_once('@')?.1,
        AddressKind::Site => &address.key,
        AddressKind::Phone | AddressKind::Account => return None,
    };
    Some(alike::site(host))
}

#[cfg(test)]
#[path = "known_tests.rs"]
mod tests;
