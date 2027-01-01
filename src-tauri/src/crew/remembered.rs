//! What the members wrote into their notes, where they learned it, and the way
//! back.
//!
//! The host does not ask an agent. It reads MEMORY.md before and after a
//! member works and compares ([`lines`]). [`Watch::told_by`] is the one place
//! that says whose a difference is: that of the only chat the member worked in
//! between two readings. Every begin and every end of work reads the file, so
//! two turns that overlap share only the time they both ran. What is found
//! after such a time belongs to neither, and only its date is told. So does
//! what comes after a turn that nobody saw end.
//!
//! A turn begins in [`CrewStore::remembers`] and ends with the answered guard.
//! Work of an agent without a turn is heard in [`hears`]. Its end can be told
//! before its begin, so it counts only while its chat says something (see
//! [`SILENT_FOR`]). What a person does on
//! the page with the notes goes through [`CrewStore::note_by_user`], which
//! keeps it out of the turns that run. A person who edits the file by hand
//! while a member works looks like the member.
//!
//! The changes are in `crew-remembered.json`, next to the crew record, because
//! the words of a note that is gone are only there. Those of a note that looks
//! like a secret are not saved, and those a person took out go after
//! [`row::WAY_BACK_MS`]. No words go into a log.
//!
//! What was learned in a group that keeps to itself is told only there: see
//! [`learned`], and [`at_work`] for a host that is killed.
//!
//! Locks: the writer of the crew, then the one in here. The second is never
//! held while a watcher is told. A reading holds the writer, also in [`hears`]:
//! what a person writes between the reading and the comparison would look like
//! the member's, the home of a member who leaves moves away meanwhile, and a
//! watcher would get two deltas in the wrong order.

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::Duration;

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::time::Instant;
use troupe_protocol::ws::{CrewNoteBy, CrewNoteFrom, CrewRemembered};

use super::memory::{fits, Rewritten};
use super::model::{CrewError, CrewState, MemberId};
use super::private::Groups;
use super::store::{now_ms, CrewStore};
use super::turns::AdmittedTurn;
use crate::acp::events;
use crate::acp::session::UNPROMPTED_STALE;
use crate::web::sink::AcpEvent;

mod at_work;
mod change;
mod facts;
mod file;
mod learned;
mod lines;
mod row;
mod tidying;
use at_work::AtWork;
pub use change::NoteDone;
use file::{load, Found};
use learned::{group_of, Learned};
use lines::{changes, digest, swapped, Change, Line};
use row::Row;
pub(super) use row::WAY_BACK_MS;

/// The watch scope, next to `""` and `"requests"`.
pub const REMEMBERED_SCOPE: &str = "remembered";
const FILE_NAME: &str = "crew-remembered.json";
/// A Troupe that raises it has to read the files of the versions before it. One
/// it cannot read counts as lost, and then every note is kept to the groups of
/// [`super::private::can_be_of`].
const VERSION: u32 = 1;

/// The changes one member keeps, the newest ones.
const MAX_OF_MEMBER: usize = 500;
/// The changes a watcher gets at first, the newest ones.
const MAX_SENT: usize = 300;
/// The changes one reading finds at most. An agent that writes its notes anew
/// changes every line.
const MAX_AT_ONCE: usize = 100;
/// The bytes of saved lines. The oldest changes go first.
const MAX_SAVED: usize = 2 * 1024 * 1024;

/// Work without a turn ends when its agent said nothing for
/// [`UNPROMPTED_STALE`], and that is told. A chat that is silent for longer
/// than that and a bit does not work, whatever was told of it.
pub(super) const SILENT_FOR: Duration = Duration::from_secs(UNPROMPTED_STALE.as_secs() + 60);

#[derive(Debug, Default, Serialize, Deserialize)]
struct Saved {
    version: u32,
    rev: u64,
    /// The oldest first.
    changes: Vec<Row>,
    /// `None` in a file of an older Troupe, which drops it.
    #[serde(default)]
    learned: Option<Vec<Learned>>,
    #[serde(default)]
    groups: Groups,
    #[serde(default)]
    at_work: Vec<AtWork>,
    /// Those who did not come to the end of it: see [`tidying`].
    #[serde(default)]
    tidying: BTreeSet<Hire>,
}

/// One chat a member works in now.
struct Work {
    number: u64,
    from: CrewNoteFrom,
    /// The agent goes on without a turn: when its chat was last heard from.
    alone: Option<Instant>,
}

