//! What a turn made, for the person's phone: the messenger sends the files
//! (`crate::crew::messenger::files_out`), and both it and a push name them when
//! the answer has no words. It is the list that stands under the answer in
//! Troupe, so all of them say the same.
//!
//! Nothing here reads a disk but [`CrewStore::bring_made`]. What was made for a
//! group that keeps to itself is not there at all.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use troupe_protocol::ws::CrewMadeState;

use super::at_work::is_of;
use super::hand_out::{hand_out, Handed, Wanted};
use super::one::{name, One};
use super::record::{Many, Record, What};
use super::{told, Kind, MadeFiles, Told, HEAD_BYTES};
use crate::crew::rooms::files::clean_name;
use crate::crew::CrewStore;
use crate::media_bytes::{MediaErrorCode, MediaReadError};

/// The turns that an answer is of, by their ids in the chat `chat`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct TurnsOf {
    pub chat: String,
    pub turns: Vec<String>,
}

impl TurnsOf {
    pub(crate) fn one(chat: &str, turn: &str) -> Self {
        Self {
            chat: chat.to_string(),
            turns: vec![turn.to_string()],
        }
    }
}

/// A file under an answer, by what stands for it: its row, its number in a row
/// for many, and the mark of what the answer made. No path is part of it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ByMark {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item: Option<u32>,
    pub mark: String,
}

/// One file that an answer made, where it is now.
pub(crate) struct MadeFile {
    pub file: ByMark,
    /// The home of the member who made it, and the real path of the file.
    pub home: PathBuf,
    pub path: PathBuf,
    /// It is still what the answer made, as far as is known.
    pub is_as_made: bool,
    /// See [`goes_by_itself`].
    pub goes_by_itself: bool,
}

/// What stands under an answer, in the order of the rows.
#[derive(Default)]
pub(crate) struct Under {
    pub files: Vec<MadeFile>,
    /// The files of a row for many that nobody keeps by themselves.
    pub more: usize,
    /// What each row is called in a sentence.
    rows: Vec<String>,
    /// All of it was there before.
    is_edited: bool,
}

impl Under {
    pub(crate) fn is_nothing(&self) -> bool {
        self.rows.is_empty()
    }

    /// "Mia made invoice-0412.pdf", or `None` when nothing was made.
    pub(crate) fn sentence(&self, who: &str) -> Option<String> {
        let (last, first) = self.rows.split_last()?;
        let what = match first {
            [] => last.clone(),
            first => format!("{} and {last}", first.join(", ")),
        };
        Some(format!("{who} {} {what}", self.verb()))
    }

    /// The same without a name of a file, for where nothing of the contents may
    /// be read.
    fn hidden_sentence(&self, who: &str) -> Option<String> {
        let what = match self.files.len() + self.more {
            0 => return None,
            1 => "a file".to_string(),
            count => format!("{count} files"),
        };
        Some(format!("{who} {} {what}.", self.verb()))
    }

    fn verb(&self) -> &'static str {
        if self.is_edited {
            "changed"
        } else {
            "made"
        }
    }
}

/// What a push says of a turn that ended.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum InPush {
    /// Nothing of files: it had words, or made none.
    Nothing,
    /// It had no words, and what it made is still looked for.
    NotYet,
    Files {
        shown: String,
        /// For a device that hides the contents.
        hidden: String,
    },
}

impl Record {
    /// Its files, those of a row for many with their numbers.
    pub(super) fn ones(&self) -> impl Iterator<Item = (Option<u32>, &One)> {
        let many = self.many().into_iter().flat_map(|many| &many.files);
        let many = many.zip(0..).map(|(file, item)| (Some(item), file));
        self.file().map(|file| (None, file)).into_iter().chain(many)
    }

    /// How many it stands for that it does not keep by themselves.
    pub(super) fn others(&self) -> usize {
        let others = |many: &Many| (many.count as usize).saturating_sub(many.files.len());
        self.many().map_or(0, others)
    }

    /// Whether the file at `path` is one of its files, whose member's are in
    /// `home`.
    fn has(&self, home: &Path, path: &Path) -> bool {
        let is_in_folder = || {
            let folder = self.what.path(home).filter(|_| self.others() > 0);
            folder.is_some_and(|folder| path.starts_with(folder))
        };
        self.ones().any(|(_, file)| home.join(&file.at) == path) || is_in_folder()
    }

    fn called(&self) -> String {
        let files = |count: u32, more: &str| match count {
            1 => format!("1 {more}file"),
            count => format!("{count} {more}files"),
        };
        match &self.what {
            What::File { file, .. } => file.name(),
            What::Folder { below, many, .. } => {
                format!("{} in {}", files(many.count, ""), clean_name(&name(below)))
            }
            What::List { many } => files(many.count, "more "),
        }
    }
}

/// Whether a file goes along to a phone without being asked for: no program, and
/// none that is called something it is not. Troupe opens neither.
fn is_plain(Told { kind, fits }: Told) -> bool {
    fits && kind != Kind::Program
}

/// The same for the file `name` that has no row and begins with `bytes`.
pub(crate) fn goes_by_itself(name: &str, bytes: &[u8]) -> bool {
    is_plain(told(name, &bytes[..bytes.len().min(HEAD_BYTES)]))
}

fn is_there(file: &One) -> bool {
    file.state != CrewMadeState::Gone
}

impl MadeFiles {
    /// Whether it is still to be found out what these turns made.
    pub(crate) fn is_looked_for(&self, TurnsOf { chat, turns }: &TurnsOf) -> bool {
        self.works.are_open(chat, turns)
    }

