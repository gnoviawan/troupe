//! What is known, for the whole crew: the addresses the user wrote, those
//! something went to, and those that tools named as a person. What only stood in
//! words is kept for each chat, in memory.
//!
//! An address is learned at these doors:
//!
//! - the user writes: [`Known::begins`], [`Known::adds`] and [`Known::edits`]
//!   for the running answer of a chat, [`Known::wrote`] for a role, a routine or
//!   a line of a skill, [`Known::wrote_before`] for a saved talk, but none of
//!   what they typed on their phone ([`on_phone`]);
//! - a request is let through: [`Known::went`];
//! - a tool answers: [`Known::hears`], see [`super::heard`].
//!
//! A person takes one out in the settings, and can put it back: [`list`].
//!
//! A phone number or an account that the user typed can be a code, so it is in
//! the file as a hash until something went there. A line that holds a secret
//! gives no numbers at all.
//!
//! An address from a group that keeps to itself is known everywhere, because
//! that only keeps a request quiet. Its name is another matter
//! ([`Known::almost`]), and it goes with its group.
//!
//! Not a party is what a member put into a call itself, in whatever chat, and
//! got back from an app: that did not come from outside.
//!
//! Locks: `held` is never locked while something is written to the disk or a
//! text is read, and nothing else is locked under it. So a request waits only
//! for what tools gave before it ([`hearing`]).

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use parking_lot::Mutex;

use super::alike::{self, Sites};
use super::heard::{Calls, Gave};
use super::words::heard_in;
use super::{Address, AddressKind, Almost, Amount, Heard, Source, Talk};
use crate::crew::model::CrewState;
use crate::crew::place::Place;
use crate::crew::private::Groups;
use crate::crew::secrets::contains_secret;
use crate::crew::store::now_ms;

mod chats;
mod hearing;
mod like;
mod list;
pub(super) mod on_phone;
mod record;
mod table;
mod talk;
use hearing::Hearing;
use list::Gone;
use record::{Entry, How, Saved, Text, Yes};
pub(super) use table::Keys;
use table::{Row, Table};
use talk::ChatTalk;

const DAY_MS: u64 = 24 * 60 * 60 * 1_000;
/// Known addresses, and the sources of new ones, go this long after their last
/// use.
pub(super) const KEEP_MS: u64 = 365 * DAY_MS;
const MAX_KNOWN: usize = 5_000;
/// A site that the user wrote so long before one that looks like it is the right
/// one of the two. Of two in one talk nobody can tell.
const SETTLED_MS: u64 = 30 * DAY_MS;
const PARTY_DAYS: u64 = 30;
const MAX_PARTIES: usize = 20_000;
/// So long a member's own address counts as its own, and is no party because an
/// app gives it.
const OWN_DAYS: u64 = 180;
const MAX_OWN: usize = 20_000;
/// So long an address that a person took out of the list is no party.
const REMOVED_DAYS: u64 = 365;
const MAX_REMOVED: usize = 5_000;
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
    hearing: Hearing,
    held: Mutex<Held>,
}

struct Held {
    known: Table<Entry>,
    /// The mail addresses and sites of `known`.
    sites: Sites,
    /// Those by their site, the one that is known for the longest time first.
    by_site: HashMap<String, BTreeSet<(u64, u64)>>,
    /// How many of a site something went to. The others the user only wrote.
    went_to: HashMap<String, usize>,
    /// With the day each was last heard.
    parties: Table<u64>,
    /// What members put into calls themselves, with the day each was last heard.
    own: Table<u64>,
    /// The last day on which some of that could not be noted.
    own_missed: Option<u64>,
    yeses: Vec<Yes>,
    talks_read: bool,
    /// What a person took out of the list, with the day it was last heard. No
    /// mail and no saved talk brings it back, but the person does, and a yes.
    removed: Table<u64>,
    /// Taken out a moment ago, so they can go back. In memory only.
    gone: Vec<Gone>,
    /// What was learned is in a file that cannot be read.
    lacks_file: bool,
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
    /// What the user typed on their phone.
    on_phone: Table<()>,
    talk: ChatTalk,
    /// What the member was asked to look at again: `Again::ids`. Until an answer
    /// begins that is about something else.
    looked_at: HashSet<u64>,
    /// The chat that has all of this now ([`Held::hand_on`]). What a tool gave
    /// at the end of this one may still have to be read.
    goes_on_in: Option<String>,
    /// By [`Held::clock`].
    heard_at: u64,
}