impl Work {
    fn is_silent(&self) -> bool {
        self.alone.is_some_and(|heard| heard.elapsed() > SILENT_FOR)
    }
}

/// A member at work, and its notes when they were last read.
#[derive(Default)]
struct Watch {
    /// `None` when they could not be read.
    notes: Option<String>,
    /// By chat.
    works: HashMap<String, Work>,
    /// Work went away since, and nobody saw it end.
    lost: bool,
    /// The groups that work was in.
    lost_in: Vec<String>,
}

impl Watch {
    /// Work without a turn that nobody heard of for so long is over.
    fn forget_silent(&mut self) {
        let silent = self.works.values().filter(|work| work.is_silent());
        let silent: Vec<_> = silent.map(|work| group_of(&work.from)).collect();
        self.works.retain(|_, work| !work.is_silent());
        self.lost |= !silent.is_empty();
        self.lost_in.extend(silent.into_iter().flatten());
    }

    /// Whose the changes are that this reading finds.
    fn told_by(&self, now: u64) -> CrewNoteFrom {
        let mut works = self.works.values();
        match (works.next(), works.next()) {
            (Some(only), None) if !self.lost => CrewNoteFrom {
                at: now,
                ..only.from.clone()
            },
            _ => plain(CrewNoteBy::Unclear, now),
        }
    }
}

pub(super) fn plain(by: CrewNoteBy, at: u64) -> CrewNoteFrom {
    CrewNoteFrom {
        by,
        at,
        chat_id: None,
        turn_id: None,
        goes_on_with: None,
        place: None,
    }
}

/// A member by its id, and which hire of it: its `createdAt`.
pub(super) type Hire = (String, u64);

#[derive(Default)]
struct Held {
    saved: Saved,
    watched: HashMap<Hire, Watch>,
    works: u64,
}

impl Held {
    fn add(
        &mut self,
        (member, hire): &Hire,
        from: &CrewNoteFrom,
        found: Vec<Change>,
    ) -> Vec<String> {
        let mut ids = Vec::new();
        if found.len() > MAX_AT_ONCE {
            log::info!(
                "[crew] {member} changed {} notes at once; {MAX_AT_ONCE} are kept",
                found.len()
            );
        }
        for change in found.into_iter().take(MAX_AT_ONCE) {
            let of = [&change.before, &change.after];
            let secret = of.into_iter().flatten().any(Line::is_secret);
            self.saved.rev += 1;
            let id = uuid::Uuid::new_v4().to_string();
            self.saved.changes.push(Row {
                id: id.clone(),
                rev: self.saved.rev,
                member_id: member.clone(),
                hire: *hire,
                from: from.clone(),
                before: change.before,
                after: change.after,
                below: change.below,
                secret,
                undone: false,
                taken_out_at: None,
            });
            ids.push(id);
        }
        self.prune();
        ids
    }

    fn prune(&mut self) {
        let mut of_member: HashMap<Hire, usize> = HashMap::new();
        let mut bytes = 0;
        let mut kept = Vec::new();
        for row in std::mem::take(&mut self.saved.changes).into_iter().rev() {
            let count = of_member
                .entry((row.member_id.clone(), row.hire))
                .or_default();
            *count += 1;
            bytes += row.bytes();
            if *count <= MAX_OF_MEMBER && bytes <= MAX_SAVED {
                kept.push(row);
            }
        }
        kept.reverse();
        self.saved.changes = kept;
    }

    fn views(&self, ids: &[String]) -> Vec<CrewRemembered> {
        let rows = self.saved.changes.iter();
        rows.filter(|row| ids.contains(&row.id))
            .map(|row| self.view(row))
            .collect()
    }
}

type Listener = Box<dyn Fn(&Value) + Send + Sync>;

/// The changes of the notes, and who works now.
pub struct Remembered {
    path: PathBuf,
    /// See [`Found::stays`].
    stays: bool,
    /// The file does not have all of what is held.
    unsaved: AtomicBool,
    held: Mutex<Held>,
    listeners: Mutex<Vec<Listener>>,
}

impl Remembered {
    pub(super) fn open(data_dir: &Path, crew: &CrewState, is_read_only: bool) -> Self {
        let path = data_dir.join(FILE_NAME);
        let Found {
            mut saved,
            is_lost,
            stays,
        } = load(&path);
        if is_lost {
            saved.at_work = AtWork::of_everybody(crew);
        }
        if saved.learned.is_none() {
            saved.learned = Some(Learned::from_changes(&saved.changes));
        }
        saved.groups.follow(crew);
        let held = Held {
            saved,
            ..Held::default()
        };
        let remembered = Self {
            path,
            // Such a crew does not say which groups there are.
            stays: stays || (is_lost && is_read_only),
            unsaved: AtomicBool::new(false),
            held: Mutex::new(held),
            listeners: Mutex::default(),
        };
        if is_lost {
            // Else the next start would not know that something was lost.
            remembered.save();
        }
        remembered
    }

