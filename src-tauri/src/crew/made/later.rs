//! How a row fares later: its files are looked at again when somebody begins to
//! watch, at the end of each turn of the member, and when one is asked for.

use std::fs;
use std::io;
use std::ops::Range;
use std::path::Path;
use std::sync::Arc;

use troupe_protocol::ws::CrewMadeState;

use super::aside;
use super::one::{MAX_READ, MAX_READ_OF_MANY};
use super::record::{Many, Record, What};
use super::Stamped;
use crate::crew::remembered::Hire;
use crate::crew::CrewStore;

/// `record` as it is now, when that is something new. Of a row for many files
/// only `items` are looked at. A file that is gone can be one of `moved`.
pub(super) fn again(
    record: &Record,
    home: &Path,
    items: Range<usize>,
    moved: &[&Stamped],
) -> Option<Record> {
    let mut next = record.clone();
    match &mut next.what {
        What::File { file, was, .. } => {
            let before = file.name();
            file.look(home, MAX_READ);
            let is_gone = file.state == CrewMadeState::Gone;
            if is_gone && moved.iter().any(|to| file.follow(home, to, MAX_READ)) {
                let first = was.take().unwrap_or(before);
                *was = Some(first).filter(|first| *first != file.name());
            }
        }
        What::Folder { below, state, many } => {
            *state = state_of_folder(home, below);
            many.look(home, items);
        }
        What::List { many } => many.look(home, items),
    }
    (next != *record).then_some(next)
}

impl Many {
    fn look(&mut self, home: &Path, items: Range<usize>) {
        let files = self.files.get_mut(items).unwrap_or_default();
        for file in files {
            file.look(home, MAX_READ_OF_MANY);
        }
    }
}

fn state_of_folder(home: &Path, below: &str) -> CrewMadeState {
    match fs::symlink_metadata(home.join(below)) {
        Ok(folder) if folder.is_dir() => CrewMadeState::Here,
        Ok(_) => CrewMadeState::Gone,
        Err(error) if error.kind() == io::ErrorKind::NotFound && home.is_dir() => {
            CrewMadeState::Gone
        }
        Err(_) => CrewMadeState::Away,
    }
}

impl CrewStore {
    /// Somebody begins to watch, so every file is looked at. Whatever is not as
    /// it was comes as a delta. One disk that hangs keeps the others from
    /// nothing, because each member's files have a thread of their own.
    pub(crate) fn look_at_made(self: &Arc<Self>) {
        for hire in self.made.hires() {
            let store = Arc::clone(self);
            aside(move || store.look_at_made_by(&hire));
        }
    }

    pub(super) fn look_at_made_by(&self, hire: &Hire) {
        let gate = self.made.gate(hire);
        // Whoever has it looks at the same files.
        if let Some(_gate) = gate.try_lock() {
            let is_its = |record: &Record| record.hire() == *hire && !record.is_elsewhere();
            self.look_again(is_its, &[]);
        }
        self.look_elsewhere(hire, &[]);
    }

    /// Looks at the files of `hire` that are not in its home folder. Call it
    /// without the gate of `hire`, because it can hang.
    pub(super) fn look_elsewhere(&self, hire: &Hire, moved: &[&Stamped]) {
        let gate = self.made.gate_elsewhere(hire);
        // One look that hangs is enough.
        let Some(_gate) = gate.try_lock() else {
            return;
        };
        let is_its = |record: &Record| record.hire() == *hire && record.is_elsewhere();
        self.look_again(is_its, moved);
    }

    pub(super) fn look_again(&self, is_wanted: impl Fn(&Record) -> bool, moved: &[&Stamped]) {
        let rows = self.made.rows(|record, _| is_wanted(record));
        let rows = rows.iter();
        let news = rows.filter_map(|(record, home)| again(record, home, 0..0, moved));
        let news: Vec<Record> = news.collect();
        if !news.is_empty() {
            self.made.commit(None, |held| {
                news.into_iter().for_each(|record| held.put(record));
                Vec::new()
            });
        }
    }
}
