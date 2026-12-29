//! The files that go with an answer, and whether they may leave this computer.
//!
//! First those that the turn made, as they stand under the answer in Troupe
//! (`crate::crew::made`): each by its row and its mark, so nothing goes but what
//! the answer made. Then those that the answer only links, such as an older file
//! that the teammate found again.
//!
//! Only a file in the home of the teammate who names it, by its real path: a
//! link that leads out of there is as good as the place it leads to. Not one
//! from the folder of a group that keeps to itself or that was made for one, not
//! one that is hidden or holds keys by its name, and not the teammate's notes,
//! which may have something from such a group in them. This is looked at when the
//! answer is written down and again when the file is sent, since a day may lie
//! between the two.
//!
//! A program does not go, nor a file that is called something it is not: one
//! press on a phone would open it.

use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use percent_encoding::percent_decode_str;

use super::store::{About, Parcel, Say};
use super::MessageRef;
use crate::browser_automation::core::local_files::is_secret;
use crate::crew::home::{read_start, MEMORY_FILE};
use crate::crew::made::{goes_by_itself, ByMark, MadeFiles, TurnsOf, Under};
use crate::crew::model::CrewState;
use crate::crew::secrets::contains_secret;
use crate::crew::CrewStore;
use crate::media_bytes::MediaErrorCode;
use crate::path_validation::is_on_this_computer;

/// How much of the start of a file is read to know what it is.
const HEAD: usize = 1024;
/// So many files go with one answer.
pub(super) const MOST: usize = 5;
/// The folder in a home that has one for each group.
const GROUPS: &str = "groups";
/// A file up to this size is looked through for a password.
const LOOKS_THROUGH: usize = 2 * 1024 * 1024;

/// What a link leads to.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Found {
    /// The real path of a file that may go.
    HasIt(PathBuf),
    /// There is one at this real path, and it may not.
    StaysHere(PathBuf),
    Nothing,
}

/// Why a file does not go out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Stays {
    /// It is not there any more, or is not one that may go.
    NotAllowed,
    TooBig,
    Secret,
    /// Another file is there by now than the one that the answer made.
    Changed,
}

/// What stands under an answer.
pub(super) struct Files<'a> {
    made: &'a MadeFiles,
    pub under: Under,
}

impl<'a> Files<'a> {
    /// `None` while the host still looks at what `turns` made.
    pub(super) fn of(made: &'a MadeFiles, turns: &TurnsOf) -> Option<Self> {
        let is_known = !made.is_looked_for(turns);
        is_known.then(|| Self::so_far(made, turns))
    }

    /// The same without waiting for the rest.
    pub(super) fn so_far(made: &'a MadeFiles, turns: &TurnsOf) -> Self {
        let under = made.under(turns);
        Self { made, under }
    }
}

/// A file that goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Goes {
    /// The turn made it. It has this name on the phone.
    Made(ByMark, String),
    /// The answer only links it, as the link with this number.
    Linked(usize, PathBuf),
}

impl Goes {
    /// To send it with the answer `of`, see [`Answer::id`]. What a turn made
    /// goes only once, whichever answer it goes with.
    ///
    /// [`Answer::id`]: super::text::Answer::id
    pub(super) fn say(self, of: &str, answers: Option<MessageRef>, about: About) -> Say {
        // The answer rang already.
        let silent = true;
        let (id, parcel) = match self {
            Self::Made(file, name) => {
                let item = file
                    .item
                    .map_or_else(String::new, |item| format!(":{item}"));
                let id = format!("sent-file:{}{item}", file.id);
                let parcel = Parcel::Made {
                    file,
                    name,
                    answers,
                    silent,
                };
                (id, parcel)
            }
            Self::Linked(at, path) => {
                let parcel = Parcel::File {
                    name: name_of(&path),
                    path,
                    answers,
                    silent,
                };
                (format!("sent-file:{of}:{at}"), parcel)
            }
        };
        Say { id, parcel, about }
    }
}

/// What becomes of the files of an answer.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Sorted {
    pub go: Vec<Goes>,
    /// So many are only on this computer.
    pub stay: usize,
}

impl Sorted {
    fn add(&mut self, file: Goes, may_go: bool) {
        if may_go && self.go.len() < MOST {
            self.go.push(file);
        } else {
            self.stay += 1;
        }
    }
}

impl Files<'_> {
    /// Those that go with an answer that has `links` in it, in order: what the
    /// turn made and then what is only linked. The home of the teammate really
    /// is at `home`, if it can be read.
    pub(super) fn sort(&self, home: Option<&Path>, links: &[String], crew: &CrewState) -> Sorted {
        let mut sorted = Sorted {
            stay: self.under.more,
            ..Sorted::default()
        };
        let mut known: Vec<PathBuf> = Vec::new();
        for one in &self.under.files {
            let may_go =
                one.is_as_made && one.goes_by_itself && is_open(&one.home, &one.path, crew);
            let file = Goes::Made(one.file.clone(), name_of(&one.path));
            sorted.add(file, may_go);
            known.push(one.path.clone());
        }
        for (at, link) in links.iter().enumerate() {
            let found = home.map_or(Found::Nothing, |home| find(home, link, crew));
            let (path, may_go) = match found {
                Found::HasIt(path) => {
                    let head = || read_start(&path, HEAD).unwrap_or_default();
                    let may_go =
                        !self.made.keeps(&path) && goes_by_itself(&name_of(&path), &head());
                    (path, may_go)
                }
                Found::StaysHere(path) => (path, false),
                Found::Nothing => continue,
            };
            if !known.contains(&path) {
                known.push(path.clone());
                sorted.add(Goes::Linked(at, path), may_go);
            }
        }
        sorted
    }
}