    /// Call `listener` with every delta of the scope. The writer of the crew
    /// stays locked meanwhile, so a listener must not change that store.
    pub fn on_change(&self, listener: impl Fn(&Value) + Send + Sync + 'static) {
        self.listeners.lock().push(Box::new(listener));
    }

    /// The state of the scope: the newest changes, the oldest of them first.
    #[must_use]
    pub fn value(&self) -> Value {
        let held = self.held.lock();
        let rows = &held.saved.changes;
        let newest = rows.iter().skip(rows.len().saturating_sub(MAX_SENT));
        json!({ "changes": newest.map(|row| held.view(row)).collect::<Vec<_>>() })
    }

    /// Where the lines of `text`, the notes of this hire, were learned. In the
    /// order of the lines a page shows; `None` for one the host did not see
    /// written as it is now.
    pub(super) fn origins(&self, (member, hire): &Hire, raw: &[&str]) -> Vec<Option<CrewNoteFrom>> {
        let held = self.held.lock();
        let mut by_line: HashMap<&str, &CrewNoteFrom> = HashMap::new();
        for row in &held.saved.changes {
            if row.member_id != *member || row.hire != *hire || row.undone {
                continue;
            }
            if let Some(after) = &row.after {
                by_line.insert(&after.digest, &row.from);
            }
        }
        let origin = |line: &&str| by_line.get(digest(line).as_str()).copied().cloned();
        raw.iter().map(origin).collect()
    }

    /// Saves what is held and tells the watchers of `ids`. Call it with the
    /// writer of the crew locked.
    fn publish(&self, ids: &[String]) {
        if !ids.is_empty() {
            self.save();
            self.tell(ids);
        }
    }

    fn tell(&self, ids: &[String]) {
        let delta = json!({ "changes": self.held.lock().views(ids) });
        for listener in self.listeners.lock().iter() {
            listener(&delta);
        }
    }

    /// Something was heard from `chat`. This runs for every word an agent says,
    /// so it never waits: to miss one says nothing about a silence of minutes.
    fn heard(&self, chat: &str) {
        let Some(mut held) = self.held.try_lock() else {
            return;
        };
        for watch in held.watched.values_mut() {
            let work = watch.works.get_mut(chat);
            if let Some(heard) = work.and_then(|work| work.alone.as_mut()) {
                *heard = Instant::now();
            }
        }
    }

    /// The hires whose agent goes on without a turn in `chat`.
    fn alone_in(&self, chat: &str) -> Vec<Hire> {
        let held = self.held.lock();
        let watched = held.watched.iter().filter(|(_, watch)| {
            let work = watch.works.get(chat);
            work.is_some_and(|work| work.alone.is_some())
        });
        watched.map(|(hire, _)| hire.clone()).collect()
    }

    /// Whether words are here that go by now.
    pub(super) fn has_past(&self, now: u64) -> bool {
        let held = self.held.lock();
        held.saved.changes.iter().any(|row| row.is_past(now))
    }

    /// Drops the changes of members who are no longer on the crew, and what
    /// they still worked on, and tells the watchers of the notes that count in
    /// other places since a group keeps to itself, or no longer does. Call it
    /// with the writer of the crew locked.
    pub(super) fn follow(&self, crew: &CrewState) {
        let (is_new, anew) = {
            let is_there = |member: &str, hire: u64| {
                let member = crew.member(member);
                member.is_some_and(|member| member.created_at == hire)
            };
            let mut held = self.held.lock();
            held.watched
                .retain(|(member, hire), _| is_there(member, *hire));
            let before = held.saved.changes.len();
            held.saved
                .changes
                .retain(|row| is_there(&row.member_id, row.hire));
            if let Some(learned) = &mut held.saved.learned {
                learned.retain(|learned| is_there(&learned.member_id, learned.hire));
            }
            held.saved
                .at_work
                .retain(|work| is_there(&work.member_id, work.hire));
            let tidying = &mut held.saved.tidying;
            tidying.retain(|(member, hire)| is_there(member, *hire));
            let dropped = held.saved.changes.len() != before;
            let anew = held.follow_groups(crew);
            (dropped || anew.is_some(), anew.unwrap_or_default())
        };
        if is_new && anew.is_empty() {
            self.save();
        }
        self.publish(&anew);
    }
}