    /// What these turns made, as far as is known. Of a file that two of them
    /// made, only the later one counts.
    pub(crate) fn under(&self, TurnsOf { chat, turns }: &TurnsOf) -> Under {
        let groups = self.groups();
        let mut rows = self.rows(|record, _| is_of(&record.from, chat, turns));
        rows.retain(|(record, _)| record.only_in(&groups).is_empty());
        let path_of = |record: &Record, home: &Path| record.file().map(|file| home.join(&file.at));
        // Made in one of them and changed in a later one, it is new to who sees
        // them as one answer, as in the app.
        let is_new = |(record, _): &&(Record, PathBuf)| {
            matches!(record.what, What::File { edited: false, .. })
        };
        let new = rows.iter().filter(is_new);
        let new: HashSet<PathBuf> = new
            .filter_map(|(record, home)| path_of(record, home))
            .collect();
        let mut later = HashSet::new();
        let is_last = rows.iter().rev().map(|(record, home)| {
            let path = path_of(record, home);
            path.is_none_or(|path| later.insert(path))
        });
        let mut is_last: Vec<bool> = is_last.collect();
        rows.retain(|_| is_last.pop() == Some(true));
        // It is on the computer no more, so nothing is said of it.
        rows.retain(|(record, _)| record.file().is_none_or(is_there));

        let mut under = Under {
            is_edited: !rows.is_empty(),
            ..Under::default()
        };
        for (record, home) in &rows {
            let path = path_of(record, home);
            under.is_edited &= path.is_some_and(|path| !new.contains(&path));
            under.rows.push(record.called());
            under.more += record.others();
            for (item, file) in record.ones().filter(|(_, file)| is_there(file)) {
                under.files.push(MadeFile {
                    file: ByMark {
                        id: record.id.clone(),
                        item,
                        mark: file.made.clone(),
                    },
                    home: home.clone(),
                    path: home.join(&file.at),
                    is_as_made: file.state == CrewMadeState::Here,
                    goes_by_itself: is_plain(Told {
                        kind: file.kind,
                        fits: file.fits,
                    }),
                });
            }
        }
        under
    }

    /// Whether the file at the real path `path` was made for a group that keeps
    /// to itself by now, or did when it was deleted, whoever names it later.
    pub(crate) fn keeps(&self, path: &Path) -> bool {
        let groups = self.groups();
        let rows = self.rows(|record, home| record.has(home, path));
        // The newest row says for whom it is now.
        let newest = rows.last().map(|(record, _)| record);
        if newest.is_some_and(|record| !record.only_in(&groups).is_empty()) {
            return true;
        }
        let since = self.kept_since(path);
        since.is_some_and(|since| newest.is_none_or(|record| record.from.at <= since))
    }

    /// Where `file` is now, and the home of its member. `None` for one that is
    /// known no more, and one of a group that keeps to itself by now.
    pub(crate) fn place_of(&self, file: &ByMark) -> Option<(PathBuf, PathBuf)> {
        let groups = self.groups();
        let (record, home) = self.rows(|record, _| record.id == file.id).pop()?;
        if !record.only_in(&groups).is_empty() {
            return None;
        }
        let (_, one) = record.ones().find(|(item, _)| *item == file.item)?;
        let path = home.join(&one.at);
        Some((home, path))
    }
}

impl CrewStore {
    /// The bytes of `file`, when it is still what the answer made and has at most
    /// `most` of them. It waits for a slow disk, but not for ever.
    pub(crate) async fn bring_made(
        self: &Arc<Self>,
        file: &ByMark,
        most: u64,
    ) -> Result<Vec<u8>, MediaReadError> {
        let wanted = Wanted {
            id: file.id.clone(),
            item: file.item,
            mark: Some(file.mark.clone()),
            offset: 0,
            length: most,
        };
        match hand_out(self, wanted).await? {
            Handed::Bytes(all) if all.size > most => Err(MediaReadError::over(most, all.size)),
            Handed::Bytes(all) => Ok(all.bytes),
            Handed::Items(_) => Err(MediaReadError::new(
                MediaErrorCode::NotFound,
                "this is a row for many files",
            )),
        }
    }

    /// How the answer of the turn `turn` of `chat` begins, which ended lately.
    /// Empty when it has no words, `None` when nobody knows any more. It is for
    /// a push and for nothing else: no log, no error and no file gets it.
    pub(crate) fn opening_of(&self, chat: &str, turn: &str) -> Option<String> {
        self.made.works.opening(chat, turn)
    }

    /// What a push says of the turn `turn` that ended in `chat`, when that said
    /// nothing. A device that hides the contents gets no name of a file.
    pub(crate) fn made_in_push(&self, chat: &str, turn: &str) -> InPush {
        let is_silent = |opening: String| opening.is_empty();
        if !self.opening_of(chat, turn).is_some_and(is_silent) {
            return InPush::Nothing;
        }
        let turns = TurnsOf::one(chat, turn);
        if self.made.is_looked_for(&turns) {
            return InPush::NotYet;
        }
        let Some(member) = self.member_working_in(chat) else {
            return InPush::Nothing;
        };
        let under = self.made.under(&turns);
        let hidden = under.hidden_sentence(&member.name);
        match under.sentence(&member.name).zip(hidden) {
            Some((shown, hidden)) => InPush::Files { shown, hidden },
            None => InPush::Nothing,
        }
    }
}

#[cfg(test)]
#[path = "for_phone_tests.rs"]
mod tests;
