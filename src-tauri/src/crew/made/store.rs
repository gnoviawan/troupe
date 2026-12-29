//! The rows of the whole crew: what is held, what is saved, what a watcher gets.
//!
//! [`MadeFiles::commit`] is the one way to change a row. It compares what a
//! client would get before and after, so whatever a row depends on (its file, its
//! group, where its member's files are, a later row for the same file), the
//! watchers hear of it when it differs.
//!
//! Locks: the writer of the crew, when somebody has it already, then
//! [`MadeFiles::writer`], then what is held. Nobody looks at a file and no
//! watcher is told with the last one locked.

use std::collections::{HashMap, HashSet, VecDeque};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use parking_lot::Mutex;
use serde::Deserialize;
use serde_json::{json, Value};
use troupe_protocol::ws::{CrewMade, CrewMadeFile, CrewMadeLooked, CrewMadeState};

use super::at_work::{AtWork, Works};
use super::hand_out::Places;
use super::kept::AllKept;
use super::record::{Record, What};
use crate::acp::atomic_file;
use crate::crew::home::{let_go_stamp, CrewHomes, LET_GO_DIR};
use crate::crew::model::{CrewState, MemberId};
use crate::crew::private::Groups;
use crate::crew::remembered::Hire;

/// The watch scope, next to `""` and `"requests"`.
pub const MADE_SCOPE: &str = "made";
const FILE_NAME: &str = "crew-made.json";
const VERSION: u32 = 1;

/// The rows one member keeps, the newest ones.
const MAX_OF_MEMBER: usize = 200;
/// Of each member so many are kept and sent before those of anybody else.
const FIRST_OF_MEMBER: usize = 40;
/// The rows a watcher gets at first.
const MAX_SENT: usize = 300;
/// The bytes of saved rows. The oldest go first.
const MAX_SAVED: usize = 1024 * 1024;
/// The turns a watcher gets at first of which it is known that they were looked
/// at.
const MAX_LOOKED: usize = 100;

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Saved {
    version: u32,
    #[serde(default)]
    rev: u64,
    /// The oldest first.
    #[serde(default)]
    records: Vec<Record>,
    #[serde(default)]
    kept: AllKept,
    #[serde(default)]
    at_work: Vec<AtWork>,
}

#[derive(Default)]
pub(super) struct Held {
    rev: u64,
    pub records: Vec<Record>,
    /// What is left of the rows that went.
    kept: AllKept,
    looked: VecDeque<CrewMadeLooked>,
    /// Where the files are of each member that has a row, or had one.
    homes: HashMap<Hire, PathBuf>,
    groups: Groups,
    /// The turns that ran when the last host was killed.
    pub cut: Vec<AtWork>,
}

impl Held {
    /// Every row as clients get it.
    fn views(&self) -> Vec<CrewMadeFile> {
        let paths = self.records.iter().map(|record| {
            let home = self.homes.get(&record.hire())?;
            record.what.path(home)
        });
        let paths: Vec<Option<PathBuf>> = paths.collect();
        let rows = self.records.iter().zip(&paths).enumerate();
        rows.map(|(at, (record, path))| {
            let by = self.changed_by(at, &paths);
            record.view(path.as_deref(), &self.groups, by)
        })
        .collect()
    }

    /// The member whose later answer made what is there now instead of the file
    /// of the row `at`.
    fn changed_by(&self, at: usize, paths: &[Option<PathBuf>]) -> Option<String> {
        let file = self.records[at].file()?;
        if file.state != CrewMadeState::Changed {
            return None;
        }
        let later = self.records.iter().zip(paths).skip(at + 1);
        let mut later = later.filter(|(_, path)| **path == paths[at]);
        let made_it = later.find(|(later, _)| {
            let later = later.file();
            later.is_some_and(|later| later.made == file.now.mark)
        });
        made_it.map(|(later, _)| later.member_id.clone())
    }

    /// The rows that are not as they were in `before`, each with a new `rev`.
    fn news(&mut self, before: Vec<CrewMadeFile>) -> Vec<CrewMadeFile> {
        let before = before.into_iter().map(|row| (row.id.clone(), row));
        let before: HashMap<String, CrewMadeFile> = before.collect();
        let mut news = Vec::new();
        for (record, mut row) in self.views().into_iter().enumerate() {
            if before.get(&row.id) != Some(&row) {
                self.rev += 1;
                self.records[record].rev = self.rev;
                row.rev = self.rev;
                news.push(row);
            }
        }
        news
    }

