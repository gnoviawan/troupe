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
//! Work of an agent without a turn is heard in [`hears`]. What a person does on
//! the page with the notes goes through [`CrewStore::note_by_user`], which
//! keeps it out of the turns that run. A person who edits the file by hand
//! while a member works looks like the member.
//!
//! The changes are in `crew-remembered.json`, next to the crew record, because
//! the words of a note that is gone are only there. Those of a note that looks
//! like a secret are not saved. No words go into a log.
//!
//! Locks: the writer of the crew, then the one in here. The second is never
//! held while a watcher is told.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use troupe_protocol::ws::{CrewNoteBy, CrewNoteFrom, CrewRemembered, CrewRememberedKind};

use super::memory::fits;
use super::model::{CrewError, CrewState, MemberId};
use super::store::{now_ms, CrewStore};
use super::turns::AdmittedTurn;
use crate::acp::{atomic_file, events};
use crate::web::sink::AcpEvent;

mod lines;
use lines::{changes, digest, swapped, Change, Line};

/// The watch scope, next to `""` and `"requests"`.
pub const REMEMBERED_SCOPE: &str = "remembered";
const FILE_NAME: &str = "crew-remembered.json";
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

/// One change of one note.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Row {
    id: String,
    rev: u64,
    member_id: String,
    /// The member's `createdAt`: which hire of the id has the notes.
    hire: u64,
    from: CrewNoteFrom,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    before: Option<Line>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    after: Option<Line>,
    /// See [`Change::below`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    below: Option<String>,
    secret: bool,
    undone: bool,
}

impl Row {
    fn kind(&self) -> CrewRememberedKind {
        match (&self.before, &self.after) {
            (None, _) => CrewRememberedKind::Added,
            (Some(_), Some(_)) => CrewRememberedKind::Changed,
            (Some(_), None) => CrewRememberedKind::Removed,
        }
    }

    /// What is in the file as this left it, and what the next press puts there.
    fn swap(&self) -> (Option<&Line>, Option<&Line>) {
        let (before, after) = (self.before.as_ref(), self.after.as_ref());
        if self.undone {
            (before, after)
        } else {
            (after, before)
        }
    }

    fn bytes(&self) -> usize {
        let raw = |line: &Option<Line>| line.as_ref()?.raw.as_ref().map(String::len);
        raw(&self.before).unwrap_or(0) + raw(&self.after).unwrap_or(0)
    }

    fn view(&self) -> CrewRemembered {
        let said = |line: &Option<Line>| line.as_ref().filter(|_| !self.secret)?.said();
        let kind = self.kind();
        let removed = kind == CrewRememberedKind::Removed;
        let (_, to) = self.swap();
        CrewRemembered {
            id: self.id.clone(),
            rev: self.rev,
            member_id: self.member_id.clone(),
            kind,
            text: said(if removed { &self.before } else { &self.after }),
            before: said(&self.before).filter(|_| kind == CrewRememberedKind::Changed),
            secret: self.secret,
            from: self.from.clone(),
            undone: self.undone,
            can_undo: to.is_none_or(|to| to.raw.is_some()),
        }
    }