/// A member works in a chat until this ends. Dropped without that, what was
/// written meanwhile belongs to no chat.
pub(crate) struct Remembering {
    store: Arc<CrewStore>,
    hire: Hire,
    chat: String,
    number: u64,
    ended: bool,
}

impl Remembering {
    /// The turn is over, however it ended.
    pub(crate) async fn end(mut self) {
        self.ended = true;
        let ended = tokio::task::spawn_blocking(move || {
            let this = &self;
            let is_it = |work: &Work| work.number == this.number;
            this.store.end_work(&this.hire, &this.chat, is_it);
        });
        if ended.await.is_err() {
            log::warn!("[crew] the notes were not read after a turn");
        }
    }

    /// The agent never got the turn, so nothing that is written meanwhile can
    /// be of it: whoever else works is not in doubt.
    pub(crate) fn never_began(mut self) {
        self.ended = true;
        self.leave(false);
    }

    /// The chat no longer works, and the notes are not read. `lost` when it may
    /// have written something.
    fn leave(&self, lost: bool) {
        let mut held = self.store.remembered.held.lock();
        let Some(watch) = held.watched.get_mut(&self.hire) else {
            return;
        };
        let is_it = |work: &Work| work.number == self.number;
        if watch.works.get(&self.chat).is_some_and(is_it) {
            let work = watch.works.remove(&self.chat);
            watch.lost |= lost;
            let group = work.filter(|_| lost).and_then(|work| group_of(&work.from));
            watch.lost_in.extend(group);
        }
        // What was written in a group may be its own, so the next reading still
        // has to find it.
        if watch.works.is_empty() && watch.lost_in.is_empty() {
            held.watched.remove(&self.hire);
        }
        held.keep_at_work(&self.hire);
    }
}

impl Drop for Remembering {
    fn drop(&mut self) {
        if !self.ended {
            self.leave(true);
        }
    }
}

impl CrewStore {
    /// The turn `turn` of the chat of `admitted` is about to begin. It goes on
    /// with the work of `goes_on_with`, when that is another turn.
    pub(crate) async fn remembers(
        self: &Arc<Self>,
        admitted: AdmittedTurn,
        turn: Option<String>,
        goes_on_with: Option<String>,
    ) -> Option<Remembering> {
        let store = Arc::clone(self);
        let begun = tokio::task::spawn_blocking(move || {
            let AdmittedTurn { chat, member, hire } = admitted;
            let from = CrewNoteFrom {
                turn_id: turn,
                goes_on_with,
                ..store.origin_in(&chat)?
            };
            let hire = (member.to_string(), hire);
            let number = store.begin_work(&hire, &chat, from, false)?;
            Some(Remembering {
                store,
                hire,
                chat,
                number,
                ended: false,
            })
        });
        begun.await.unwrap_or_else(|_| {
            log::warn!("[crew] the notes were not read before a turn");
            None
        })
    }

    /// What a member writes in `chat` comes from there. `None` for a chat of no
    /// member.
    pub(super) fn origin_in(&self, chat: &str) -> Option<CrewNoteFrom> {
        Some(CrewNoteFrom {
            chat_id: Some(chat.to_string()),
            place: Some(self.place_of(chat)?),
            ..plain(CrewNoteBy::Member, 0)
        })
    }

    /// Where what a member does in `chat` belongs now: the turn it works on,
    /// or only the chat when no turn runs. `None` for a chat of no member.
    pub(crate) fn works_from(&self, chat: &str) -> Option<CrewNoteFrom> {
        let running = {
            let held = self.remembered.held.lock();
            let mut watched = held.watched.values();
            watched.find_map(|watch| Some(watch.works.get(chat)?.from.clone()))
        };
        Some(CrewNoteFrom {
            at: now_ms(),
            ..running.or_else(|| self.origin_in(chat))?
        })
    }