/// What `address` in an answer leads to, for a teammate whose home really is at
/// `home`.
pub(super) fn find(home: &Path, address: &str, crew: &CrewState) -> Found {
    let address = address.strip_prefix("file://").unwrap_or(address);
    let decoded = percent_decode_str(address).decode_utf8_lossy();
    let bare = without_line(&decoded);
    let folders = crew.members.iter().flat_map(|member| &member.folders);
    let folders = folders.map(|folder| Path::new(&folder.path));
    let own = std::iter::once(home).chain(folders);
    // As it stands first: a name may have any of these marks in it.
    let paths = [address, &*decoded, bare].map(|path| home.join(path));
    let is_there = |path: &&PathBuf| is_on_this_computer(path, own.clone()) && path.is_file();
    let Some(path) = paths.iter().find(is_there) else {
        return Found::Nothing;
    };
    match may_go(home, path, crew) {
        Some(path) => Found::HasIt(path),
        None => Found::StaysHere(std::fs::canonicalize(path).unwrap_or_else(|_| path.clone())),
    }
}

/// `path` without the line it points to: `#L12` or `:12`.
fn without_line(path: &str) -> &str {
    let path = path.split_once('#').map_or(path, |(path, _)| path);
    match path.rsplit_once(':') {
        Some((path, line)) if !line.is_empty() && line.bytes().all(|b| b.is_ascii_digit()) => path,
        _ => path,
    }
}

/// The real path of `path` when it is one that may go.
fn may_go(home: &Path, path: &Path, crew: &CrewState) -> Option<PathBuf> {
    let real = std::fs::canonicalize(path).ok()?;
    is_open(home, &real, crew).then_some(real)
}

/// Whether a file at the real path `real` may go. It reads no disk.
fn is_open(home: &Path, real: &Path, crew: &CrewState) -> bool {
    let Ok(inside) = real.strip_prefix(home) else {
        return false;
    };
    let mut parts = Vec::new();
    for part in inside.components() {
        let part = match part {
            Component::Normal(part) => part.to_str(),
            _ => None,
        };
        match part {
            Some(part) if !part.starts_with('.') => parts.push(part),
            _ => return false,
        }
    }
    if is_secret(inside) {
        return false;
    }
    match parts[..] {
        [name] => name != MEMORY_FILE,
        // One that is not known any more may have been such a group.
        [GROUPS, group, ..] => crew
            .group(group)
            .is_some_and(|group| !group.keeps_to_itself),
        _ => true,
    }
}

/// The bytes of the file at `path`, which [`find`] found some time ago, up to
/// `most` of them. It reads the disk.
pub(super) fn read(
    home: &Path,
    path: &Path,
    crew: &CrewState,
    most: u64,
) -> Result<Vec<u8>, Stays> {
    let is_the_same = || may_go(home, path, crew).is_some_and(|real| real == path);
    if !is_the_same() {
        return Err(Stays::NotAllowed);
    }
    let most = usize::try_from(most).unwrap_or(usize::MAX - 1);
    let bytes = read_start(path, most + 1).map_err(|_| Stays::NotAllowed)?;
    if bytes.len() > most {
        return Err(Stays::TooBig);
    }
    // A folder on the way may have become a link in that moment.
    if !is_the_same() || !goes_by_itself(&name_of(path), &bytes) {
        return Err(Stays::NotAllowed);
    }
    without_secret(bytes)
}

/// The bytes of `file`, which a turn made, up to `most` of them. It may wait for
/// a slow disk.
pub(super) async fn read_made(
    store: &Arc<CrewStore>,
    file: &ByMark,
    most: u64,
) -> Result<Vec<u8>, Stays> {
    let bytes = store.bring_made(file, most).await;
    let bytes = bytes.map_err(|error| match error.code {
        MediaErrorCode::CrewFileChanged => Stays::Changed,
        MediaErrorCode::FileTooLarge => Stays::TooBig,
        _ => Stays::NotAllowed,
    })?;
    // It was opened at its place, so only that is left to look at. Its group may
    // keep to itself by now.
    let place = store.made.place_of(file);
    let may_go = place.is_some_and(|(home, path)| is_open(&home, &path, &store.state()));
    if !may_go {
        return Err(Stays::NotAllowed);
    }
    without_secret(bytes)
}

fn without_secret(bytes: Vec<u8>) -> Result<Vec<u8>, Stays> {
    let text = Some(&bytes).filter(|bytes| bytes.len() <= LOOKS_THROUGH);
    let text = text.and_then(|bytes| std::str::from_utf8(bytes).ok());
    if text.is_some_and(contains_secret) {
        return Err(Stays::Secret);
    }
    Ok(bytes)
}

/// The name that the file at `path` has on the phone.
pub(super) fn name_of(path: &Path) -> String {
    let name = path.file_name().map(|name| name.to_string_lossy());
    crate::crew::rooms::files::clean_name(&name.unwrap_or_default())
}

#[cfg(test)]
#[path = "files_out_tests.rs"]
mod tests;