    /// Which rows stay when not all can: the newest, and of each member some
    /// before those of anybody else.
    fn first_ones(&self, mut has_room: impl FnMut(&Record) -> bool) -> Vec<bool> {
        let mut is_kept = vec![false; self.records.len()];
        for is_first in [true, false] {
            let mut of_member: HashMap<Hire, usize> = HashMap::new();
            for (at, record) in self.records.iter().enumerate().rev() {
                let count = of_member.entry(record.hire()).or_default();
                *count += 1;
                if *count <= MAX_OF_MEMBER && (*count <= FIRST_OF_MEMBER) == is_first {
                    is_kept[at] = has_room(record);
                }
            }
        }
        is_kept
    }

    pub fn prune(&mut self) {
        let mut bytes = 0;
        let is_kept = self.first_ones(|record| {
            bytes += serde_json::to_vec(record).map_or(0, |row| row.len());
            bytes <= MAX_SAVED
        });
        let records = std::mem::take(&mut self.records);
        for (record, is_kept) in records.into_iter().zip(is_kept) {
            if is_kept {
                self.records.push(record);
            } else {
                self.kept.add(&record);
            }
        }
    }

    /// The files of `hire` are in `home`.
    pub fn is_at(&mut self, hire: Hire, home: PathBuf) {
        self.homes.insert(hire, home);
    }

    /// Whether a row that is `wanted` has the same as `what`, whose files are in
    /// `home`.
    pub fn has(&self, what: &What, home: &Path, wanted: impl Fn(&Record) -> bool) -> bool {
        let path = what.path(home);
        self.records.iter().any(|record| {
            let home = self.homes.get(&record.hire());
            let is_there = || home.and_then(|home| record.what.path(home)) == path;
            record.what.is_as(what) && wanted(record) && is_there()
        })
    }

    /// `record` was looked at again. What changed meanwhile was looked at later.
    pub fn put(&mut self, record: Record) {
        let is_it = |old: &&mut Record| old.id == record.id && old.rev == record.rev;
        if let Some(old) = self.records.iter_mut().find(is_it) {
            *old = record;
        }
    }

    /// Drops the rows of the groups that are gone, and answers their ids.
    fn drop_gone(&mut self, crew: &CrewState) -> Vec<String> {
        let (gone, stay): (Vec<Record>, Vec<Record>) = std::mem::take(&mut self.records)
            .into_iter()
            .partition(|record| is_gone(record, crew));
        self.records = stay;
        gone.iter().for_each(|record| self.kept.add(record));
        self.kept.follow(crew, &self.groups);
        gone.into_iter().map(|record| record.id).collect()
    }
}

/// Whether the group of `record` is on `crew` no more.
fn is_gone(record: &Record, crew: &CrewState) -> bool {
    let group = record.group.as_deref();
    group.is_some_and(|group| crew.group(group).is_none())
}

fn is_parked(home: &Path) -> bool {
    home.parent()
        .is_some_and(|holder| holder.ends_with(LET_GO_DIR))
}

/// Where the files of this hire are: in its home folder, or in the one that was
/// moved away when it was let go. Nothing is there when nobody knows.
pub(super) fn home_of(homes: &CrewHomes, crew: &CrewState, (member, hire): &Hire) -> PathBuf {
    let unknown = homes.parked_dir(&format!("{member}-{hire}"));
    let Ok(id) = MemberId::parse(member) else {
        return unknown;
    };
    let now = crew.member(member).map(|member| member.created_at);
    if now != Some(*hire) {
        // Its own let-go is the first one after it was hired.
        let names = homes.parked_names().unwrap_or_default().into_iter();
        let since = |name: &String| let_go_stamp(&id, name).filter(|at| at >= hire);
        let of_id = names.filter_map(|name| Some((since(&name)?, name)));
        let parked = of_id
            .min()
            .and_then(|(_, name)| homes.checked_parked(&name).ok());
        // Somebody else has the home folder by now, or it is still to be moved.
        if parked.is_some() || now.is_some() {
            return parked.unwrap_or(unknown);
        }
    }
    homes.removable_home(&id).unwrap_or(unknown)
}

/// Whether a turn was told to be looked at. It is told once.
pub(super) struct Looked {
    pub turn: CrewMadeLooked,
    is_told: Mutex<bool>,
}

impl Looked {
    pub fn new(turn: CrewMadeLooked) -> Self {
        Self {
            turn,
            is_told: Mutex::new(false),
        }
    }

    fn take(&self) -> Option<CrewMadeLooked> {
        let was_told = std::mem::replace(&mut *self.is_told.lock(), true);
        (!was_told).then(|| self.turn.clone())
    }
}

type Gate = Arc<Mutex<()>>;
type Gates = Mutex<HashMap<Hire, Gate>>;
type Listener = Box<dyn Fn(&CrewMade) + Send + Sync>;