    /// `None` when the agent goes on without a turn in a chat that runs one, and
    /// when the member left meanwhile: its home is not there to be read.
    fn begin_work(&self, hire: &Hire, chat: &str, from: CrewNoteFrom, alone: bool) -> Option<u64> {
        let _writer = self.writer.lock();
        let member = MemberId::parse(&hire.0).ok()?;
        if self.hire_of(&member).as_ref() != Some(hire) {
            return None;
        }
        let is_known = {
            let held = self.remembered.held.lock();
            let work = held
                .watched
                .get(hire)
                .and_then(|watch| watch.works.get(chat));
            work.is_some_and(|work| !work.is_silent())
        };
        if alone && is_known {
            return None;
        }
        let mut number = 0;
        self.look(hire, |held| {
            held.works += 1;
            number = held.works;
            let watch = held.watched.entry(hire.clone()).or_default();
            let work = Work {
                number,
                from,
                alone: alone.then(Instant::now),
            };
            watch.works.insert(chat.to_string(), work);
        });
        Some(number)
    }

    /// The agent of `chat` no longer goes on without a turn. It is found by the
    /// chat: who works there may have another one by now.
    fn end_alone(&self, chat: &str) {
        for hire in self.remembered.alone_in(chat) {
            self.end_work(&hire, chat, |work| work.alone.is_some());
        }
    }

    fn end_work(&self, hire: &Hire, chat: &str, is_it: impl Fn(&Work) -> bool) {
        let _writer = self.writer.lock();
        let is_there = {
            let held = self.remembered.held.lock();
            let work = held
                .watched
                .get(hire)
                .and_then(|watch| watch.works.get(chat));
            work.is_some_and(&is_it)
        };
        if !is_there {
            return;
        }
        self.look(hire, |held| {
            if let Some(watch) = held.watched.get_mut(hire) {
                watch.works.remove(chat);
            }
        });
    }

    /// Reads the notes, keeps what changed since the last reading, and lets
    /// `next` say who works from here on. Call it with the writer locked.
    fn look(&self, hire: &Hire, next: impl FnOnce(&mut Held)) {
        let notes = MemberId::parse(&hire.0)
            .ok()
            .and_then(|id| self.homes().notes(&id));
        let (found, is_new) = {
            let mut held = self.remembered.held.lock();
            let now = now_ms();
            let learned = notes.as_deref().map(|notes| held.learned(hire, notes));
            let watch = held.watched.get_mut(hire).map(|watch| {
                watch.forget_silent();
                let was = std::mem::replace(&mut watch.notes, notes.clone());
                let from = watch.told_by(now);
                watch.lost = false;
                watch.lost_in.clear();
                (was, from)
            });
            let found = match (watch, &notes) {
                (Some((Some(was), from)), Some(now)) => held.add(hire, &from, changes(&was, now)),
                _ => Vec::new(),
            };
            let learned = learned.zip(notes.as_deref());
            let mut is_new =
                learned.is_some_and(|(known, notes)| held.keep_learned(hire, notes, known));
            let was_read = notes.is_some();
            next(&mut held);
            // It may just have begun, or nobody works any more.
            if let Some(watch) = held.watched.get_mut(hire) {
                watch.notes = notes;
            }
            let watch = held.watched.get(hire);
            if watch.is_some_and(|watch| watch.works.is_empty()) {
                held.watched.remove(hire);
            }
            // What was not read now is still to be found.
            if was_read {
                is_new |= held.keep_at_work(hire);
            }
            (found, is_new)
        };
        if is_new && found.is_empty() {
            self.remembered.save();
        }
        if !found.is_empty() {
            log::info!(
                "[crew] {} notes of {} are not as they were",
                found.len(),
                hire.0
            );
        }
        self.remembered.publish(&found);
    }

    /// Drops the notes that a person took out a day before `now`, with all that
    /// was told of them. No watcher is told: there is nothing to show instead.
    pub(super) fn drop_past(&self, now: u64) {
        let _writer = self.writer.lock();
        if self.writable().is_err() || !self.remembered.has_past(now) {
            return;
        }
        let mut held = self.remembered.held.lock();
        row::drop_past(&mut held.saved.changes, now);
        drop(held);
        self.remembered.save();
    }

    /// The hire of `member` that is on the crew.
    pub(super) fn hire_of(&self, member: &MemberId) -> Option<Hire> {
        let state = self.state();
        let hired_at = state.member(member.as_str())?.created_at;
        Some((member.to_string(), hired_at))
    }