    /// The row as it is saved.
    fn on_disk(&self) -> Self {
        let mut row = self.clone();
        if row.secret {
            for line in row.before.iter_mut().chain(row.after.iter_mut()) {
                line.raw = None;
            }
            // The one that is not in the file can no longer be put there.
            let gone = if row.undone {
                &mut row.after
            } else {
                &mut row.before
            };
            if let Some(line) = gone {
                line.digest.clear();
            }
        }
        row
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Saved {
    version: u32,
    rev: u64,
    /// The oldest first.
    changes: Vec<Row>,
}

/// One chat a member works in now.
struct Work {
    number: u64,
    from: CrewNoteFrom,
    /// The agent goes on without a turn.
    alone: bool,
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
}

impl Watch {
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

fn plain(by: CrewNoteBy, at: u64) -> CrewNoteFrom {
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
            .map(Row::view)
            .collect()
    }
}

type Listener = Box<dyn Fn(&Value) + Send + Sync>;

/// The changes of the notes, and who works now.
pub struct Remembered {
    path: PathBuf,
    held: Mutex<Held>,
    listeners: Mutex<Vec<Listener>>,
}

impl Remembered {
    pub(super) fn open(data_dir: &Path) -> Self {
        let path = data_dir.join(FILE_NAME);
        let held = Held {
            saved: load(&path),
            ..Held::default()
        };
        Self {
            path,
            held: Mutex::new(held),
            listeners: Mutex::default(),
        }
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
        json!({ "changes": newest.map(Row::view).collect::<Vec<_>>() })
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
        if ids.is_empty() {
            return;
        }
        self.save();
        let delta = json!({ "changes": self.held.lock().views(ids) });
        for listener in self.listeners.lock().iter() {
            listener(&delta);
        }
    }

    fn save(&self) {
        let bytes = {
            let held = self.held.lock();
            serde_json::to_vec(&Saved {
                version: VERSION,
                rev: held.saved.rev,
                changes: held.saved.changes.iter().map(Row::on_disk).collect(),
            })
        };
        let written = bytes
            .map_err(std::io::Error::other)
            .and_then(|bytes| atomic_file::replace_private(&self.path, &bytes));
        if let Err(error) = written {
            log::warn!("[crew] what the members remembered was not saved: {error}");
        }
    }

    /// Drops the changes of members who are no longer on the crew. Call it with
    /// the writer of the crew locked.
    pub(super) fn follow(&self, crew: &CrewState) {
        let dropped = {
            let mut held = self.held.lock();
            let before = held.saved.changes.len();
            held.saved.changes.retain(|row| {
                let member = crew.member(&row.member_id);
                member.is_some_and(|member| member.created_at == row.hire)
            });
            held.saved.changes.len() != before
        };
        if dropped {
            self.save();
        }
    }
}

/// History only, so a file that cannot be used never keeps the crew from
/// opening.
fn load(path: &Path) -> Saved {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Saved::default(),
        Err(error) => {
            log::warn!("[crew] what the members remembered could not be read: {error}");
            return Saved::default();
        }
    };
    match serde_json::from_slice::<Saved>(&bytes) {
        Ok(saved) if saved.version == VERSION => saved,
        _ => {
            log::warn!("[crew] what the members remembered cannot be used; starting anew");
            Saved::default()
        }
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
}

impl Drop for Remembering {
    fn drop(&mut self) {
        if self.ended {
            return;
        }
        let mut held = self.store.remembered.held.lock();
        let Some(watch) = held.watched.get_mut(&self.hire) else {
            return;
        };
        if watch
            .works
            .get(&self.chat)
            .is_some_and(|work| work.number == self.number)
        {
            watch.works.remove(&self.chat);
            watch.lost = true;
        }
        if watch.works.is_empty() {
            held.watched.remove(&self.hire);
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
                ..store.from_chat(&chat)?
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

    fn from_chat(&self, chat: &str) -> Option<CrewNoteFrom> {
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
            ..running.or_else(|| self.from_chat(chat))?
        })
    }

    /// `None` when the agent goes on without a turn in a chat that runs one.
    fn begin_work(&self, hire: &Hire, chat: &str, from: CrewNoteFrom, alone: bool) -> Option<u64> {
        let _writer = self.writer.lock();
        let is_known = {
            let held = self.remembered.held.lock();
            let watch = held.watched.get(hire);
            watch.is_some_and(|watch| watch.works.contains_key(chat))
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
                alone,
            };
            watch.works.insert(chat.to_string(), work);
        });
        Some(number)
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
                if watch.works.is_empty() {
                    held.watched.remove(hire);
                }
            }
        });
    }

    /// Reads the notes, keeps what changed since the last reading, and lets
    /// `next` say who works from here on. Call it with the writer locked.
    fn look(&self, hire: &Hire, next: impl FnOnce(&mut Held)) {
        let notes = MemberId::parse(&hire.0)
            .ok()
            .and_then(|id| self.homes().notes(&id));
        let found = {
            let mut held = self.remembered.held.lock();
            let now = now_ms();
            let watch = held.watched.get_mut(hire).map(|watch| {
                let was = std::mem::replace(&mut watch.notes, notes.clone());
                let from = watch.told_by(now);
                watch.lost = false;
                (was, from)
            });
            let found = match (watch, &notes) {
                (Some((Some(was), from)), Some(now)) => held.add(hire, &from, changes(&was, now)),
                _ => Vec::new(),
            };
            next(&mut held);
            // It may just have begun.
            if let Some(watch) = held.watched.get_mut(hire) {
                watch.notes = notes;
            }
            found
        };
        if !found.is_empty() {
            log::info!(
                "[crew] {} notes of {} are not as they were",
                found.len(),
                hire.0
            );
        }
        self.remembered.publish(&found);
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
        let added = self.remembered.held.lock().add(&hire, &from, vec![change]);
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
        }
    }

    /// Takes the change `id` back, or puts it in place again. Refused with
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
            return Ok(row.view());
        }
        let member = MemberId::parse(&row.member_id)?;
        let hire = (row.member_id.clone(), row.hire);
        if self.hire_of(&member).as_ref() != Some(&hire) || !row.view().can_undo {
            return Err(CrewError::NoteChanged);
        }
        let (from, to) = row.swap();
        let raw = to.and_then(|to| to.raw.as_deref());
        let below = row.below.as_deref();
        self.rewrite_memory(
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
            held.saved.rev += 1;
            let rev = held.saved.rev;
            if let Some(row) = held.saved.changes.iter_mut().find(|row| row.id == id) {
                row.undone = undone;
                row.rev = rev;
            }
        }
        log::info!(
            "[crew] a change of the notes of {member} was {}",
            if undone {
                "taken back"
            } else {
                "put in place again"
            }
        );
        self.remembered.publish(&[id.to_string()]);
        self.announce();
        let views = self.remembered.held.lock().views(&[id.to_string()]);
        views.into_iter().next().ok_or(CrewError::NoteChanged)
    }
}

/// Follows an agent that goes on in `chat` without a turn. `last_turn` is the
/// newest turn of the chat.
pub(crate) fn hears(chat: &str, event: &AcpEvent, last_turn: impl FnOnce() -> Option<String>) {
    let working = match event.type_ {
        events::EVENT_AGENT_WORKING => event.payload["working"] == true,
        events::EVENT_SESSION_CLOSED => false,
        _ => return,
    };
    let Some(crew) = super::installed() else {
        return;
    };
    let Some(member) = crew.member_working_in(chat) else {
        return;
    };
    let hire = (member.id, member.created_at);
    if !working {
        crew.end_work(&hire, chat, |work| work.alone);
        return;
    }
    if let Some(from) = crew.from_chat(chat) {
        let turn_id = last_turn();
        crew.begin_work(&hire, chat, CrewNoteFrom { turn_id, ..from }, true);
    }
}

#[cfg(test)]
#[path = "remembered_tests.rs"]
mod tests;