/// What the members made with their answers, and who works now.
pub struct MadeFiles {
    path: PathBuf,
    /// The file is of a newer Troupe, or has no copy: nothing is saved.
    stays: bool,
    writer: Mutex<()>,
    held: Mutex<Held>,
    pub(super) works: Works,
    /// Whoever looks at the files of a member has its gate.
    gates: Gates,
    /// The same for those of its files that are not in its home folder: their
    /// disk can hang, and its other work gets its rows all the same.
    gates_elsewhere: Gates,
    pub(super) places: Places,
    listeners: Mutex<Vec<Listener>>,
}

impl MadeFiles {
    /// `is_whole` says that `crew` names every group there is.
    pub(in crate::crew) fn open(
        data_dir: &Path,
        crew: &CrewState,
        groups: Groups,
        homes: &CrewHomes,
        is_whole: bool,
    ) -> Self {
        let path = data_dir.join(FILE_NAME);
        let (saved, stays) = load(&path);
        let mut held = Held {
            rev: saved.rev,
            records: saved.records,
            kept: saved.kept,
            groups,
            cut: saved.at_work,
            ..Held::default()
        };
        if is_whole {
            held.drop_gone(crew);
        }
        let hires = held.records.iter().map(Record::hire);
        let hires: HashSet<Hire> = hires.chain(held.kept.hires()).collect();
        for hire in hires {
            let home = home_of(homes, crew, &hire);
            held.is_at(hire, home);
        }
        Self {
            path,
            stays,
            writer: Mutex::new(()),
            held: Mutex::new(held),
            works: Works::default(),
            gates: Gates::default(),
            gates_elsewhere: Gates::default(),
            places: Places::default(),
            listeners: Mutex::default(),
        }
    }

    /// Call `listener` with every delta of the scope. Rows cannot be changed
    /// meanwhile.
    pub fn on_change(&self, listener: impl Fn(&CrewMade) + Send + Sync + 'static) {
        self.listeners.lock().push(Box::new(listener));
    }

    /// The state of the scope: the newest rows, the oldest of them first.
    #[must_use]
    pub fn value(&self) -> Value {
        let held = self.held.lock();
        let mut count = 0;
        let is_sent = held.first_ones(|_| {
            count += 1;
            count <= MAX_SENT
        });
        let rows = held.views().into_iter().zip(is_sent);
        json!(CrewMade {
            files: rows
                .filter_map(|(row, is_sent)| is_sent.then_some(row))
                .collect(),
            looked: held.looked.iter().cloned().collect(),
            removed: Vec::new(),
        })
    }

    /// The gate of `hire`: while somebody has it, nobody else looks at its files.
    pub(super) fn gate(&self, hire: &Hire) -> Gate {
        Arc::clone(self.gates.lock().entry(hire.clone()).or_default())
    }

    pub(super) fn gate_elsewhere(&self, hire: &Hire) -> Gate {
        let mut gates = self.gates_elsewhere.lock();
        Arc::clone(gates.entry(hire.clone()).or_default())
    }

    /// The members with a row.
    pub(super) fn hires(&self) -> HashSet<Hire> {
        let held = self.held.lock();
        held.records.iter().map(Record::hire).collect()
    }

    /// The rows that are `wanted`, each with where the files of its member are.
    pub(super) fn rows(&self, wanted: impl Fn(&Record, &Path) -> bool) -> Vec<(Record, PathBuf)> {
        let held = self.held.lock();
        let rows = held.records.iter().filter_map(|record| {
            let home = held.homes.get(&record.hire())?;
            wanted(record, home).then(|| (record.clone(), home.clone()))
        });
        rows.collect()
    }

    /// See [`AllKept::since`].
    pub(super) fn kept_since(&self, path: &Path) -> Option<u64> {
        let held = self.held.lock();
        held.kept.since(path, &held.homes, &held.groups)
    }

    pub(super) fn groups(&self) -> Groups {
        self.held.lock().groups.clone()
    }

    pub(super) fn cut(&self) -> Vec<AtWork> {
        self.held.lock().cut.clone()
    }

    /// Changes the rows, saves them, and tells the watchers what is new, with
    /// `looked` when that was not told yet. `change` answers the ids of rows that
    /// went with their group.
    pub(super) fn commit(
        &self,
        looked: Option<&Looked>,
        change: impl FnOnce(&mut Held) -> Vec<String>,
    ) {
        let _writer = self.writer.lock();
        let mut delta = CrewMade::default();
        {
            let mut held = self.held.lock();
            let before = held.views();
            delta.removed = change(&mut held);
            delta.files = held.news(before);
        }
        self.save();
        self.tell(delta, looked);
    }