    /// A person made `was` into `now`. Answers the change, when it is one.
    /// Call it with the writer locked.
    pub(super) fn note_by_user(&self, member: &MemberId, was: &str, now: &str) -> Option<String> {
        let hire = self.hire_of(member)?;
        let change = changes(was, now).into_iter().next()?;
        self.keep_out(
            &hire,
            change.before.as_ref(),
            change.after.as_ref(),
            change.below.as_deref(),
        );
        let from = plain(CrewNoteBy::User, now_ms());
        let added = {
            let mut held = self.remembered.held.lock();
            let added = held.add(&hire, &from, vec![change]);
            held.reads(&hire, now);
            added
        };
        self.remembered.publish(&added);
        added.into_iter().next()
    }

    /// The host wrote `to` where `from` was, so no turn did.
    fn keep_out(&self, hire: &Hire, from: Option<&Line>, to: Option<&Line>, below: Option<&str>) {
        let mut held = self.remembered.held.lock();
        let Some(notes) = held
            .watched
            .get_mut(hire)
            .and_then(|watch| watch.notes.as_mut())
        else {
            return;
        };
        let to = to.and_then(|to| to.raw.as_deref());
        if let Some(next) = swapped(notes, from, to, below) {
            *notes = next;
            held.keep_at_work(hire);
        }
    }

    /// Takes the change `id` back, with the later ones that the member made of
    /// the same note, or puts it in place again. Refused with
    /// [`CrewError::NoteChanged`], changing nothing, when the note is not as
    /// that change left it.
    pub fn set_remembered(&self, id: &str, undone: bool) -> Result<CrewRemembered, CrewError> {
        let _writer = self.writer.lock();
        self.writable()?;
        let row = {
            let held = self.remembered.held.lock();
            held.saved.changes.iter().find(|row| row.id == id).cloned()
        };
        let row = row.ok_or(CrewError::NoteChanged)?;
        if row.undone == undone {
            return Ok(self.remembered.held.lock().view(&row));
        }
        let member = MemberId::parse(&row.member_id)?;
        let hire = (row.member_id.clone(), row.hire);
        if self.hire_of(&member).as_ref() != Some(&hire) || !row.view().can_undo {
            return Err(CrewError::NoteChanged);
        }
        let rows = if undone {
            self.with_later(&member, &hire, row)
        } else {
            vec![row]
        };
        let (Some(row), Some(last)) = (rows.first(), rows.last()) else {
            return Err(CrewError::NoteChanged);
        };
        // What the last of them left makes room for what was before the first.
        let ((from, _), (_, to)) = (last.swap(), row.swap());
        let ids: Vec<String> = rows.iter().map(|row| row.id.clone()).collect();
        let raw = to.and_then(|to| to.raw.as_deref());
        let below = last.below.as_deref();
        let Rewritten { text, .. } = self.rewrite_memory(
            &member,
            || {},
            |text| {
                let next = swapped(text, from, raw, below).ok_or(CrewError::NoteChanged)?;
                fits(&next).map(|()| next)
            },
        )?;
        self.keep_out(&hire, from, to, below);
        {
            let mut held = self.remembered.held.lock();
            let saved = &mut held.saved;
            let changes = saved.changes.iter_mut();
            for row in changes.filter(|row| ids.contains(&row.id)) {
                saved.rev += 1;
                row.undone = undone;
                row.rev = saved.rev;
                row.taken_out_at = to.is_none().then(now_ms);
            }
            held.reads(&hire, &text);
        }
        log::info!(
            "[crew] a change of the notes of {member} was {}",
            if undone {
                "taken back"
            } else {
                "put in place again"
            }
        );
        self.remembered.publish(&ids);
        self.announce();
        let views = self.remembered.held.lock().views(&[id.to_string()]);
        views.into_iter().next().ok_or(CrewError::NoteChanged)
    }
}

/// Follows an agent that goes on in `chat` without a turn. `last_turn` is the
/// newest turn of the chat.
pub(crate) fn hears(chat: &str, event: &AcpEvent, last_turn: impl FnOnce() -> Option<String>) {
    let Some(crew) = super::installed() else {
        return;
    };
    crew.remembered.heard(chat);
    let working = match event.type_ {
        events::EVENT_AGENT_WORKING => event.payload["working"] == true,
        events::EVENT_SESSION_CLOSED => false,
        _ => return,
    };
    if !working {
        crew.end_alone(chat);
        return;
    }
    let Some(member) = crew.member_working_in(chat) else {
        return;
    };
    let hire = (member.id, member.created_at);
    if let Some(from) = crew.origin_in(chat) {
        let turn_id = last_turn();
        crew.begin_work(&hire, chat, CrewNoteFrom { turn_id, ..from }, true);
    }
}

#[cfg(test)]
#[path = "remembered_tests.rs"]
mod tests;
