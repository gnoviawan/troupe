//! One row under an answer, as the file has it and as clients get it.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use troupe_protocol::ws::{CrewMadeFile, CrewMadeItem, CrewMadeState, CrewNoteFrom};

use super::one::{mark_of_all, name, One};
use super::Kind;
use crate::crew::private::Groups;
use crate::crew::remembered::Hire;
use crate::crew::rooms::files::clean_name;
use crate::path_validation::strip_verbatim_prefix;

/// A row for many files keeps the first ones.
pub(super) const MAX_FILES: usize = 100;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Record {
    pub id: String,
    pub rev: u64,
    pub member_id: String,
    pub hire: u64,
    pub from: CrewNoteFrom,
    /// The group it was made for.
    pub group: Option<String>,
    /// The message or turn that began the work of several members.
    pub request: Option<String>,
    pub what: What,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum What {
    File {
        file: One,
        /// What it was called in the answer, when it has another name now.
        was: Option<String>,
        /// It was there, and the turn changed it.
        edited: bool,
    },
    Folder {
        below: String,
        state: CrewMadeState,
        many: Many,
    },
    /// Those that got no row of their own.
    List { many: Many },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Many {
    pub count: u32,
    pub size: u64,
    pub files: Vec<One>,
}

impl What {
    /// Whether an answer made the same, wherever it is.
    pub fn is_as(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::File { file, .. }, Self::File { file: other, .. }) => file.made == other.made,
            (Self::Folder { many, .. }, Self::Folder { many: other, .. })
            | (Self::List { many }, Self::List { many: other }) => {
                mark_of_all(&many.files) == mark_of_all(&other.files)
            }
            _ => false,
        }
    }

    /// Where it is, for a member whose files are in `home`.
    pub fn path(&self, home: &Path) -> Option<PathBuf> {
        match self {
            Self::File { file, .. } => Some(home.join(&file.at)),
            Self::Folder { below, .. } => Some(home.join(below)),
            Self::List { .. } => None,
        }
    }
}

impl Record {
    pub fn hire(&self) -> Hire {
        (self.member_id.clone(), self.hire)
    }

    /// The file of a row for one.
    pub fn file(&self) -> Option<&One> {
        match &self.what {
            What::File { file, .. } => Some(file),
            What::Folder { .. } | What::List { .. } => None,
        }
    }

    /// Whether its file is not in the home folder.
    pub fn is_elsewhere(&self) -> bool {
        self.file().is_some_and(One::is_elsewhere)
    }

    pub fn many(&self) -> Option<&Many> {
        match &self.what {
            What::File { .. } => None,
            What::Folder { many, .. } | What::List { many } => Some(many),
        }
    }

    /// The group it was made for, while that keeps to itself.
    pub fn only_in(&self, groups: &Groups) -> Vec<String> {
        let of_group: Vec<String> = self.group.iter().cloned().collect();
        groups.keeping(&of_group)
    }

    pub fn view(
        &self,
        path: Option<&Path>,
        groups: &Groups,
        changed_by: Option<String>,
    ) -> CrewMadeFile {
        let row = CrewMadeFile {
            id: self.id.clone(),
            rev: self.rev,
            member_id: self.member_id.clone(),
            from: self.from.clone(),
            only_in: self.only_in(groups),
            name: String::new(),
            was_name: None,
            kind: Kind::List,
            fits: true,
            edited: false,
            size: 0,
            count: None,
            path: path.map(shown),
            elsewhere: false,
            state: CrewMadeState::Here,
            changed_by,
            mark: String::new(),
        };
        match &self.what {
            What::File { file, was, edited } => CrewMadeFile {
                name: file.name(),
                was_name: was.clone(),
                kind: file.kind,
                fits: file.fits,
                edited: *edited,
                size: file.now.size,
                elsewhere: file.is_elsewhere(),
                state: file.state,
                mark: file.now.mark.clone(),
                ..row
            },
            What::Folder { below, state, many } => CrewMadeFile {
                name: clean_name(&name(below)),
                kind: Kind::Folder,
                state: *state,
                ..many.fill(row)
            },
            What::List { many } => many.fill(row),
        }
    }
}

impl Many {
    fn fill(&self, row: CrewMadeFile) -> CrewMadeFile {
        CrewMadeFile {
            size: self.size,
            count: Some(self.count),
            mark: mark_of_all(&self.files),
            ..row
        }
    }

    pub fn items(&self, home: &Path) -> Vec<CrewMadeItem> {
        let files = self.files.iter().zip(0..);
        let items = files.map(|(file, item)| CrewMadeItem {
            item,
            name: file.name(),
            path: shown(&home.join(&file.at)),
            kind: file.kind,
            fits: file.fits,
            size: file.now.size,
            state: file.state,
            mark: file.now.mark.clone(),
        });
        items.collect()
    }
}

/// `path` as a person reads it.
fn shown(path: &Path) -> String {
    strip_verbatim_prefix(&path.to_string_lossy()).into_owned()
}