    /// Tells that `looked` is over, when nobody did.
    pub(super) fn say(&self, looked: &Looked) {
        if !*looked.is_told.lock() {
            let _writer = self.writer.lock();
            self.tell(CrewMade::default(), Some(looked));
        }
    }

    /// Call it with the writer locked.
    fn tell(&self, mut delta: CrewMade, looked: Option<&Looked>) {
        if let Some(looked) = looked.and_then(Looked::take) {
            let all = &mut self.held.lock().looked;
            all.push_back(looked.clone());
            if all.len() > MAX_LOOKED {
                all.pop_front();
            }
            delta.looked.push(looked);
        }
        if delta != CrewMade::default() {
            for listener in self.listeners.lock().iter() {
                listener(&delta);
            }
        }
    }

    /// Keeps who works now, for a host that finds it after this one was killed.
    pub(super) fn save_at_work(&self) {
        let _writer = self.writer.lock();
        self.save();
    }

    /// Call it with the writer locked.
    fn save(&self) {
        if self.stays {
            return;
        }
        let working = self.works.saved();
        let bytes = {
            let held = self.held.lock();
            let at_work: Vec<&AtWork> = held.cut.iter().chain(&working).collect();
            serde_json::to_vec(&json!({
                "version": VERSION,
                "rev": held.rev,
                "records": held.records,
                "kept": held.kept,
                "atWork": at_work,
            }))
        };
        let written = bytes
            .map_err(io::Error::other)
            .and_then(|bytes| atomic_file::replace_private(&self.path, &bytes));
        if let Err(error) = written {
            log::warn!(
                "[crew] what the members made was not saved: {}",
                error.kind()
            );
        }
    }

    /// Follows a change of the crew: a group that is gone, one that keeps to
    /// itself or no longer does, a member who was let go. Call it with the writer
    /// of the crew locked.
    pub(in crate::crew) fn follow(
        &self,
        crew: &CrewState,
        groups: Groups,
        names_everybody: bool,
        homes: &CrewHomes,
    ) {
        let is_here = |(member, hire): &Hire| {
            let member = crew.member(member);
            member.is_some_and(|member| member.created_at == *hire)
        };
        let moved: Vec<Hire> = {
            let mut held = self.held.lock();
            if held.homes.is_empty() {
                held.groups = groups;
                return;
            }
            let known = held.homes.iter();
            let moved = known.filter(|(hire, home)| is_here(hire) == is_parked(home));
            let moved: Vec<Hire> = moved.map(|(hire, _)| hire.clone()).collect();
            let has_gone = names_everybody
                && (held.kept.has_gone(crew) || held.records.iter().any(|one| is_gone(one, crew)));
            if moved.is_empty() && held.groups.are_of(crew) && !has_gone {
                return;
            }
            moved
        };
        let moved: Vec<(Hire, PathBuf)> = moved
            .into_iter()
            .map(|hire| (hire.clone(), home_of(homes, crew, &hire)))
            .collect();
        self.commit(None, |held| {
            held.groups = groups;
            held.homes.extend(moved);
            if names_everybody {
                held.drop_gone(crew)
            } else {
                Vec::new()
            }
        });
    }
}

/// What is saved, and whether the file has to stay as it is. One that cannot be
/// used never keeps the crew from opening.
fn load(path: &Path) -> (Saved, bool) {
    #[derive(Deserialize)]
    struct Of {
        version: u32,
    }

    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Default::default(),
        Err(error) => {
            let why = error.kind();
            log::warn!("[crew] what the members made could not be read: {why}");
            return (Saved::default(), true);
        }
    };
    if let Ok(mut saved) = serde_json::from_slice::<Saved>(&bytes) {
        if saved.version == VERSION {
            // A name of a member leads to its folder.
            let is_member = |record: &Record| MemberId::parse(&record.member_id).is_ok();
            saved.records.retain(is_member);
            saved.kept.retain_members();
            return (saved, false);
        }
    }
    if serde_json::from_slice::<Of>(&bytes).is_ok_and(|of| of.version > VERSION) {
        log::warn!("[crew] what the members made is of a newer Troupe; nothing is saved");
        return (Saved::default(), true);
    }
    let copy = atomic_file::backup_corrupt(path, &bytes);
    match &copy {
        Ok(_) => log::warn!(
            "[crew] what the members made cannot be used; it was copied aside and starts anew"
        ),
        Err(error) => log::warn!(
            "[crew] what the members made cannot be used or copied aside, so nothing is saved: {}",
            error.kind()
        ),
    }
    (Saved::default(), copy.is_err())
}

#[cfg(test)]
#[path = "store_tests.rs"]
mod tests;