struct Stood {
    source: Source,
    at: u64,
}

/// An address to learn.
struct New {
    address: Address,
    keys: Keys,
    /// See [`Entry::stays_here`].
    stays_here: bool,
}

/// What the user wrote, read before anything is locked.
struct Words {
    addresses: Vec<New>,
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
            let (found, amounts) = heard_in(line);
            for address in found {
                if has_secret && is_number(&address) {
                    continue;
                }
                if address.kind == AddressKind::Mail {
                    words.named.push(address.clone());
                }
                words.addresses.push(New {
                    keys: Keys::of(&address),
                    stays_here: stays_here(&address),
                    address,
                });
            }
            if !has_secret {
                words.amounts.extend(amounts);
            }
        }
        words
    }

    /// Without the addresses that stand in `before` too.
    fn without(mut self, before: &str) -> Self {
        let old = Self::of(before).addresses;
        let old: HashSet<u64> = old.iter().map(|old| old.keys.number).collect();
        self.addresses.retain(|new| !old.contains(&new.keys.number));
        self
    }
}

fn is_number(address: &Address) -> bool {
    matches!(address.kind, AddressKind::Phone | AddressKind::Account)
}

/// See [`Entry::stays_here`], for an address that nothing went to yet.
fn stays_here(address: &Address) -> bool {
    let is_short = is_number(address) && address.key.len() < FEWEST_DIGITS;
    is_short || contains_secret(&address.shown)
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
            went_to: HashMap::new(),
            parties: Table::default(),
            own: Table::default(),
            own_missed: saved.own_missed,
            yeses: saved.yeses,
            talks_read: saved.talks_read,
            removed: Table::default(),
            gone: Vec::new(),
            lacks_file: stays,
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
        for row in saved.removed {
            held.removed.put(row);
        }
        for row in saved.own {
            held.own.put(row);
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
            hearing: Hearing::default(),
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
        // What was taken out may be of a group that is gone now.
        held.gone.clear();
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
            // What tools gave belongs to the answer before.
            self.catch_up();
            if let Some(chat) = self.held.lock().chats.get_mut(chat) {
                chat.talk.begins();
                chat.looked_at.clear();
            }
        }
        if let Some(said) = said {
            self.adds(chat, said);
        }
    }

    /// The user wrote `words` for the running answer.
    pub(in crate::crew) fn adds(&self, chat: &str, words: &str) {
        self.adds_all(chat, Words::of(words));
    }

    /// The user sent `words` that an AI wrote. Nobody gets known by it: a request
    /// that differs is told, and that is all.
    pub(in crate::crew) fn presses(&self, chat: &str, words: &str) {
        let words = Words::of(words);
        if let Some(chat) = self.held.lock().chats.get_mut(chat) {
            chat.talk.user_pressed(words.named, words.amounts);
        }
    }

    /// The user sent `edit` instead of the member's `draft`, `None` when that is
    /// not known any more. Who stood in the draft is as new as before: to leave
    /// an address in it is not to write it.
    pub(in crate::crew) fn edits(&self, chat: &str, edit: &str, draft: Option<&str>) {
        let words = Words::of(edit).without(draft.unwrap_or(edit));
        self.adds_all(chat, words);
    }

    fn adds_all(&self, chat: &str, words: Words) {
        let mut held = self.held.lock();
        let Some(its) = held.chats.get_mut(chat) else {
            return;
        };
        its.talk.user_wrote(words.named, words.amounts);
        let place = its.place.clone();
        self.learn(&mut held, words.addresses, place.group(), now_ms());
    }

    /// The user wrote `words` elsewhere: a role, a routine, a line of a skill.
    /// `group` when it is for one alone. An address in the words that stood there
    /// `before` is as new as it was: a member may have written it.
    pub(in crate::crew) fn wrote(&self, group: Option<&str>, words: &str, before: &str) {
        let words = Words::of(words).without(before).addresses;
        self.learn(&mut self.held.lock(), words, group, now_ms());
    }

    /// The same for what the first reading finds, written at `at`. It teaches
    /// nothing that a person took out of the list.
    pub(super) fn wrote_before(&self, group: Option<&str>, words: &str, at: u64) {
        let mut words = Words::of(words).addresses;
        let mut held = self.held.lock();
        words.retain(|new| held.removed.get(&new.keys).is_none());
        self.learn(&mut held, words, group, at);
    }

    fn learn(&self, held: &mut Held, new: Vec<New>, group: Option<&str>, at: u64) {
        if new.is_empty() {
            return;
        }
        for new in new {
            held.learn(new, How::Wrote, group, at);
        }
        held.make_room(now_ms());
        self.unsaved.store(true, Ordering::Release);
    }

    fn gets(&self, chat: &str, mut gave: Gave, now: u64) {
        let mut held = self.held.lock();
        let held = &mut *held;
        if held.lacks_removed(&mut gave, day(now)) {
            self.unsaved.store(true, Ordering::Release);
        }
        let goes_on_in = held.chats.get(chat).and_then(|it| it.goes_on_in.clone());
        let chat = goes_on_in.as_deref().unwrap_or(chat);
        let Some(chat) = held.chats.get_mut(chat) else {
            return;
        };
        held.clock += 1;
        chat.heard_at = held.clock;
        for (keys, source) in std::mem::take(&mut gave.stood) {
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
        chat.talk.tool_gave(std::mem::take(&mut gave.amounts));
        if gave.is_cut {
            chat.is_whole = false;
            chat.talk.missed_some();
        }
        if held.meets(gave, day(now)) {
            self.unsaved.store(true, Ordering::Release);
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
        if chat.is_some_and(|chat| chat.on_phone.get(&keys).is_some()) {
            Heard::OnPhone
        } else if held.knows_all() && chat.is_some_and(|chat| chat.is_whole) {
            Heard::Nowhere
        } else {
            Heard::CannotTell
        }
    }

    /// What `address` looks like and is not, and whether that may be named in
    /// `chat`. Also of one that the user wrote: maybe to say that it is wrong.
    /// `None` once something went there.
    pub(super) fn almost(&self, chat: &str, address: &Address) -> Option<Almost> {
        let held = self.held.lock();
        let almost = held.almost(address)?;
        let may_name = almost.is_public || held.may_name(chat, &almost);
        Some(Almost { may_name, ..almost })
    }

    pub(super) fn talk(&self, chat: &str) -> Talk {
        let held = self.held.lock();
        let chat = held.chats.get(chat);
        chat.map_or_else(Talk::default, |chat| {
            chat.talk.now(chat.is_whole && held.knows_all())
        })
    }

    /// The member of `chat` looks again at the things with these `ids`.
    pub(in crate::crew) fn looks_again(&self, chat: &str, ids: &[u64]) {
        if let Some(chat) = self.held.lock().chats.get_mut(chat) {
            chat.looked_at.extend(ids);
        }
    }

    pub(super) fn looked_at(&self, chat: &str) -> HashSet<u64> {
        let held = self.held.lock();
        let chat = held.chats.get(chat);
        chat.map(|chat| chat.looked_at.clone()).unwrap_or_default()
    }

    pub(super) fn asks_for(&self, chat: &str, to: &[Address]) {
        if let Some(chat) = self.held.lock().chats.get_mut(chat) {
            chat.talk.asks_for(to);
        }
    }

    /// A request of `chat` was let through. `addresses` is all that it went to
    /// or that a line of it named, and `sources` where those came from that were
    /// shown as new.
    pub(super) fn went(&self, chat: &str, addresses: &[Address], sources: &[Source]) {
        let now = now_ms();
        let mut held = self.held.lock();
        let Some(place) = held.chats.get(chat).map(|chat| chat.place.clone()) else {
            return;
        };
        for address in addresses {
            let new = New {
                address: address.clone(),
                keys: Keys::of(address),
                stays_here: contains_secret(&address.shown),
            };
            held.learn(new, How::Went, place.group(), now);
        }
        held.make_room(now);
        let sources: HashSet<&Source> = sources.iter().collect();
        for source in sources.into_iter().filter(|source| source.can_get_quiet()) {
            held.says_yes(*source, now);
        }
        self.unsaved.store(true, Ordering::Release);
    }

    pub(super) fn are_talks_read(&self) -> bool {
        self.held.lock().talks_read
    }

    pub(super) fn talks_are_read(&self) {
        let mut held = self.held.lock();
        held.talks_read = true;
        drop(held);
        self.unsaved.store(true, Ordering::Release);
    }

    pub(in crate::crew) fn is_unsaved(&self) -> bool {
        !self.stays && self.unsaved.load(Ordering::Acquire)
    }

    /// Saves what changed. What cannot be saved stays for the next try.
    pub(in crate::crew) fn save(&self) {
        self.catch_up();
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
                if row.value.how == How::Went {
                    *self.went_to.entry(site.clone()).or_default() += 1;
                }
                let its = self.by_site.entry(site).or_default();
                its.insert((row.value.since, row.keys.number));
            }
        }
        self.known.put(row);
    }

    /// Nothing that was learned is missing.
    fn knows_all(&self) -> bool {
        self.talks_read && !self.lacks_file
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

    fn leaves(&mut self, row: &Row<Entry>) {
        let Some(address) = row.value.address() else {
            return;
        };
        self.sites.remove(&address);
        let Some(site) = site_of(&address) else {
            return;
        };
        if row.value.how == How::Went {
            if let Some(times) = self.went_to.get_mut(&site) {
                *times -= 1;
                if *times == 0 {
                    self.went_to.remove(&site);
                }
            }
        }
        if let Some(its) = self.by_site.get_mut(&site) {
            its.remove(&(row.value.since, row.keys.number));
            if its.is_empty() {
                self.by_site.remove(&site);
            }
        }
    }

    /// The user wrote the address, or something went there, in `group` or outside
    /// of all groups. A group that is deleted teaches nothing any more.
    fn learn(&mut self, new: New, how: How, group: Option<&str>, at: u64) {
        if group.is_some_and(|group| !self.groups.contains(group)) {
            return;
        }
        let New {
            address,
            keys,
            stays_here,
        } = new;
        let is_number = is_number(&address);
        let text = Text {
            key: address.key,
            shown: address.shown,
        };
        let text = (how == How::Went || !is_number).then_some(text);
        let only_in = group.map(str::to_string).into_iter().collect();
        let mut row = Row {
            keys,
            value: Entry {
                kind: address.kind,
                text,
                how,
                at,
                since: at,
                only_in,
                stays_here,
            },
        };
        self.removed.take(&row.keys);
        if let Some(old) = self.take(&row.keys) {
            row = old.with(row);
        }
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
        if self.removed.row(source.id).is_some() {
            return false;
        }
        let mut yeses = self.yeses.iter();
        yeses.any(|yes| yes.source == source && yes.count >= YESES_TO_QUIET)
    }

    /// Chats that are new here were heard from their beginning, and go on from
    /// the one before them.
    fn follow_chats(&mut self, crew: &CrewState) {
        self.hand_on(crew);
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

    fn make_room(&mut self, now: u64) {
        if self.known.len() > MAX_KNOWN {
            self.drop_old_known(now);
        }
    }

    fn drop_old(&mut self, now: u64) {
        self.drop_old_known(now);
        self.drop_old_parties(now);
        self.drop_gone(now);
        self.drop_old_own(day(now));
        self.drop_old_removed(day(now));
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
            own: self.own.rows().cloned().collect(),
            own_missed: self.own_missed,
            yeses: self.yeses.clone(),
            removed: self.removed.rows().cloned().collect(),
            ..Saved::default()
        }
    }
}

/// The site that `address` makes known.
fn site_of(address: &Address) -> Option<String> {
    let host = match address.kind {
        AddressKind::Mail => address.key.rsplit_once('@')?.1,
        AddressKind::Site => address.key.as_str(),
        AddressKind::Phone | AddressKind::Account => return None,
    };
    Some(alike::site(host))
}

#[cfg(test)]
#[path = "known_tests.rs"]
mod tests;
